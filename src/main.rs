mod blend_mesh;
mod blend_write;
mod extrude;
mod mcp;
mod modifiers;
mod nodes;
mod normals;
mod obj;
mod polygon;
mod render;
mod sculpt;
mod separate;
mod simple_deform;
mod studio;
mod subdivision;
mod weld;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, BufRead, Write},
    process::ExitCode,
};

fn default_merge_distance() -> f32 {
    1e-4
}

fn default_flat_angle() -> f32 {
    1_f32.to_radians()
}
fn default_sharpness() -> f32 {
    30_f32.to_radians()
}

fn blender_random(seed: u32) -> impl Iterator<Item = u32> {
    let mut state = (u64::from(seed) << 16) | 0x330e;
    std::iter::from_fn(move || {
        state = state.wrapping_mul(0x5deece66d).wrapping_add(0xb) & 0xffff_ffff_ffff;
        Some((state >> 17) as u32)
    })
}

#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
struct MaterialBinding {
    tree: String,
    node: String,
}

#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
struct Mesh {
    #[serde(skip)]
    imported_uvs: Option<std::sync::Arc<obj::UvLayer>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    parent_matrix: Option<Box<[f64; 16]>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    rotation_scale: Option<RotationScale>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    translation_keys: Vec<render::TransformKey>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    location_curves: Option<Box<[Vec<render::TransformKey>; 3]>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Vec::is_empty")]
    modifiers: Vec<modifiers::Modifier>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    material: Option<MaterialBinding>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    edges: Vec<[usize; 2]>,
    vertices: Vec<[f64; 3]>,
    faces: Vec<Vec<usize>>,
}

#[derive(Clone, Copy, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum PokeCenter {
    #[default]
    Median,
    MedianWeighted,
    Bounds,
}

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum SelectionMode {
    #[default]
    Vertex,
    Edge,
    Face,
}

#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
enum CountComparison {
    Less,
    #[default]
    Equal,
    Greater,
    NotEqual,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct LooseSelection {
    #[serde(default)]
    vertices: BTreeSet<usize>,
    #[serde(default)]
    edges: BTreeSet<[usize; 2]>,
    #[serde(default)]
    faces: BTreeSet<usize>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Cube {
        name: String,
        size: f64,
        #[serde(default)]
        center: [f64; 3],
    },
    Mesh {
        name: String,
        mesh: Mesh,
    },
    /// Resolve indices in the base mesh's explicit edge array to endpoint pairs for edit commands.
    /// Import with preserve_edge_indices to use Blender's original numbering.
    EdgeEndpoints {
        name: String,
        edge_indices: Vec<usize>,
    },
    /// Read the ordered vertex loop of each requested base-mesh face, preserving request order.
    FaceVertices {
        name: String,
        face_indices: Vec<usize>,
    },
    /// Select base vertices with a disconnected face fan, a non-manifold incident edge, or no incident geometry.
    SelectNonManifoldVertices {
        name: String,
    },
    /// Select base mesh edges by Blender non-manifold edge criteria and return their endpoints.
    SelectNonManifoldEdges {
        name: String,
        #[serde(default = "modifiers::enabled")]
        use_wire: bool,
        #[serde(default = "modifiers::enabled")]
        use_boundary: bool,
        #[serde(default = "modifiers::enabled")]
        use_multi_face: bool,
        #[serde(default = "modifiers::enabled")]
        use_non_contiguous: bool,
    },
    /// Find interior face groups bounded by edges with more than two incident faces.
    SelectInteriorFaces {
        name: String,
    },
    /// Convert a face region to its boundary edge selection on the base mesh.
    RegionToLoop {
        name: String,
        faces: BTreeSet<usize>,
    },
    /// Find isolated vertices, wire edges or faces bounded entirely by boundary edges.
    SelectLoose {
        name: String,
        #[serde(default)]
        mode: SelectionMode,
    },
    /// Select base faces by corner count. Supply existing face indices to extend a face selection.
    SelectFaceBySides {
        name: String,
        #[serde(default = "modifiers::four")]
        number: usize,
        #[serde(default, rename = "type")]
        comparison: CountComparison,
        #[serde(default)]
        faces: BTreeSet<usize>,
        #[serde(default = "modifiers::enabled")]
        extend: bool,
    },
    /// Expand from seed faces across shared edges while adjacent normals differ by less than sharpness (radians).
    SelectLinkedFlatFaces {
        name: String,
        faces: BTreeSet<usize>,
        #[serde(default = "default_flat_angle")]
        sharpness: f32,
    },
    /// Select two-face edges whose face-normal angle exceeds sharpness, in radians.
    SelectSharpEdges {
        name: String,
        #[serde(default = "default_sharpness")]
        sharpness: f32,
    },
    /// Return all base vertices, edges and faces connected by edges to any supplied seed.
    SelectLinked {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        faces: Vec<usize>,
    },
    /// Translate selected vertices, edge endpoints and face vertices on the base mesh.
    TranslateSelection {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        /// Each pair identifies an existing undirected edge by its vertex indices.
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        faces: Vec<usize>,
        offset: [f64; 3],
    },
    /// Scale around pivot, rotate by local XYZ Euler radians, then translate the selected base geometry.
    TransformSelection {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        faces: Vec<usize>,
        #[serde(default)]
        pivot: [f64; 3],
        #[serde(default = "identity_scale")]
        scale: [f64; 3],
        #[serde(default)]
        rotation_euler: [f64; 3],
        #[serde(default)]
        offset: [f64; 3],
    },
    /// Apply a row-major 3x4 affine matrix in object space to selected base vertices.
    /// Each row contains the X, Y and Z coefficients followed by translation.
    TransformSelectionMatrix {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        faces: Vec<usize>,
        matrix: [[f64; 4]; 3],
    },
    /// Smooth selected vertices toward their connected neighbors, with simultaneous updates per pass.
    SmoothVertices {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        faces: Vec<usize>,
        factor: f64,
        #[serde(default = "modifiers::single_pass")]
        repeat: u16,
        #[serde(default = "modifiers::all_axes")]
        axes: [bool; 3],
    },
    /// Interpolate selected vertices toward their mean radius about pivot (default: selection bounding-box center).
    ToSphere {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        faces: Vec<usize>,
        pivot: Option<[f64; 3]>,
        factor: f64,
    },
    /// Move selected vertices along their pre-edit vertex normals by a signed local distance.
    ShrinkFatten {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        /// A face-only selection uses normals from its selected faces.
        faces: Vec<usize>,
        /// Compensate for the angle between each vertex normal and incident face normals.
        #[serde(default)]
        use_even_offset: bool,
        distance: f64,
    },
    /// Displace selected vertices by reproducible random offsets in object space.
    RandomizeVertices {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        faces: Vec<usize>,
        offset: f32,
        #[serde(default)]
        seed: u32,
        #[serde(default)]
        uniform: f32,
        #[serde(default)]
        normal: f32,
    },
    /// Recalculate selected face windings using their connected components.
    RecalculateNormals {
        name: String,
        faces: BTreeSet<usize>,
        #[serde(default)]
        inside: bool,
    },
    /// Reverse the winding of selected base-mesh faces.
    FlipNormals {
        name: String,
        faces: std::collections::BTreeSet<usize>,
    },
    /// Merge selected vertices within the given local-space distance.
    MergeByDistance {
        /// Move each survivor to the centroid of its merged cluster. Defaults to true.
        #[serde(default = "modifiers::enabled")]
        use_centroid: bool,
        /// Prefer merging selected vertices into nearby unselected vertices.
        #[serde(default)]
        use_unselected: bool,
        name: String,
        vertices: BTreeSet<usize>,
        #[serde(default = "default_merge_distance", alias = "threshold")]
        distance: f32,
    },
    /// Weld selected base vertices at their arithmetic mean, returning the surviving vertex index.
    MergeVerticesCenter {
        name: String,
        vertices: BTreeSet<usize>,
    },
    /// Weld selected vertices to the selected target, keeping its position. Returns its new index.
    MergeVerticesTarget {
        name: String,
        vertices: BTreeSet<usize>,
        target: usize,
    },
    /// Delete loose geometry in the explicit selection. Omit selection to select the entire mesh.
    DeleteLoose {
        name: String,
        selection: Option<LooseSelection>,
        #[serde(default = "modifiers::enabled")]
        use_verts: bool,
        #[serde(default = "modifiers::enabled")]
        use_edges: bool,
        #[serde(default)]
        use_faces: bool,
    },
    /// Remove selected vertices and their incident edges and faces. Remaining indices follow original vertex order.
    DeleteVertices {
        name: String,
        vertices: BTreeSet<usize>,
    },
    /// Append unconnected base-mesh vertices, returning their indices in input order.
    AddVertices {
        name: String,
        positions: Vec<[f64; 3]>,
    },
    /// Replace absolute XYZ coordinates on the base mesh, keyed by zero-based vertex index.
    SetVertexPositions {
        name: String,
        positions: Vec<(usize, [f64; 3])>,
    },
    /// Two vertices create an edge. Three or more form a polygon in the supplied boundary order.
    MakeEdgeFace {
        name: String,
        vertices: Vec<usize>,
    },
    /// Insert a vertex on an existing edge, measured from the first endpoint to the second.
    SplitEdge {
        name: String,
        edge: [usize; 2],
        factor: f64,
    },
    /// Split a simple polygon along two nonadjacent boundary vertices.
    SplitFace {
        name: String,
        face: usize,
        diagonal: [usize; 2],
    },
    /// Fan each selected face into triangles around its chosen center, offset along the normal.
    PokeFaces {
        name: String,
        faces: BTreeSet<usize>,
        #[serde(default)]
        offset: f64,
        #[serde(default)]
        center_mode: PokeCenter,
        #[serde(default)]
        use_relative_offset: bool,
    },
    /// Triangulate selected base faces. Each original index retains one triangle; additional triangles are appended.
    TriangulateFaces {
        name: String,
        faces: BTreeSet<usize>,
        #[serde(default = "modifiers::QuadMethod::beauty")]
        quad_method: modifiers::QuadMethod,
        #[serde(default)]
        ngon_method: modifiers::NgonMethod,
    },
    /// Rotate a shared edge to the next pair of vertices along the surrounding face boundary.
    RotateEdge {
        name: String,
        edge: [usize; 2],
        /// Follow the opposite direction around the first incident face.
        #[serde(default)]
        reverse: bool,
    },
    /// Merge two polygons meeting at a single manifold edge.
    DissolveEdge {
        name: String,
        edge: [usize; 2],
    },
    /// Copy explicitly selected points, edges and faces, sharing copied endpoints.
    DuplicateGeometry {
        name: String,
        #[serde(default)]
        vertices: Vec<usize>,
        #[serde(default)]
        edges: Vec<[usize; 2]>,
        #[serde(default)]
        faces: BTreeSet<usize>,
        #[serde(default)]
        offset: [f64; 3],
    },
    /// Duplicate selected faces and their vertices as disconnected geometry in this mesh.
    DuplicateFaces {
        name: String,
        faces: BTreeSet<usize>,
        #[serde(default)]
        offset: [f64; 3],
    },
    /// Delete specified edges and all adjacent faces while preserving every vertex.
    DeleteEdgesFaces {
        name: String,
        edges: Vec<[usize; 2]>,
    },
    /// Delete only the selected polygons, retaining every vertex and edge.
    DeleteOnlyFaces {
        name: String,
        faces: std::collections::BTreeSet<usize>,
    },
    /// Apply one level of Catmull-Clark subdivision to this mesh.
    Subdivide {
        name: String,
    },
    /// Extrude mesh edges together by an XYZ offset, producing one side quad per edge.
    ExtrudeEdges {
        name: String,
        edges: Vec<[usize; 2]>,
        offset: [f64; 3],
    },
    /// Extrude each selected vertex independently, connecting its copy with a loose edge.
    ExtrudeVertices {
        name: String,
        vertices: BTreeSet<usize>,
        offset: [f64; 3],
    },
    /// Extrude each selected polygon along its own unit normal by a signed distance.
    ExtrudeIndividualFaces {
        name: String,
        faces: BTreeSet<usize>,
        distance: f64,
    },
    /// Extrude selected zero-based face indices by an XYZ offset. Set keep_base for a capped extrusion of an isolated sheet.
    Extrude {
        name: String,
        faces: Vec<usize>,
        offset: [f64; 3],
        #[serde(default)]
        keep_base: bool,
    },
    /// Bake the ordered modifier stack into the base mesh before object animation.
    ApplyModifiers {
        /// Bake the prefix with final-render visibility and detail settings.
        #[serde(default)]
        for_render: bool,
        #[serde(default)]
        frame: f64,
        name: String,
        /// Number of modifiers to bake from the start. Omit to bake the entire stack.
        #[serde(default)]
        count: Option<usize>,
    },
    /// Replace the ordered modifier stack on the original mesh.
    SetModifiers {
        name: String,
        modifiers: Vec<modifiers::Modifier>,
    },
    /// Apply ordered edits to the base modifier stack atomically. Indices refer to the result of preceding edits.
    EditModifiers {
        name: String,
        edits: Vec<modifiers::StackEdit>,
    },
    /// Replace object translation keys (world-space offsets after modifiers). Empty keys clear the track.
    SetTranslationKeys {
        name: String,
        keys: Vec<render::TransformKey>,
    },
    /// Replace both rotation and scale tracks. Angles are XYZ Euler radians.
    SetRotationScaleKeys {
        name: String,
        tracks: RotationScale,
    },
    EvaluatedMesh {
        /// Evaluate the modifier stack with final-render visibility and detail settings.
        #[serde(default)]
        for_render: bool,
        #[serde(default)]
        frame: f64,
        name: String,
    },
    /// Single object-space grab stroke with spherical radius and linear falloff.
    SculptGrab {
        #[serde(default)]
        falloff: sculpt::Falloff,
        name: String,
        center: [f64; 3],
        radius: f64,
        delta: [f64; 3],
    },
    /// Spherical inflate stroke with linear falloff. Negative strength deflates.
    SculptInflate {
        #[serde(default)]
        falloff: sculpt::Falloff,
        name: String,
        center: [f64; 3],
        radius: f64,
        strength: f64,
    },
    /// Single Draw dab with signed strength and optional object-space brush normal.
    SculptDraw {
        #[serde(default)]
        falloff: sculpt::Falloff,
        name: String,
        center: [f64; 3],
        radius: f64,
        strength: f64,
        normal: Option<[f64; 3]>,
    },
    /// Apply ordered object-space brush samples atomically. Returns affected vertex counts per sample.
    SculptStroke {
        #[serde(default)]
        falloff: sculpt::Falloff,
        name: String,
        samples: Vec<sculpt::Dab>,
        /// Mirror across object-space coordinate planes through the origin (X, Y, Z).
        #[serde(default)]
        mirror_axes: [bool; 3],
    },
    Scene,
    Obj {
        /// Optional UV pairs by object name, in evaluated face-corner order.
        #[serde(default)]
        corner_uvs: BTreeMap<String, Vec<[f64; 2]>>,
        #[serde(default)]
        frame: f64,
    },
    /// Save all evaluated world-space meshes as independent objects in a new Blender 5.1 scene. No input template. Bakes transforms and modifiers at frame. Optional studio finishes become Principled materials. Animation, cameras and custom node trees are not exported.
    ExportBlend {
        path: String,
        #[serde(default)]
        frame: f64,
        #[serde(default)]
        compress: bool,
        /// Optional studio finishes keyed by object name.
        #[serde(default)]
        materials: BTreeMap<String, studio::Finish>,
        /// Object name to UV layer names to evaluated corner pairs. Overrides imported layers of the same name.
        #[serde(default)]
        uv_maps: BTreeMap<String, BTreeMap<String, Vec<[f64; 2]>>>,
    },
    /// Write a new copy of a .blend template with updated local mesh coordinates. By default topology must match.
    ExportBlendPositions {
        /// Existing UV layer names mapped to pairs in output face-corner order.
        #[serde(default)]
        uv_maps: BTreeMap<String, Vec<[f64; 2]>>,
        /// Update connectivity. Blender 5 supports resizing nonempty array domains without shape keys, weights or selection history. Unspecified attributes retain slots and grow with zeros.
        #[serde(default)]
        update_topology: bool,
        template: String,
        path: String,
        datablock: String,
        name: String,
    },
    /// Atomically export local coordinates for multiple template mesh datablocks. Map each datablock name to a scene object name.
    ExportBlendPositionsBatch {
        /// Mesh datablock to existing UV layer names to output face-corner pairs.
        #[serde(default)]
        uv_maps: BTreeMap<String, BTreeMap<String, Vec<[f64; 2]>>>,
        /// Update connectivity and optionally resize as in export_blend_positions.
        #[serde(default)]
        update_topology: bool,
        template: String,
        path: String,
        datablocks: BTreeMap<String, String>,
    },
    /// Read a named Float2 UV map in mesh corner order from a .blend file.
    ReadBlendUvMap {
        path: String,
        datablock: String,
        name: String,
    },
    /// Read named node group or material shader graph topology, including ordered input/output sockets.
    ReadBlendNodeTree {
        path: String,
        name: String,
        owner: blend_mesh::TreeOwner,
    },
    /// List scene cameras, objects, mesh/camera/light data references and named datablocks in a blend file.
    InspectBlend {
        path: String,
    },
    /// Read a named scene's active camera with its percentage-scaled resolution and pixel aspect.
    ReadBlendSceneCamera {
        path: String,
        scene: String,
    },
    /// Read scene frame range, frame step, playback rate and static camera as MP4 arguments.
    ReadBlendSceneAnimation {
        path: String,
        scene: String,
    },
    /// Read static light datablock parameters, excluding shader node effects. Point and sun sources use idealized zero radius.
    ReadBlendLight {
        path: String,
        object: String,
    },
    /// Read a static camera object with supported object parenting as render inputs at the requested square-pixel resolution.
    ReadBlendCamera {
        path: String,
        object: String,
        width: usize,
        height: usize,
    },
    /// Import a named mesh object with local location, rotation and scale including delta transforms.
    ImportBlendObject {
        /// Include every base mesh edge in its original Blender index order.
        #[serde(default)]
        preserve_edge_indices: bool,
        path: String,
        /// Scene supplying the animation frame rate. Omit to use the saved active scene.
        scene: Option<String>,
        object: String,
        #[serde(default)]
        name: Option<String>,
    },
    /// Import all mesh objects in the file with their names and local transforms as independent editable meshes.
    ImportBlendObjects {
        /// Include every base mesh edge in its original Blender index order.
        #[serde(default)]
        preserve_edge_indices: bool,
        path: String,
        /// Scene supplying the animation frame rate. Omit to use the saved active scene.
        scene: Option<String>,
    },
    /// Import every mesh datablock as a separate local-space mesh, using its original name.
    ImportBlendMeshes {
        /// Include every mesh edge in its original Blender index order.
        #[serde(default)]
        preserve_edge_indices: bool,
        path: String,
    },
    /// Import one mesh datablock in local coordinates from legacy mesh arrays or attribute-based mesh storage (tested with Blender 4.2 and 5.2).
    ImportBlendMesh {
        /// Include all Blender edges in file order, including face boundaries.
        #[serde(default)]
        preserve_edge_indices: bool,
        path: String,
        datablock: String,
        name: String,
    },
    /// Import mesh objects from an OBJ file on the server.
    ImportObjFile {
        path: std::path::PathBuf,
    },
    /// Write evaluated meshes at a frame to a new OBJ file on the server.
    ExportObjFile {
        /// Optional UV pairs by object name, in evaluated face-corner order.
        #[serde(default)]
        corner_uvs: BTreeMap<String, Vec<[f64; 2]>>,
        path: std::path::PathBuf,
        #[serde(default)]
        frame: f64,
    },
    /// Import OBJ geometry and return available per-object corner_uvs for export.
    ImportObj {
        text: String,
    },
    /// Split the base mesh into vertex-connected objects, retaining transforms, animation and modifiers.
    SeparateLoose {
        name: String,
    },
    /// Copy an object with independent mesh data, modifier settings and animation tracks. Material graph bindings are shared.
    DuplicateObject {
        name: String,
        new_name: String,
    },
    Remove {
        name: String,
    },
}

#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
struct RotationScale {
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    quaternions: Option<Box<[RotationComponents; 2]>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    axis_angle: Option<Box<(RotationComponents, [f64; 4])>>,
    /// Saved Blender Euler order and default delta angles for animated object rotation.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    blend_euler: Option<(i16, [f64; 3])>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    delta_rotation_curves: Option<Box<AxisCurves>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    rotation_curves: Option<Box<AxisCurves>>,
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    scale_curves: Option<Box<AxisCurves>>,
    /// Center of rotation and scaling in the mesh coordinate system.
    pivot: [f64; 3],
    #[serde(default)]
    rotation_euler: Vec<render::TransformKey>,
    #[serde(default)]
    scale: Vec<render::TransformKey>,
}
#[derive(Clone, Serialize, schemars::JsonSchema)]
struct RotationComponents {
    base: [f64; 4],
    curves: [Vec<render::TransformKey>; 4],
}
impl RotationComponents {
    fn quaternion(&self, frame: f64) -> Result<glam::DQuat, String> {
        Ok(normalized_quaternion(sample_axes(
            Some(&self.curves),
            frame,
            self.base,
        )?))
    }
}
fn normalized_quaternion([w, x, y, z]: [f64; 4]) -> glam::DQuat {
    let q = glam::DQuat::from_xyzw(x, y, z, w);
    if q.length_squared() == 0. {
        glam::DQuat::IDENTITY
    } else {
        q.normalize()
    }
}
fn axis_angle_quat([angle, x, y, z]: [f64; 4]) -> glam::DQuat {
    glam::DVec3::new(x, y, z)
        .try_normalize()
        .map_or(glam::DQuat::IDENTITY, |axis| {
            glam::DQuat::from_axis_angle(axis, angle)
        })
}
type AxisCurves = [Vec<render::TransformKey>; 3];

fn sample_axes<const N: usize>(
    curves: Option<&[Vec<render::TransformKey>; N]>,
    frame: f64,
    mut base: [f64; N],
) -> Result<[f64; N], String> {
    if let Some(curves) = curves {
        for (axis, curve) in curves.iter().enumerate() {
            base[axis] = render::sample_keys(curve, frame, [base[axis]; 3])?[0];
        }
    }
    Ok(base)
}
fn identity_scale() -> [f64; 3] {
    [1.; 3]
}
fn rotate_scale(p: [f64; 3], pivot: [f64; 3], scale: [f64; 3], axes: &[[f64; 3]; 3]) -> [f64; 3] {
    let local: [f64; 3] = std::array::from_fn(|k| (p[k] - pivot[k]) * scale[k]);
    std::array::from_fn(|k| pivot[k] + (0..3).map(|axis| local[axis] * axes[axis][k]).sum::<f64>())
}
impl Mesh {
    fn non_manifold_vertices(&self) -> Vec<usize> {
        // Each incident edge is a node in the vertex link. Each face corner
        // joins two such nodes. A manifold link is a single cycle or path.
        let mut links = vec![BTreeMap::<usize, Vec<usize>>::new(); self.vertices.len()];
        for &[a, b] in &self.edges {
            links[a].entry(b).or_default();
            links[b].entry(a).or_default();
        }
        for face in &self.faces {
            for (i, &v) in face.iter().enumerate() {
                let a = face[(i + face.len() - 1) % face.len()];
                let b = face[(i + 1) % face.len()];
                links[v].entry(a).or_default().push(b);
                links[v].entry(b).or_default().push(a);
            }
        }
        links
            .iter()
            .enumerate()
            .filter_map(|(v, link)| {
                let Some(&start) = link.keys().next() else {
                    return Some(v);
                };
                if link.values().any(|n| !(1..=2).contains(&n.len())) {
                    return Some(v);
                }
                let mut seen = BTreeSet::new();
                let mut pending = vec![start];
                while let Some(edge) = pending.pop() {
                    if seen.insert(edge) {
                        pending.extend(&link[&edge]);
                    }
                }
                (seen.len() != link.len()).then_some(v)
            })
            .collect()
    }

    fn duplicate_geometry(
        &mut self,
        vertices: Vec<usize>,
        edges: Vec<[usize; 2]>,
        faces: BTreeSet<usize>,
        offset: [f64; 3],
    ) -> Result<Value, String> {
        let selected = self.selected_vertices(vertices, edges.clone(), Vec::new())?;
        let mut vertex_ids = BTreeMap::new();
        let mut face_ids = BTreeMap::new();
        let mut copies = Vec::new();
        let mut polygons = Vec::new();
        let mut copied_boundaries = BTreeSet::new();
        let mut copy_vertex = |v: usize| -> Result<usize, String> {
            if let Some(&id) = vertex_ids.get(&v) {
                return Ok(id);
            }
            let point: [f64; 3] = std::array::from_fn(|k| self.vertices[v][k] + offset[k]);
            if !point.iter().all(|x| x.is_finite()) {
                return Err("duplicate coordinate overflow".into());
            }
            let id = self.vertices.len() + copies.len();
            vertex_ids.insert(v, id);
            copies.push(point);
            Ok(id)
        };
        for id in faces {
            let face = self.faces.get(id).ok_or("unknown face")?;
            if !edges.is_empty() {
                copied_boundaries.extend(
                    face.iter()
                        .zip(face.iter().cycle().skip(1))
                        .map(|(&a, &b)| (a.min(b), a.max(b))),
                );
            }
            let polygon = face
                .iter()
                .copied()
                .map(&mut copy_vertex)
                .collect::<Result<Vec<_>, _>>()?;
            face_ids.insert(id, self.faces.len() + polygons.len());
            polygons.push(polygon);
        }
        for v in selected {
            copy_vertex(v)?;
        }
        let mut wires = Vec::new();
        for [a, b] in edges {
            if copied_boundaries.insert((a.min(b), a.max(b))) {
                wires.push([vertex_ids[&a], vertex_ids[&b]]);
            }
        }
        self.vertices.extend(copies);
        self.faces.extend(polygons);
        self.edges.extend_from_slice(&wires);
        let mut result = json!({"vertices":vertex_ids,"faces":face_ids});
        if !wires.is_empty() {
            result["edges"] = json!(wires);
        }
        Ok(result)
    }
    fn face_neighbors_and_normals(&self) -> (BTreeMap<[usize; 2], Vec<usize>>, Vec<glam::Vec3>) {
        let mut neighbors = BTreeMap::<_, Vec<usize>>::new();
        let mut normals = Vec::with_capacity(self.faces.len());
        let key = |a: usize, b: usize| [a.min(b), a.max(b)];
        for (i, face) in self.faces.iter().enumerate() {
            normals.push(
                glam::Vec3::from_array(render::face_normal(&self.vertices, face).map(|n| n as f32))
                    .normalize_or_zero(),
            );
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                neighbors.entry(key(a, b)).or_default().push(i);
            }
        }
        (neighbors, normals)
    }
    fn interior_faces(&self) -> BTreeSet<usize> {
        let (mut incidence, normals) = self.face_neighbors_and_normals();
        let mut interior = BTreeSet::new();
        if incidence.values().all(|faces| faces.len() <= 2) {
            return interior;
        }
        let areas: Vec<_> = self
            .faces
            .iter()
            .map(|f| {
                glam::DVec3::from_array(render::face_normal(&self.vertices, f)).length() as f32
                    * 0.5
            })
            .collect();
        loop {
            let mut neighbors = vec![Vec::new(); self.faces.len()];
            for faces in incidence.values() {
                if let &[a, b] = faces.as_slice() {
                    neighbors[a].push(b);
                    neighbors[b].push(a);
                }
            }
            let mut groups = vec![usize::MAX; self.faces.len()];
            let mut area = Vec::new();
            for seed in 0..self.faces.len() {
                if groups[seed] != usize::MAX || interior.contains(&seed) {
                    continue;
                }
                let group = area.len();
                groups[seed] = group;
                let mut pending = vec![seed];
                let mut sum = 0.;
                while let Some(i) = pending.pop() {
                    sum += areas[i];
                    for &j in &neighbors[i] {
                        if groups[j] == usize::MAX {
                            groups[j] = group;
                            pending.push(j);
                        }
                    }
                }
                area.push(sum);
            }
            let mut costs = vec![None; area.len()];
            for (&[a, b], faces) in incidence.iter().filter(|(_, f)| f.len() > 2) {
                let length = glam::DVec3::from_array(self.vertices[a])
                    .distance(glam::DVec3::from_array(self.vertices[b]))
                    as f32;
                for &i in faces {
                    let mut count = 0;
                    let mut cost = 0.;
                    for &j in faces {
                        if groups[j] != groups[i] {
                            count += 1;
                            cost += length * normals[i].dot(normals[j]).abs().min(1.).acos();
                        }
                    }
                    if count >= 2 {
                        *costs[groups[i]].get_or_insert(0.) += cost;
                    }
                }
            }
            let mut best = None;
            for (group, cost) in costs.into_iter().enumerate() {
                if let Some(cost) = cost {
                    let score = cost / area[group];
                    if best.is_none_or(|(_, v)| score > v) {
                        best = Some((group, score));
                    }
                }
            }
            let Some((group, _)) = best else {
                break;
            };
            interior.extend((0..groups.len()).filter(|&i| groups[i] == group));
            for faces in incidence.values_mut() {
                faces.retain(|&i| groups[i] != group);
            }
        }
        interior
    }
    fn face_selection(&self, faces: BTreeSet<usize>) -> Value {
        let mut vertices = BTreeSet::new();
        let mut edges = BTreeSet::new();
        for &id in &faces {
            let face = &self.faces[id];
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                vertices.insert(a);
                edges.insert([a.min(b), a.max(b)]);
            }
        }
        json!({"faces":faces,"edges":edges,"vertices":vertices})
    }
    fn face_edge_counts(&self) -> BTreeMap<(usize, usize), usize> {
        let mut face_uses = BTreeMap::<_, usize>::new();
        for face in &self.faces {
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                *face_uses.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        face_uses
    }
    fn unique_edges(&self) -> BTreeSet<(usize, usize)> {
        let mut edges = BTreeSet::new();
        for face in &self.faces {
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                edges.insert((a.min(b), a.max(b)));
            }
        }
        for &[a, b] in &self.edges {
            edges.insert((a.min(b), a.max(b)));
        }
        edges
    }
    fn selected_vertices(
        &self,
        vertices: Vec<usize>,
        edges: Vec<[usize; 2]>,
        faces: Vec<usize>,
    ) -> Result<BTreeSet<usize>, String> {
        let mut selected: BTreeSet<_> = vertices.into_iter().collect();
        for face in faces {
            selected.extend(self.faces.get(face).ok_or("unknown face")?.iter().copied());
        }
        if !edges.is_empty() {
            let key = |a: usize, b: usize| (a.min(b), a.max(b));
            let topology = self.unique_edges();
            for [a, b] in edges {
                if !topology.contains(&key(a, b)) {
                    return Err("unknown edge".into());
                }
                selected.extend([a, b]);
            }
        }
        if selected.last().is_some_and(|&i| i >= self.vertices.len()) {
            return Err("unknown vertex".into());
        }
        Ok(selected)
    }
    fn edit_selection(
        &mut self,
        vertices: Vec<usize>,
        edges: Vec<[usize; 2]>,
        faces: Vec<usize>,
        transform: impl FnMut(usize, [f64; 3]) -> [f64; 3],
    ) -> Result<Value, String> {
        let selected = self.selected_vertices(vertices, edges, faces)?;
        self.edit_vertices(selected, transform)
    }
    fn edit_vertices(
        &mut self,
        selected: BTreeSet<usize>,
        mut transform: impl FnMut(usize, [f64; 3]) -> [f64; 3],
    ) -> Result<Value, String> {
        let mut changes = Vec::with_capacity(selected.len());
        for index in selected {
            let p = self.vertices.get(index).ok_or("unknown vertex")?;
            let next = transform(index, *p);
            if next.iter().any(|v| !v.is_finite()) {
                return Err("transformed coordinate overflow".into());
            }
            changes.push((index, next));
        }
        let count = changes.len();
        for (i, p) in changes {
            self.vertices[i] = p;
        }
        Ok(json!({"affected":count}))
    }
    fn delete_loose(
        &mut self,
        selection: Option<LooseSelection>,
        use_verts: bool,
        use_edges: bool,
        use_faces: bool,
    ) -> Result<Value, String> {
        let topology = self.unique_edges();
        if let Some(s) = &selection {
            if s.vertices.last().is_some_and(|&v| v >= self.vertices.len()) {
                return Err("unknown vertex".into());
            }
            if s.faces.last().is_some_and(|&f| f >= self.faces.len()) {
                return Err("unknown face".into());
            }
            if s.edges
                .iter()
                .any(|&[a, b]| !topology.contains(&(a.min(b), a.max(b))))
            {
                return Err("unknown edge".into());
            }
        }
        let before = (self.vertices.len(), topology.len(), self.faces.len());
        let key = |a: usize, b: usize| (a.min(b), a.max(b));
        let face_uses = self.face_edge_counts();
        let mut candidate = vec![use_verts && selection.is_none(); self.vertices.len()];
        if use_verts && let Some(s) = &selection {
            for &v in &s.vertices {
                candidate[v] = true;
            }
        }
        let mut removed_edges = BTreeSet::new();
        if use_faces {
            let mut index = 0;
            self.faces.retain(|face| {
                let selected = selection.as_ref().is_none_or(|s| s.faces.contains(&index));
                index += 1;
                if !selected {
                    return true;
                }
                let edges = face
                    .iter()
                    .zip(face.iter().cycle().skip(1))
                    .map(|(&a, &b)| key(a, b));
                if edges.clone().all(|e| face_uses[&e] == 1) {
                    removed_edges.extend(edges);
                    for &v in face {
                        candidate[v] = true;
                    }
                    false
                } else {
                    true
                }
            });
        }
        self.edges.retain(|&[a, b]| {
            let edge = key(a, b);
            let selected = selection
                .as_ref()
                .is_none_or(|s| s.edges.contains(&[a, b]) || s.edges.contains(&[b, a]));
            if removed_edges.contains(&edge)
                || (selected && use_edges && !face_uses.contains_key(&edge))
            {
                candidate[a] = true;
                candidate[b] = true;
                false
            } else {
                true
            }
        });
        for &v in self
            .faces
            .iter()
            .flatten()
            .chain(self.edges.iter().flatten())
        {
            candidate[v] = false;
        }
        let mut remap = Vec::with_capacity(candidate.len());
        let mut next = 0;
        self.vertices.retain(|_| {
            let keep = !candidate[remap.len()];
            remap.push(next);
            next += usize::from(keep);
            keep
        });
        for index in self
            .faces
            .iter_mut()
            .flatten()
            .chain(self.edges.iter_mut().flatten())
        {
            *index = remap[*index];
        }
        Ok(
            json!({"vertices":before.0-self.vertices.len(),"edges":before.1-self.unique_edges().len(),"faces":before.2-self.faces.len()}),
        )
    }
    fn delete_only_faces(&mut self, faces: &BTreeSet<usize>) {
        let key = |a: usize, b: usize| [a.min(b), a.max(b)];
        let mut retained: BTreeSet<_> = self.edges.iter().map(|&[a, b]| key(a, b)).collect();
        let mut removed = BTreeSet::new();
        for (index, polygon) in self.faces.iter().enumerate() {
            let edges = if faces.contains(&index) {
                &mut removed
            } else {
                &mut retained
            };
            edges.extend(
                polygon
                    .iter()
                    .zip(polygon.iter().cycle().skip(1))
                    .filter(|(a, b)| a != b)
                    .map(|(&a, &b)| key(a, b)),
            );
        }
        self.edges.extend(removed.difference(&retained).copied());
        let mut index = 0;
        self.faces.retain(|_| {
            let keep = !faces.contains(&index);
            index += 1;
            keep
        });
    }
    fn at_frame(&self, frame: f64, for_render: bool) -> Result<std::borrow::Cow<'_, Mesh>, String> {
        let mut result = modifiers::evaluate(self, for_render, frame)?;
        if self.location_curves.is_some()
            || self.rotation_scale.is_some()
            || !self.translation_keys.is_empty()
        {
            let mut delta = render::sample_keys(&self.translation_keys, frame, [0.; 3])?;
            let mesh = result.to_mut();
            delta = sample_axes(mesh.location_curves.take().as_deref(), frame, delta)?;
            if let Some(tracks) = mesh.rotation_scale.take() {
                let rotation = render::sample_keys(&tracks.rotation_euler, frame, [0.; 3])?;
                let angles = sample_axes(tracks.rotation_curves.as_deref(), frame, rotation)?;
                let axes = if let Some(pair) = tracks.quaternions {
                    glam::DMat3::from_quat(pair[1].quaternion(frame)? * pair[0].quaternion(frame)?)
                        .to_cols_array_2d()
                } else if let Some(track) = tracks.axis_angle {
                    let angles = sample_axes(Some(&track.0.curves), frame, track.0.base)?;
                    glam::DMat3::from_quat(axis_angle_quat(track.1) * axis_angle_quat(angles))
                        .to_cols_array_2d()
                } else if let Some((order, delta)) = tracks.blend_euler {
                    let delta = sample_axes(tracks.delta_rotation_curves.as_deref(), frame, delta)?;
                    let rotation = blend_mesh::ordered_rotation(order, delta)
                        * blend_mesh::ordered_rotation(order, angles);
                    glam::DMat3::from_quat(rotation).to_cols_array_2d()
                } else {
                    render::euler_axes(angles)
                };
                let scale = render::sample_keys(&tracks.scale, frame, [1.; 3])?;
                let scale = sample_axes(tracks.scale_curves.as_deref(), frame, scale)?;
                for p in &mut mesh.vertices {
                    *p = rotate_scale(*p, tracks.pivot, scale, &axes);
                }
            }
            for p in &mut mesh.vertices {
                for k in 0..3 {
                    p[k] += delta[k];
                    if !p[k].is_finite() {
                        return Err("animated position overflow".into());
                    }
                }
            }
            mesh.translation_keys.clear();
        }
        if let Some(columns) = self.parent_matrix.as_deref() {
            let matrix = glam::DMat4::from_cols_array(columns);
            let mesh = result.to_mut();
            for p in &mut mesh.vertices {
                *p = matrix.transform_point3((*p).into()).to_array();
                if !p.iter().all(|v| v.is_finite()) {
                    return Err("parent transform overflow".into());
                }
            }
            mesh.parent_matrix = None;
        }
        Ok(result)
    }
}

type Scene = BTreeMap<String, Mesh>;

fn insert(scene: &mut Scene, name: String, mesh: Mesh) -> Result<Value, String> {
    if name.trim().is_empty() || name.chars().any(char::is_control) || scene.contains_key(&name) {
        return Err("object name must be nonempty, single-line and unique".into());
    }
    if mesh
        .edges
        .iter()
        .any(|&[a, b]| a == b || a >= mesh.vertices.len() || b >= mesh.vertices.len())
    {
        return Err("invalid edge endpoints".into());
    }
    if mesh.vertices.iter().flatten().any(|v| !v.is_finite())
        || mesh
            .faces
            .iter()
            .any(|f| f.len() < 3 || f.iter().any(|&i| i >= mesh.vertices.len()))
    {
        return Err("invalid coordinate or polygon".into());
    }
    scene.insert(name.clone(), mesh);
    Ok(json!({"name":name}))
}

fn merge_meshes(scene: &mut Scene, mut imported: Scene) -> Result<Value, String> {
    if let Some(name) = imported.keys().find(|name| scene.contains_key(*name)) {
        return Err(format!("object already exists: {name}"));
    }
    let result = json!({"names": imported.keys().collect::<Vec<_>>()});
    scene.append(&mut imported);
    Ok(result)
}

fn set_modifiers(mesh: &mut Mesh, modifiers: Vec<modifiers::Modifier>) -> Result<Value, String> {
    let previous = std::mem::replace(&mut mesh.modifiers, modifiers);
    if let Err(err) = modifiers::evaluate(mesh, false, 0.) {
        mesh.modifiers = previous;
        return Err(err);
    }
    Ok(json!({"count":mesh.modifiers.len()}))
}

fn shared_boundary(
    mesh: &Mesh,
    [a, b]: [usize; 2],
) -> Result<(usize, usize, Vec<usize>, usize), String> {
    if a == b {
        return Err("expected distinct endpoints".into());
    }
    let mut sides = Vec::new();
    for (index, face) in mesh.faces.iter().enumerate() {
        for (corner, (&x, &y)) in face.iter().zip(face.iter().cycle().skip(1)).enumerate() {
            if (x == a && y == b) || (x == b && y == a) {
                sides.push((index, corner));
            }
        }
    }
    let &[(first, i), (second, j)] = sides.as_slice() else {
        return Err("expected exactly two incident faces".into());
    };
    if first == second {
        return Err("shared edge repeats within face".into());
    }
    let f = &mesh.faces[first];
    let g = &mesh.faces[second];
    // Walk the first face starting just after the shared edge. Append the
    // interior of the second boundary path, choosing its direction to match.
    let mut merged: Vec<_> = f
        .iter()
        .cycle()
        .skip(i + 1)
        .take(f.len())
        .copied()
        .collect();
    if f[i] != g[j] {
        merged.extend(g.iter().cycle().skip(j + 2).take(g.len() - 2).copied());
    } else {
        merged.extend((1..g.len() - 1).map(|k| g[(j + g.len() - k) % g.len()]));
    }
    if merged.iter().collect::<BTreeSet<_>>().len() != merged.len() {
        return Err("merged boundary repeats a vertex".into());
    }
    Ok((first, second, merged, f.len() - 1))
}

fn execute(scene: &mut Scene, request: Request) -> Result<Value, String> {
    match request {
        Request::Cube { name, size, center } => {
            if size <= 0.0 {
                return Err("size must be positive".into());
            }
            let mut vertices = Vec::new();
            for x in [-1., 1.] {
                for y in [-1., 1.] {
                    for z in [-1., 1.] {
                        vertices.push([
                            center[0] + x * size / 2.,
                            center[1] + y * size / 2.,
                            center[2] + z * size / 2.,
                        ]);
                    }
                }
            }
            let faces = vec![
                vec![0, 1, 3, 2],
                vec![4, 6, 7, 5],
                vec![0, 4, 5, 1],
                vec![2, 3, 7, 6],
                vec![0, 2, 6, 4],
                vec![1, 5, 7, 3],
            ];
            insert(
                scene,
                name,
                Mesh {
                    vertices,
                    faces,
                    edges: vec![],
                    imported_uvs: None,
                    material: None,
                    modifiers: vec![],
                    location_curves: None,
                    translation_keys: vec![],
                    parent_matrix: None,
                    rotation_scale: None,
                },
            )
        }
        Request::Mesh { name, mesh } => insert(scene, name, mesh),
        Request::DuplicateFaces {
            name,
            faces,
            offset,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            mesh.duplicate_geometry(Vec::new(), Vec::new(), faces, offset)
        }
        Request::DuplicateGeometry {
            name,
            vertices,
            edges,
            faces,
            offset,
        } => scene
            .get_mut(&name)
            .ok_or("unknown object")?
            .duplicate_geometry(vertices, edges, faces, offset),
        Request::RotateEdge {
            name,
            edge,
            reverse,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let (first, second, boundary, split) = shared_boundary(mesh, edge)?;
            let len = boundary.len();
            let step = if reverse { len - 1 } else { 1 };
            let left = step;
            let right = (split + step) % len;
            let diagonal = [boundary[left], boundary[right]];
            let same_edge = |a: usize, b: usize| [a, b] == diagonal || [b, a] == diagonal;
            if mesh.edges.iter().any(|&[a, b]| same_edge(a, b))
                || mesh.faces.iter().any(|face| {
                    face.iter()
                        .zip(face.iter().cycle().skip(1))
                        .any(|(&a, &b)| same_edge(a, b))
                })
            {
                return Err("rotated edge already exists".into());
            }
            let path = |start: usize, end: usize| {
                boundary
                    .iter()
                    .cycle()
                    .skip(start)
                    .take((len + end - start) % len + 1)
                    .copied()
                    .collect()
            };
            mesh.faces[first] = path(left, right);
            mesh.faces[second] = path(right, left);
            mesh.edges
                .retain(|&[a, b]| [a, b] != edge && [b, a] != edge);
            Ok(json!({"edge":diagonal,"faces":[first,second]}))
        }
        Request::DissolveEdge { name, edge: [a, b] } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let (first, second, merged, _) = shared_boundary(mesh, [a, b])?;
            mesh.faces[first] = merged;
            mesh.faces.remove(second);
            mesh.edges
                .retain(|&[x, y]| !((x == a && y == b) || (x == b && y == a)));
            Ok(json!({"face":first,"removed_face":second}))
        }
        Request::PokeFaces {
            name,
            faces,
            offset,
            center_mode,
            use_relative_offset,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let mut centers = Vec::new();
            for &index in &faces {
                let face = mesh.faces.get(index).ok_or("unknown face")?;
                let normal = render::face_normal(&mesh.vertices, face);
                let length = normal[0].hypot(normal[1]).hypot(normal[2]);
                let points = face.iter().map(|&v| mesh.vertices[v]);
                let distance =
                    |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]);
                let median = || {
                    std::array::from_fn(|k| points.clone().map(|p| p[k] / face.len() as f64).sum())
                };
                let mut center = match center_mode {
                    PokeCenter::Median => median(),
                    PokeCenter::Bounds => std::array::from_fn(|k| {
                        let coords = points.clone().map(|p| p[k]);
                        coords.clone().fold(f64::INFINITY, f64::min) * 0.5
                            + coords.fold(f64::NEG_INFINITY, f64::max) * 0.5
                    }),
                    PokeCenter::MedianWeighted => {
                        let mut sum = [0.; 3];
                        let mut perimeter = 0.;
                        for (a, b) in points.clone().zip(points.clone().cycle().skip(1)) {
                            let edge = distance(a, b);
                            perimeter += edge;
                            for k in 0..3 {
                                sum[k] += (0.5 * a[k] + 0.5 * b[k]) * edge;
                            }
                        }
                        if perimeter == 0. {
                            median()
                        } else {
                            sum.map(|v| v / perimeter)
                        }
                    }
                };
                if length > 0. && offset != 0. {
                    let scale = if use_relative_offset {
                        points
                            .map(|p| distance(p, center) / face.len() as f64)
                            .sum()
                    } else {
                        1.
                    };
                    for k in 0..3 {
                        center[k] += normal[k] / length * offset * scale;
                    }
                }
                if !center.iter().all(|c| c.is_finite()) {
                    return Err("poke coordinate overflow".into());
                }
                centers.push(center);
            }
            let mut results = BTreeMap::new();
            for (index, center) in faces.into_iter().zip(centers) {
                let vertex = mesh.vertices.len();
                mesh.vertices.push(center);
                let boundary = std::mem::take(&mut mesh.faces[index]);
                let mut triangles = Vec::with_capacity(boundary.len());
                for (&a, &b) in boundary.iter().zip(boundary.iter().cycle().skip(1)) {
                    let triangle = vec![a, b, vertex];
                    if triangles.is_empty() {
                        mesh.faces[index] = triangle;
                        triangles.push(index);
                    } else {
                        triangles.push(mesh.faces.len());
                        mesh.faces.push(triangle);
                    }
                }
                results.insert(index, json!({"vertex":vertex,"faces":triangles}));
            }
            Ok(json!({"results":results}))
        }
        Request::TriangulateFaces {
            name,
            faces,
            quad_method,
            ngon_method,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let mut replacements = Vec::new();
            for index in faces {
                let face = mesh.faces.get(index).ok_or("unknown face")?;
                let mut triangles = Vec::new();
                quad_method.triangulate(&mesh.vertices, face, ngon_method, &mut triangles)?;
                // Edit-mode BMesh keeps the last triangle at the source face index.
                triangles.rotate_right(1);
                replacements.push((index, triangles));
            }
            let mut result = BTreeMap::new();
            let mut boundary = BTreeSet::new();
            for (index, triangles) in replacements {
                let mut indices = Vec::with_capacity(triangles.len());
                for (i, triangle) in triangles.into_iter().enumerate() {
                    if !mesh.edges.is_empty() {
                        for (&a, &b) in triangle.iter().zip(triangle.iter().cycle().skip(1)) {
                            boundary.insert([a.min(b), a.max(b)]);
                        }
                    }
                    if i == 0 {
                        mesh.faces[index] = triangle;
                        indices.push(index);
                    } else {
                        indices.push(mesh.faces.len());
                        mesh.faces.push(triangle);
                    }
                }
                result.insert(index, indices);
            }
            mesh.edges
                .retain(|&[a, b]| !boundary.contains(&[a.min(b), a.max(b)]));
            Ok(json!({"faces":result}))
        }
        Request::SplitFace {
            name,
            face,
            diagonal: [a, b],
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let polygon = mesh.faces.get(face).ok_or("unknown face")?;
            if polygon.iter().collect::<BTreeSet<_>>().len() != polygon.len() {
                return Err("face contains repeated vertices".into());
            }
            let corner = |v| {
                polygon
                    .iter()
                    .position(|&index| index == v)
                    .ok_or("diagonal vertex is not on face")
            };
            let (i, j) = (corner(a)?, corner(b)?);
            let (start, end) = (i.min(j), i.max(j));
            if end - start <= 1 || end - start == polygon.len() - 1 {
                return Err("diagonal requires nonadjacent vertices".into());
            }
            if !polygon::diagonal_inside(&mesh.vertices, polygon, a, b) {
                return Err("diagonal must lie inside face".into());
            }
            let first = polygon[start..=end].to_vec();
            let second = polygon[end..]
                .iter()
                .chain(&polygon[..=start])
                .copied()
                .collect();
            let new_index = mesh.faces.len();
            mesh.faces[face] = first;
            mesh.faces.push(second);
            mesh.edges
                .retain(|&[x, y]| !((x == a && y == b) || (x == b && y == a)));
            Ok(json!({"faces":[face,new_index],"edge":[a,b]}))
        }
        Request::SplitEdge {
            name,
            edge: [a, b],
            factor,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            if a == b || a >= mesh.vertices.len() || b >= mesh.vertices.len() {
                return Err("invalid edge endpoints".into());
            }
            if !(0.0 < factor && factor < 1.0) {
                return Err("split factor must be strictly between zero and one".into());
            }
            let matches = |x, y| (x == a && y == b) || (x == b && y == a);
            let point: [f64; 3] = std::array::from_fn(|k| {
                (1. - factor) * mesh.vertices[a][k] + factor * mesh.vertices[b][k]
            });
            if point.iter().any(|v| !v.is_finite()) {
                return Err("split coordinate overflow".into());
            }
            let new_index = mesh.vertices.len();
            let mut found = false;
            for face in &mut mesh.faces {
                if !face
                    .iter()
                    .zip(face.iter().cycle().skip(1))
                    .any(|(&x, &y)| matches(x, y))
                {
                    continue;
                }
                let mut split = Vec::with_capacity(face.len() + 1);
                for (&x, &y) in face.iter().zip(face.iter().cycle().skip(1)) {
                    split.push(x);
                    if matches(x, y) {
                        split.push(new_index);
                    }
                }
                *face = split;
                found = true;
            }
            let mut extra = Vec::new();
            for edge in &mut mesh.edges {
                if matches(edge[0], edge[1]) {
                    extra.push([new_index, edge[1]]);
                    edge[1] = new_index;
                    found = true;
                }
            }
            if !found {
                return Err("unknown edge".into());
            }
            mesh.edges.extend(extra);
            mesh.vertices.push(point);
            Ok(json!({"vertex":new_index,"position":point}))
        }
        Request::SetVertexPositions { name, positions } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            if positions.iter().any(|(v, _)| *v >= mesh.vertices.len()) {
                return Err("unknown vertex".into());
            }
            if positions
                .iter()
                .flat_map(|(_, point)| point)
                .any(|v| !v.is_finite())
            {
                return Err("invalid vertex coordinate".into());
            }
            let count = positions.len();
            for (index, p) in positions {
                mesh.vertices[index] = p;
            }
            Ok(json!({"affected":count}))
        }
        Request::AddVertices { name, positions } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            if positions.iter().flatten().any(|x| !x.is_finite()) {
                return Err("invalid vertex coordinate".into());
            }
            let start = mesh.vertices.len();
            mesh.vertices.extend(positions);
            Ok(json!({"vertices":(start..mesh.vertices.len()).collect::<Vec<_>>()}))
        }
        Request::MakeEdgeFace { name, vertices } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let distinct: BTreeSet<_> = vertices.iter().copied().collect();
            if vertices.len() < 2 || distinct.len() != vertices.len() {
                return Err("expected at least two distinct vertices without repetitions".into());
            }
            if distinct.last().is_some_and(|i| *i >= mesh.vertices.len()) {
                return Err("unknown vertex".into());
            }
            let edge = |a: usize, b: usize| [a.min(b), a.max(b)];
            let boundary = |face: &[usize]| -> BTreeSet<[usize; 2]> {
                face.iter()
                    .zip(face.iter().cycle().skip(1))
                    .map(|(&a, &b)| edge(a, b))
                    .collect()
            };
            if let [a, b] = vertices[..] {
                let pair = edge(a, b);
                if mesh.edges.iter().any(|&[x, y]| edge(x, y) == pair)
                    || mesh.faces.iter().any(|face| {
                        face.iter()
                            .zip(face.iter().cycle().skip(1))
                            .any(|(&x, &y)| edge(x, y) == pair)
                    })
                {
                    return Err("edge already exists".into());
                }
                mesh.edges.push([a, b]);
                Ok(json!({"edge":[a,b]}))
            } else {
                let sides = boundary(&vertices);
                if mesh
                    .faces
                    .iter()
                    .any(|f| f.len() == vertices.len() && boundary(f) == sides)
                {
                    return Err("face already exists".into());
                }
                mesh.edges.retain(|&[a, b]| !sides.contains(&edge(a, b)));
                let index = mesh.faces.len();
                mesh.faces.push(vertices);
                Ok(json!({"face":index}))
            }
        }
        Request::MergeVerticesTarget {
            name,
            vertices,
            target,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            Ok(json!({"vertex":weld::merge(mesh,&vertices,Some(target))?}))
        }
        Request::MergeByDistance {
            use_centroid,
            use_unselected,
            name,
            vertices,
            distance,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            Ok(
                json!({"removed":weld::remove_doubles(mesh,&vertices,distance,use_unselected,use_centroid)?}),
            )
        }
        Request::MergeVerticesCenter { name, vertices } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            Ok(json!({"vertex":weld::merge(mesh,&vertices,None)?}))
        }
        Request::SelectNonManifoldVertices { name } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            Ok(json!({"vertices":mesh.non_manifold_vertices()}))
        }
        Request::SelectNonManifoldEdges {
            name,
            use_wire,
            use_boundary,
            use_multi_face,
            use_non_contiguous,
        } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            let mut incidence = BTreeMap::<[usize; 2], (usize, isize)>::new();
            for &[a, b] in &mesh.edges {
                incidence.entry([a.min(b), a.max(b)]).or_default();
            }
            for face in &mesh.faces {
                for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                    let (uses, winding) = incidence.entry([a.min(b), a.max(b)]).or_default();
                    *uses += 1;
                    *winding += if a < b { 1 } else { -1 };
                }
            }
            let edges: Vec<_> = incidence
                .into_iter()
                .filter_map(|(edge, (uses, winding))| {
                    let selected = match uses {
                        0 => use_wire,
                        1 => use_boundary,
                        2 => use_non_contiguous && winding != 0,
                        _ => use_multi_face,
                    };
                    selected.then_some(edge)
                })
                .collect();
            let vertices: BTreeSet<_> = edges.iter().flatten().copied().collect();
            Ok(json!({"edges":edges,"vertices":vertices}))
        }
        Request::SelectInteriorFaces { name } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            Ok(mesh.face_selection(mesh.interior_faces()))
        }
        Request::RegionToLoop { name, faces } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            let total = mesh.face_edge_counts();
            let mut selected = BTreeMap::<_, usize>::new();
            for id in faces {
                let face = mesh.faces.get(id).ok_or("unknown face")?;
                for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                    *selected.entry((a.min(b), a.max(b))).or_default() += 1;
                }
            }
            let edges: BTreeSet<_> = selected
                .into_iter()
                .filter_map(|(key, count)| {
                    (total[&key] == 1 || count < total[&key]).then_some([key.0, key.1])
                })
                .collect();
            let vertices: BTreeSet<_> = edges.iter().flatten().copied().collect();
            let faces: Vec<_> = mesh
                .faces
                .iter()
                .enumerate()
                .filter_map(|(i, f)| {
                    f.iter()
                        .zip(f.iter().cycle().skip(1))
                        .all(|(&a, &b)| edges.contains(&[a.min(b), a.max(b)]))
                        .then_some(i)
                })
                .collect();
            Ok(json!({"vertices":vertices,"edges":edges,"faces":faces}))
        }
        Request::EdgeEndpoints { name, edge_indices } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            let edges = edge_indices
                .into_iter()
                .map(|index| {
                    mesh.edges
                        .get(index)
                        .ok_or_else(|| format!("unknown explicit edge {index}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(json!({"edges":edges}))
        }
        Request::FaceVertices { name, face_indices } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            let faces = face_indices
                .into_iter()
                .map(|index| {
                    mesh.faces
                        .get(index)
                        .ok_or_else(|| format!("unknown face {index}"))
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(json!({"faces":faces}))
        }
        Request::SelectLoose { name, mode } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            match mode {
                SelectionMode::Vertex => {
                    let mut isolated = vec![true; mesh.vertices.len()];
                    for &v in mesh
                        .faces
                        .iter()
                        .flatten()
                        .chain(mesh.edges.iter().flatten())
                    {
                        isolated[v] = false;
                    }
                    let vertices: Vec<_> = isolated
                        .into_iter()
                        .enumerate()
                        .filter_map(|(i, loose)| loose.then_some(i))
                        .collect();
                    Ok(json!({"vertices":vertices,"edges":[],"faces":[]}))
                }
                SelectionMode::Edge => {
                    let uses = mesh.face_edge_counts();
                    let edges: BTreeSet<_> = mesh
                        .edges
                        .iter()
                        .filter_map(|&[a, b]| {
                            let key = (a.min(b), a.max(b));
                            (!uses.contains_key(&key)).then_some([key.0, key.1])
                        })
                        .collect();
                    let vertices: BTreeSet<_> = edges.iter().flatten().copied().collect();
                    Ok(json!({"vertices":vertices,"edges":edges,"faces":[]}))
                }
                SelectionMode::Face => {
                    let uses = mesh.face_edge_counts();
                    let faces = mesh
                        .faces
                        .iter()
                        .enumerate()
                        .filter_map(|(i, f)| {
                            f.iter()
                                .zip(f.iter().cycle().skip(1))
                                .all(|(&a, &b)| uses[&(a.min(b), a.max(b))] == 1)
                                .then_some(i)
                        })
                        .collect();
                    Ok(mesh.face_selection(faces))
                }
            }
        }
        Request::SelectFaceBySides {
            name,
            number,
            comparison,
            mut faces,
            extend,
        } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            if faces.last().is_some_and(|&i| i >= mesh.faces.len()) {
                return Err("unknown face".into());
            }
            if !extend {
                faces.clear();
            }
            let number = number.clamp(3, i32::MAX as usize);
            faces.extend(mesh.faces.iter().enumerate().filter_map(|(i, f)| {
                let matches = match comparison {
                    CountComparison::Less => f.len() < number,
                    CountComparison::Greater => f.len() > number,
                    CountComparison::Equal => f.len() == number,
                    CountComparison::NotEqual => f.len() != number,
                };
                matches.then_some(i)
            }));
            Ok(mesh.face_selection(faces))
        }
        Request::SelectLinkedFlatFaces {
            name,
            mut faces,
            sharpness,
        } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            if faces.last().is_some_and(|&i| i >= mesh.faces.len()) {
                return Err("unknown face".into());
            }
            let (neighbors, normals) = mesh.face_neighbors_and_normals();
            let limit = sharpness
                .clamp(0.01_f32.to_radians(), std::f32::consts::PI)
                .cos();
            let mut pending: Vec<_> = faces.iter().copied().collect();
            while let Some(i) = pending.pop() {
                let face = &mesh.faces[i];
                for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                    let key = [a.min(b), a.max(b)];
                    for &other in &neighbors[&key] {
                        if normals[i].dot(normals[other]) > limit && faces.insert(other) {
                            pending.push(other);
                        }
                    }
                }
            }
            Ok(mesh.face_selection(faces))
        }
        Request::SelectSharpEdges { name, sharpness } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            let limit = sharpness
                .clamp(0.01_f32.to_radians(), std::f32::consts::PI)
                .cos();
            let (neighbors, normals) = mesh.face_neighbors_and_normals();
            let key = |a: usize, b: usize| [a.min(b), a.max(b)];
            let edges: BTreeSet<_> = neighbors
                .into_iter()
                .filter_map(|(edge, faces)| match faces.as_slice() {
                    &[a, b] if normals[a].dot(normals[b]) < limit => Some(edge),
                    _ => None,
                })
                .collect();
            let vertices: BTreeSet<_> = edges.iter().flatten().copied().collect();
            let faces: Vec<_> = mesh
                .faces
                .iter()
                .enumerate()
                .filter_map(|(i, f)| {
                    f.iter()
                        .zip(f.iter().cycle().skip(1))
                        .all(|(&a, &b)| edges.contains(&key(a, b)))
                        .then_some(i)
                })
                .collect();
            Ok(json!({"vertices":vertices,"edges":edges,"faces":faces}))
        }
        Request::SelectLinked {
            name,
            vertices,
            edges,
            faces,
        } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            let mut selected = mesh.selected_vertices(vertices, edges, faces)?;
            let topology = mesh.unique_edges();
            let mut adjacent = vec![Vec::new(); mesh.vertices.len()];
            for &(a, b) in &topology {
                adjacent[a].push(b);
                adjacent[b].push(a);
            }
            let mut pending: Vec<_> = selected.iter().copied().collect();
            while let Some(v) = pending.pop() {
                for &other in &adjacent[v] {
                    if selected.insert(other) {
                        pending.push(other);
                    }
                }
            }
            let edges: Vec<_> = topology
                .into_iter()
                .filter(|(a, _)| selected.contains(a))
                .collect();
            let faces: Vec<_> = mesh
                .faces
                .iter()
                .enumerate()
                .filter_map(|(i, f)| selected.contains(&f[0]).then_some(i))
                .collect();
            Ok(json!({"vertices":selected,"edges":edges,"faces":faces}))
        }
        Request::DeleteLoose {
            name,
            selection,
            use_verts,
            use_edges,
            use_faces,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            mesh.delete_loose(selection, use_verts, use_edges, use_faces)
        }
        Request::DeleteVertices { name, vertices } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            if vertices.last().is_some_and(|i| *i >= mesh.vertices.len()) {
                return Err("unknown vertex".into());
            }
            if !vertices.is_empty() {
                let faces = mesh
                    .faces
                    .iter()
                    .enumerate()
                    .filter_map(|(i, f)| f.iter().any(|v| vertices.contains(v)).then_some(i))
                    .collect();
                mesh.delete_only_faces(&faces);
                let mut remap = Vec::with_capacity(mesh.vertices.len());
                let mut next = 0;
                mesh.vertices.retain(|_| {
                    let keep = !vertices.contains(&remap.len());
                    remap.push(next);
                    next += usize::from(keep);
                    keep
                });
                mesh.edges.retain_mut(|edge| {
                    if edge.iter().any(|v| vertices.contains(v)) {
                        return false;
                    }
                    *edge = edge.map(|v| remap[v]);
                    true
                });
                for v in mesh.faces.iter_mut().flatten() {
                    *v = remap[*v];
                }
            }
            Ok(json!({"affected":vertices.len()}))
        }
        Request::DeleteEdgesFaces { name, edges } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let key = |[a, b]: [usize; 2]| [a.min(b), a.max(b)];
            let selected: BTreeSet<_> = edges.into_iter().map(key).collect();
            let mut missing = selected.clone();
            for &edge in &mesh.edges {
                missing.remove(&key(edge));
            }
            let mut faces = BTreeSet::new();
            for (index, face) in mesh.faces.iter().enumerate() {
                for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                    let edge = key([a, b]);
                    if selected.contains(&edge) {
                        missing.remove(&edge);
                        faces.insert(index);
                    }
                }
            }
            if !missing.is_empty() {
                return Err("unknown edge".into());
            }
            mesh.delete_only_faces(&faces);
            mesh.edges.retain(|&edge| !selected.contains(&key(edge)));
            Ok(json!({"affected":selected.len(),"removed_faces":faces.len()}))
        }
        Request::DeleteOnlyFaces { name, faces } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            if faces.last().is_some_and(|i| *i >= mesh.faces.len()) {
                return Err("unknown face".into());
            }
            mesh.delete_only_faces(&faces);
            Ok(json!({"affected":faces.len()}))
        }
        Request::RecalculateNormals {
            name,
            faces,
            inside,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            Ok(json!({"affected":normals::recalculate(mesh,&faces,inside)?}))
        }
        Request::FlipNormals { name, faces } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            if faces.last().is_some_and(|i| *i >= mesh.faces.len()) {
                return Err("unknown face".into());
            }
            for &index in &faces {
                // Preserve the first corner while reversing the face loop.
                mesh.faces[index][1..].reverse();
            }
            Ok(json!({"affected":faces.len()}))
        }
        Request::TranslateSelection {
            name,
            vertices,
            edges,
            faces,
            offset,
        } => scene
            .get_mut(&name)
            .ok_or("unknown object")?
            .edit_selection(vertices, edges, faces, |_, p| {
                std::array::from_fn(|k| p[k] + offset[k])
            }),
        Request::SmoothVertices {
            name,
            vertices,
            edges,
            faces,
            factor,
            repeat,
            axes,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let selected = mesh.selected_vertices(vertices, edges, faces)?;
            let mut neighbors = vec![Vec::new(); mesh.vertices.len()];
            for (a, b) in mesh.unique_edges() {
                neighbors[a].push(b);
                neighbors[b].push(a);
            }
            let mut positions = mesh.vertices.clone();
            let mut changes = Vec::with_capacity(selected.len());
            for _ in 0..repeat {
                for &i in &selected {
                    if neighbors[i].is_empty() {
                        continue;
                    }
                    let mut point = positions[i];
                    for k in 0..3 {
                        if axes[k] {
                            let mean: f64 = neighbors[i]
                                .iter()
                                .map(|&v| positions[v][k] / neighbors[i].len() as f64)
                                .sum();
                            point[k] = (1. - factor) * point[k] + factor * mean;
                        }
                    }
                    if !point.iter().all(|v| v.is_finite()) {
                        return Err("smooth coordinate overflow".into());
                    }
                    changes.push((i, point));
                }
                for (i, p) in changes.drain(..) {
                    positions[i] = p;
                }
            }
            mesh.vertices = positions;
            Ok(json!({"affected":selected.len()}))
        }
        Request::ToSphere {
            name,
            vertices,
            edges,
            faces,
            pivot,
            factor,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let selected = mesh.selected_vertices(vertices, edges, faces)?;
            if selected.is_empty() {
                return Ok(json!({"affected":0}));
            }
            let count = selected.len() as f64;
            let center = glam::DVec3::from_array(pivot.unwrap_or_else(|| {
                std::array::from_fn(|k| {
                    let coords = selected.iter().map(|&i| mesh.vertices[i][k]);
                    coords.clone().fold(f64::INFINITY, f64::min) * 0.5
                        + coords.fold(f64::NEG_INFINITY, f64::max) * 0.5
                })
            }));
            let length = |v: glam::DVec3| v.x.hypot(v.y).hypot(v.z);
            let radius: f64 = selected
                .iter()
                .map(|&i| length(glam::DVec3::from_array(mesh.vertices[i]) - center) / count)
                .sum();
            let factor = factor.clamp(0., 1.);
            mesh.edit_vertices(selected, |_, p| {
                let point = glam::DVec3::from_array(p);
                let delta = point - center;
                let distance = length(delta);
                if distance == 0. || factor == 0. {
                    return p;
                }
                point
                    .lerp(center + (delta / distance) * radius, factor)
                    .to_array()
            })
        }
        Request::ShrinkFatten {
            name,
            vertices,
            edges,
            faces,
            use_even_offset,
            distance,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let face_selection = (!faces.is_empty() && vertices.is_empty() && edges.is_empty())
                .then(|| faces.iter().copied().collect::<BTreeSet<_>>());
            let normals = match &face_selection {
                Some(indices) => sculpt::selected_face_normals(mesh, indices),
                None => sculpt::point_normals(mesh),
            };
            let factors = use_even_offset.then(|| {
                let selected = vertices
                    .iter()
                    .chain(edges.iter().flatten())
                    .chain(faces.iter().filter_map(|&f| mesh.faces.get(f)).flatten())
                    .copied()
                    .collect();
                sculpt::shell_factors(mesh, &normals, &selected, face_selection.as_ref())
            });
            mesh.edit_selection(vertices, edges, faces, |i, p| {
                let offset = distance * factors.as_ref().map_or(1., |f| f[i]);
                std::array::from_fn(|k| p[k] + f64::from(normals[i][k]) * offset)
            })
        }
        Request::RandomizeVertices {
            name,
            vertices,
            edges,
            faces,
            offset,
            seed,
            uniform,
            normal,
        } => {
            if !(0.0..=1.0).contains(&uniform) || !(0.0..=1.0).contains(&normal) {
                return Err("uniform and normal must be within [0, 1]".into());
            }
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let normals = (normal > 0.).then(|| sculpt::point_normals(mesh));
            let mut numbers = blender_random(seed);
            let mut sample = || numbers.next().unwrap() as f32 / 2147483648.;
            mesh.edit_selection(vertices, edges, faces, |index, p| {
                let magnitude = offset * (uniform + (1. - uniform) * sample());
                let z = 2. * sample() - 1.;
                let r2 = 1. - z * z;
                let mut direction = if r2 > 0. {
                    let (sin, cos) = (std::f32::consts::TAU * sample()).sin_cos();
                    glam::Vec3::new(r2.sqrt() * cos, r2.sqrt() * sin, z)
                } else {
                    glam::Vec3::Z
                };
                if let Some(normals) = &normals {
                    let mut n = glam::Vec3::from_array(normals[index]);
                    if direction.dot(n) < 0. {
                        n = -n;
                    }
                    let cosine = direction.dot(n);
                    direction = if cosine >= 1. - f32::EPSILON {
                        direction.lerp(n, normal)
                    } else {
                        let angle = cosine.acos();
                        (direction * ((1. - normal) * angle).sin() + n * (normal * angle).sin())
                            / angle.sin()
                    };
                }
                std::array::from_fn(|k| f64::from(p[k] as f32 + direction[k] * magnitude))
            })
        }
        Request::TransformSelectionMatrix {
            name,
            vertices,
            edges,
            faces,
            matrix,
        } => scene
            .get_mut(&name)
            .ok_or("unknown object")?
            .edit_selection(vertices, edges, faces, |_, [x, y, z]| {
                matrix.map(|[a, b, c, d]| a * x + b * y + c * z + d)
            }),
        Request::TransformSelection {
            name,
            vertices,
            edges,
            faces,
            pivot,
            scale,
            rotation_euler,
            offset,
        } => {
            let axes = render::euler_axes(rotation_euler);
            scene
                .get_mut(&name)
                .ok_or("unknown object")?
                .edit_selection(vertices, edges, faces, |_, p| {
                    let rotated = rotate_scale(p, pivot, scale, &axes);
                    std::array::from_fn(|k| rotated[k] + offset[k])
                })
        }
        Request::Subdivide { name } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            *mesh = subdivision::subdivide(mesh, false)?;
            Ok(json!({"vertices":mesh.vertices.len(),"faces":mesh.faces.len()}))
        }
        Request::ExtrudeIndividualFaces {
            name,
            faces,
            distance,
        } => extrude::individual_faces(
            scene.get_mut(&name).ok_or("unknown object")?,
            faces,
            distance,
        ),
        Request::ExtrudeVertices {
            name,
            vertices,
            offset,
        } => extrude::vertices(
            scene.get_mut(&name).ok_or("unknown object")?,
            vertices,
            offset,
        ),
        Request::ExtrudeEdges {
            name,
            edges,
            offset,
        } => extrude::edges(scene.get_mut(&name).ok_or("unknown object")?, edges, offset),
        Request::Extrude {
            name,
            faces,
            offset,
            keep_base,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            extrude::region(mesh, faces, offset, keep_base)
        }
        Request::ApplyModifiers {
            name,
            count,
            frame,
            for_render,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let applied = count.unwrap_or(mesh.modifiers.len());
            modifiers::apply_prefix(mesh, applied, frame, for_render)?;
            Ok(json!({"applied":applied,"vertices":mesh.vertices.len(),"faces":mesh.faces.len()}))
        }
        Request::EditModifiers { name, edits } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let mut stack = mesh.modifiers.clone();
            for edit in edits {
                edit.apply(&mut stack)?;
            }
            set_modifiers(mesh, stack)
        }
        Request::SetModifiers { name, modifiers } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            set_modifiers(mesh, modifiers)
        }
        Request::SetRotationScaleKeys { name, mut tracks } => {
            render::prepare_keys(&mut tracks.rotation_euler)?;
            render::prepare_keys(&mut tracks.scale)?;
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let count = tracks.rotation_euler.len() + tracks.scale.len();
            mesh.rotation_scale = (count != 0).then_some(tracks);
            Ok(json!({"keys":count}))
        }
        Request::SetTranslationKeys { name, mut keys } => {
            render::prepare_keys(&mut keys)?;
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            mesh.location_curves = None;
            mesh.translation_keys = keys;
            Ok(json!({"keys":mesh.translation_keys.len()}))
        }
        Request::EvaluatedMesh {
            name,
            frame,
            for_render,
        } => Ok(json!(
            scene
                .get(&name)
                .ok_or("unknown object")?
                .at_frame(frame, for_render)?
        )),
        Request::SculptGrab {
            falloff,
            name,
            center,
            radius,
            delta,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let count = sculpt::stroke(mesh, center, radius, sculpt::Brush::Grab(delta), falloff)?;
            Ok(json!({"affected":count}))
        }
        Request::SculptInflate {
            falloff,
            name,
            center,
            radius,
            strength,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let count = sculpt::stroke(
                mesh,
                center,
                radius,
                sculpt::Brush::Inflate(strength),
                falloff,
            )?;
            Ok(json!({"affected":count}))
        }
        Request::SculptDraw {
            falloff,
            name,
            center,
            radius,
            strength,
            normal,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            let count = sculpt::draw(mesh, center, radius, strength, normal, falloff)?;
            Ok(json!({"affected":count}))
        }
        Request::SculptStroke {
            falloff,
            name,
            samples,
            mirror_axes,
        } => {
            let mesh = scene.get_mut(&name).ok_or("unknown object")?;
            Ok(json!({"affected":sculpt::stroke_path(mesh,samples,mirror_axes,falloff)?}))
        }
        Request::Scene => Ok(json!(scene)),
        Request::SeparateLoose { name } => separate::loose(scene, name),
        Request::DuplicateObject { name, new_name } => {
            let copy = scene.get(&name).ok_or("unknown object")?.clone();
            insert(scene, new_name, copy)
        }
        Request::Remove { name } => scene
            .remove(&name)
            .map(|_| json!(name))
            .ok_or_else(|| "unknown object".into()),
        Request::ExportBlend {
            path,
            frame,
            compress,
            materials,
            uv_maps,
        } => blend_write::export(scene, &path, frame, &uv_maps, compress, &materials),
        Request::ExportBlendPositions {
            uv_maps,
            update_topology,
            template,
            path,
            datablock,
            name,
        } => {
            let mesh = scene.get(&name).ok_or("unknown object")?;
            blend_mesh::export_positions(
                &template,
                &path,
                BTreeMap::from([(datablock.as_str(), mesh)]),
                &BTreeMap::from([(datablock.clone(), uv_maps)]),
                update_topology,
            )?;
            Ok(json!({"path":path,"vertices":mesh.vertices.len()}))
        }
        Request::ExportBlendPositionsBatch {
            uv_maps,
            update_topology,
            template,
            path,
            datablocks,
        } => {
            let mut meshes = BTreeMap::new();
            for (datablock, name) in &datablocks {
                meshes.insert(
                    datablock.as_str(),
                    scene
                        .get(name)
                        .ok_or_else(|| format!("unknown object {name}"))?,
                );
            }
            blend_mesh::export_positions(&template, &path, meshes, &uv_maps, update_topology)?;
            Ok(json!({"path":path,"datablocks":datablocks}))
        }
        Request::ReadBlendUvMap {
            path,
            datablock,
            name,
        } => blend_mesh::read_uv(&path, &datablock, &name),
        Request::ReadBlendNodeTree { path, name, owner } => {
            blend_mesh::read_node_tree(&path, &name, owner)
        }
        Request::InspectBlend { path } => blend_mesh::inspect(&path),
        Request::ReadBlendSceneCamera { path, scene } => {
            blend_mesh::read_scene_settings(&path, &scene, false)
        }
        Request::ReadBlendSceneAnimation { path, scene } => {
            blend_mesh::read_scene_settings(&path, &scene, true)
        }
        Request::ReadBlendLight { path, object } => blend_mesh::read_light(&path, &object),
        Request::ReadBlendCamera {
            path,
            object,
            width,
            height,
        } => blend_mesh::read_camera(&path, &object, width, height),
        Request::ImportBlendObject {
            preserve_edge_indices,
            path,
            object,
            name,
            scene: source_scene,
        } => {
            let mesh = blend_mesh::read_object(
                &path,
                &object,
                source_scene.as_deref(),
                preserve_edge_indices,
            )?;
            insert(scene, name.unwrap_or(object), mesh)
        }
        Request::ImportBlendObjects {
            preserve_edge_indices,
            path,
            scene: source_scene,
        } => merge_meshes(
            scene,
            blend_mesh::read_objects(&path, source_scene.as_deref(), preserve_edge_indices)?,
        ),
        Request::ImportBlendMeshes {
            path,
            preserve_edge_indices,
        } => merge_meshes(scene, blend_mesh::read_all(&path, preserve_edge_indices)?),
        Request::ImportBlendMesh {
            preserve_edge_indices,
            path,
            datablock,
            name,
        } => insert(
            scene,
            name,
            blend_mesh::read(&path, &datablock, preserve_edge_indices)?,
        ),
        Request::ImportObj { text } => obj::import(scene, &text),
        Request::ImportObjFile { path } => {
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            obj::read(scene, std::io::BufReader::new(file))
        }
        Request::ExportObjFile {
            path,
            frame,
            corner_uvs,
        } => obj::export_file(scene, &path, frame, &corner_uvs),
        Request::Obj { frame, corner_uvs } => {
            let mut bytes = Vec::new();
            obj::write_scene(scene, frame, &corner_uvs, &mut bytes).map_err(|e| e.to_string())?;
            Ok(json!(String::from_utf8(bytes).map_err(|e| e.to_string())?))
        }
    }
}

fn run() -> io::Result<ExitCode> {
    if std::env::args_os().skip(1).eq(["--mcp"]) {
        mcp::serve()?;
        return Ok(ExitCode::SUCCESS);
    }
    if std::env::args_os().len() != 1 {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        let usage = "headless-blender [--mcp | --schema | --run JOB.json | --version]\nNo arguments: read scene commands as JSON Lines from stdin.\n--run accepts a JSON array of {name,arguments} tool calls. Use - for stdin.";
        match args.as_slice() {
            [flag] if flag == "--version" || flag == "-V" => {
                println!("headless-blender {}", env!("CARGO_PKG_VERSION"))
            }
            [flag] if flag == "--help" || flag == "-h" => println!("{usage}"),
            [flag] if flag == "--schema" => println!("{}", mcp::schema()),
            [flag, path] if flag == "--run" => {
                let reader: Box<dyn io::Read> = if path == "-" {
                    Box::new(io::stdin())
                } else {
                    Box::new(std::fs::File::open(path)?)
                };
                if let Err(error) = mcp::run_job(reader) {
                    println!("{}", json!({"ok":false,"error":error}));
                    return Ok(ExitCode::FAILURE);
                }
            }
            _ => {
                eprintln!("{usage}");
                return Ok(ExitCode::from(2));
            }
        }
        return Ok(ExitCode::SUCCESS);
    }
    let mut scene = Scene::new();
    let mut stdout = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let request = serde_json::from_str(&line?).map_err(|e| e.to_string());
        let response = match request.and_then(|req| execute(&mut scene, req)) {
            Ok(result) => json!({"ok":true,"result":result}),
            Err(error) => json!({"ok":false,"error":error}),
        };
        writeln!(stdout, "{response}")?;
        stdout.flush()?;
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> io::Result<ExitCode> {
    run()
}
