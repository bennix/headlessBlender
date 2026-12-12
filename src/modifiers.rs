use crate::Mesh;
use std::{borrow::Cow, collections::BTreeSet};

#[derive(Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Modifier {
    /// Weld nearby vertices globally or along connected edges.
    Weld {
        #[serde(default)]
        connected: bool,
        #[serde(default)]
        loose_edges: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        edge_order: Vec<[usize; 2]>,
        #[serde(default = "weld_distance")]
        distance: f32,
        #[serde(default = "enabled")]
        viewport: bool,
        #[serde(default = "enabled")]
        render: bool,
    },
    /// Generate mesh geometry from an embedded node tree at this stack position.
    GeometryNodes {
        #[serde(default = "default_fps")]
        fps: f64,
        tree: crate::nodes::Tree,
        output: String,
        #[serde(default = "enabled")]
        viewport: bool,
        #[serde(default = "enabled")]
        render: bool,
    },
    /// Reveal mesh elements in their stored order over a frame interval.
    Build {
        #[serde(default = "one")]
        start: f64,
        #[serde(default = "build_duration")]
        duration: f64,
        #[serde(default)]
        reverse: bool,
        #[serde(default = "enabled")]
        viewport: bool,
        #[serde(default = "enabled")]
        render: bool,
        /// Blender random build order. Omit the seed for sequential order.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        random_seed: Option<u32>,
        /// Original edge order when supplied by a mesh file.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        edge_order: Vec<[usize; 2]>,
    },
    SubdivisionSurface {
        #[serde(default = "single_pass")]
        levels: u16,
        /// Render subdivision level. Omit to use the viewport level.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        render_levels: Option<u16>,
        /// Use linear face and edge splits, preserving the original vertices.
        #[serde(default)]
        simple: bool,
    },

    /// Reflect the input mesh across selected local coordinate planes.
    Mirror {
        #[serde(default = "mirror_x")]
        axes: [bool; 3],
        /// Original-to-reflection distance below which a pair is welded. Zero disables welding.
        #[serde(default = "mirror_distance")]
        merge_distance: f64,
    },
    /// Array including the source. Relative offsets use the input mesh dimensions.
    Array {
        #[serde(default = "two")]
        count: usize,
        /// When supplied, fit to this length instead of using count.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fit_length: Option<f32>,
        #[serde(default = "unit_x")]
        relative_offset: [f64; 3],
        #[serde(default)]
        constant_offset: [f64; 3],
    },
    /// Triangulate faces with at least min_vertices corners.
    Triangulate {
        #[serde(default = "four")]
        min_vertices: usize,
        #[serde(default)]
        quad_method: QuadMethod,
        #[serde(default)]
        ngon_method: NgonMethod,
    },
    /// Texture-free displacement in local space, with constant texture intensity 1.
    Displace {
        #[serde(default)]
        direction: DisplaceDirection,
        #[serde(default = "one")]
        strength: f64,
        #[serde(default = "half")]
        midlevel: f64,
    },
    Cast(Cast),
    SimpleDeform(crate::simple_deform::SimpleDeform),

    Smooth {
        #[serde(default = "single_pass")]
        repeat: u16,
        #[serde(default = "half")]
        factor: f64,
        #[serde(default = "all_axes")]
        axes: [bool; 3],
    },
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum DisplaceDirection {
    X,
    Y,
    Z,
    #[default]
    Normal,
}

fn weld_distance() -> f32 {
    0.001
}
fn build_duration() -> f64 {
    100.
}
fn default_fps() -> f64 {
    24.
}
pub(crate) fn enabled() -> bool {
    true
}
pub(crate) fn single_pass() -> u16 {
    1
}
fn one() -> f64 {
    1.
}
fn half() -> f64 {
    0.5
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum QuadMethod {
    Beauty,
    Fixed,
    FixedAlternate,
    #[default]
    ShortestDiagonal,
    LongestDiagonal,
}
#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum NgonMethod {
    Clip,
    #[default]
    Beauty,
}
impl QuadMethod {
    pub(crate) fn beauty() -> Self {
        Self::Beauty
    }

    pub(crate) fn triangulate_bmesh_faces(
        self,
        vertices: &[[f64; 3]],
        faces: &mut Vec<Vec<usize>>,
        selected: impl Iterator<Item = bool>,
        minimum: usize,
        ngon_method: NgonMethod,
    ) -> Result<(), String> {
        let mut appended = Vec::new();
        for (face, selected) in faces.iter_mut().zip(selected) {
            if selected && face.len() >= minimum {
                self.triangulate(vertices, face, ngon_method, &mut appended)?;
                // BMesh swaps the final triangle into the original face slot.
                *face = appended.pop().ok_or("triangulation produced no triangle")?;
            }
        }
        faces.extend(appended);
        Ok(())
    }
    pub fn triangulate(
        self,
        vertices: &[[f64; 3]],
        face: &[usize],
        ngon_method: NgonMethod,
        output: &mut Vec<Vec<usize>>,
    ) -> Result<(), String> {
        if let Ok(quad) = face.try_into() {
            output.extend(self.triangles(vertices, quad));
            Ok(())
        } else {
            let start = output.len();
            let normal = glam::DVec3::from_array(crate::render::face_normal(vertices, face));
            let triangles = crate::polygon::loop_triangles(vertices, face, normal);
            output.extend(triangles.into_iter().map(|triangle| triangle.to_vec()));
            if face.len() > 4 && matches!(ngon_method, NgonMethod::Beauty) {
                crate::polygon::beautify(vertices, face, &mut output[start..]);
            }
            Ok(())
        }
    }
    fn triangles(self, vertices: &[[f64; 3]], [a, b, c, d]: [usize; 4]) -> [Vec<usize>; 2] {
        if self.split_ac(vertices, [a, b, c, d]) {
            [vec![a, b, c], vec![a, c, d]]
        } else {
            [vec![b, c, d], vec![b, d, a]]
        }
    }
    pub(crate) fn split_ac(self, vertices: &[[f64; 3]], [a, b, c, d]: [usize; 4]) -> bool {
        let length_squared = |i: usize, j: usize| {
            (0..3)
                .map(|k| (vertices[i][k] as f32 - vertices[j][k] as f32).powi(2))
                .sum::<f32>()
        };
        match self {
            Self::Beauty => beauty_split_ac(
                [a, b, c, d].map(|i| glam::Vec3::from_array(vertices[i].map(|v| v as f32))),
            ),
            Self::Fixed => true,
            Self::FixedAlternate => false,
            Self::ShortestDiagonal => length_squared(a, c) < length_squared(b, d),
            Self::LongestDiagonal => length_squared(a, c) > length_squared(b, d),
        }
    }
}

/// Compare projected triangle inradii after rejecting folded or degenerate diagonals.
fn beauty_split_ac([a, b, c, d]: [glam::Vec3; 4]) -> bool {
    let turns = [
        (a - d).cross(b - a),
        (b - a).cross(c - b),
        (c - b).cross(d - c),
        (d - c).cross(a - d),
    ];
    if turns[2].dot(turns[0]) < 0. {
        return true;
    }
    if turns[1].dot(turns[3]) < 0. {
        return false;
    }
    let normal = turns[1] + turns[3];
    let scale = normal.length();
    if scale == 0. {
        return true;
    }
    let unit = normal / scale;
    let areas = turns.map(|n| n.dot(unit));
    let sign = |area: f32| {
        let relative = area / scale;
        i32::from(relative > 1e-5) - i32::from(relative < -1e-5)
    };
    if sign(areas[1]) + sign(areas[3]) == 0 {
        return true;
    }
    let invalid = |x: f32, y: f32| (x >= 0.) != (y >= 0.) || x.abs() <= 1e-12 || y.abs() <= 1e-12;
    if invalid(areas[0], areas[2]) {
        return true;
    }
    if invalid(areas[1], areas[3]) {
        return false;
    }
    let planar_length = |v: glam::Vec3| v.cross(unit).length();
    let [ab, bc, cd, da, ac, bd] = [b - a, c - b, d - c, a - d, c - a, d - b].map(planar_length);
    let score_ac = areas[1].abs() / (ab + bc + ac) + areas[3].abs() / (cd + da + ac);
    let score_bd = areas[2].abs() / (bc + cd + bd) + areas[0].abs() / (da + ab + bd);
    score_ac > score_bd
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CastShape {
    #[default]
    Sphere,
    Cylinder,
    Cuboid,
}

#[derive(Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Cast {
    pub(crate) viewport: bool,
    pub(crate) render: bool,
    /// Columns of the control axes in mesh-local coordinates (rotation, scale and shear).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) control_basis: Option<[[f64; 3]; 3]>,
    /// Mesh-local control location sampled at the scene frame.
    #[serde(
        default,
        deserialize_with = "cast_center_keys",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub(crate) center_keys: Vec<crate::render::TransformKey>,
    /// Control origin in mesh-local coordinates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) center: Option<[f64; 3]>,
    pub(crate) shape: CastShape,
    pub(crate) factor: f64,
    pub(crate) radius: f64,
    pub(crate) size: f64,
    pub(crate) size_from_radius: bool,
    pub(crate) axes: [bool; 3],
}

fn cast_center_keys<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<crate::render::TransformKey>, D::Error> {
    let mut keys =
        <Vec<crate::render::TransformKey> as serde::Deserialize>::deserialize(deserializer)?;
    crate::render::prepare_keys(&mut keys).map_err(serde::de::Error::custom)?;
    Ok(keys)
}
impl Default for Cast {
    fn default() -> Self {
        Self {
            center: None,
            center_keys: Vec::new(),
            viewport: true,
            render: true,
            control_basis: None,
            shape: CastShape::Sphere,
            factor: 0.5,
            radius: 0.,
            size: 0.,
            size_from_radius: true,
            axes: all_axes(),
        }
    }
}

impl Cast {
    fn deform(&self, vertices: &mut [[f64; 3]], frame: f64) -> Result<(), String> {
        if self.radius < 0. || self.size < 0. {
            return Err("cast radius and size must be nonnegative".into());
        }
        if vertices.is_empty() || self.factor == 0. {
            return Ok(());
        }
        let basis = self
            .control_basis
            .map(|columns| glam::DMat3::from_cols_array_2d(&columns));
        let inverse = basis.map(|matrix| matrix.inverse());
        if inverse.is_some_and(|matrix| !matrix.is_finite()) {
            return Err("singular Cast control basis".into());
        }
        let center =
            crate::render::sample_keys(&self.center_keys, frame, self.center.unwrap_or([0.; 3]))?;
        let eps = f32::EPSILON as f64;
        let limited = self.radius > eps;
        let size = if self.size_from_radius {
            self.radius
        } else {
            self.size
        };
        let mut extent = [size; 3];
        if matches!(self.shape, CastShape::Cuboid) {
            if size == 0. || (self.size_from_radius && !limited) {
                extent = center.map(f64::abs);
                for p in vertices.iter() {
                    for k in 0..3 {
                        extent[k] = extent[k].max((p[k] - center[k]).abs());
                    }
                }
            }
        } else if size == 0. {
            let n = vertices.len() as f64;
            let mean = vertices
                .iter()
                .map(|p| {
                    (p[0] - center[0])
                        .hypot(p[1] - center[1])
                        .hypot(p[2] - center[2])
                        / n
                })
                .sum::<f64>();
            extent = [if mean == 0. { 10. } else { mean }; 3];
        }
        for point in vertices {
            let relative = glam::DVec3::from_array(*point) - glam::DVec3::from_array(center);
            let p = inverse
                .map_or(relative, |matrix| matrix * relative)
                .to_array();
            let scale = match self.shape {
                CastShape::Cuboid => {
                    if limited && p.iter().any(|v| v.abs() > self.radius) {
                        continue;
                    }
                    let ratio = std::array::from_fn::<_, 3, _>(|k| p[k].abs() / extent[k]);
                    let mut axis = 0;
                    for k in 1..3 {
                        if ratio[k] > ratio[axis] {
                            axis = k;
                        }
                    }
                    if p[axis].abs() < eps {
                        continue;
                    }
                    extent[axis] / p[axis].abs()
                }
                CastShape::Sphere | CastShape::Cylinder => {
                    let mut length = p[0].hypot(p[1]);
                    if matches!(self.shape, CastShape::Sphere) {
                        length = length.hypot(p[2]);
                    }
                    if length == 0. || (limited && length > self.radius) {
                        continue;
                    }
                    extent[0] / length
                }
            };
            let delta = glam::DVec3::from_array(std::array::from_fn(|k| {
                if self.axes[k] && !(k == 2 && matches!(self.shape, CastShape::Cylinder)) {
                    self.factor * (p[k] * scale - p[k])
                } else {
                    0.
                }
            }));
            let result =
                glam::DVec3::from_array(*point) + basis.map_or(delta, |matrix| matrix * delta);
            if !result.is_finite() {
                return Err("cast coordinate overflow".into());
            }
            *point = result.to_array();
        }
        Ok(())
    }
}

fn two() -> usize {
    2
}
fn mirror_x() -> [bool; 3] {
    [true, false, false]
}
fn mirror_distance() -> f64 {
    0.001
}
fn mirror(mesh: &mut Mesh, axes: [bool; 3], threshold: f64) -> Result<(), String> {
    if threshold < 0. {
        return Err("merge distance must be nonnegative".into());
    }
    for (axis, enabled) in axes.into_iter().enumerate() {
        if !enabled {
            continue;
        }
        let n = mesh.vertices.len();
        let mut reflected = Vec::with_capacity(n);
        for i in 0..n {
            let mut p = mesh.vertices[i];
            if 2. * p[axis].abs() < threshold {
                mesh.vertices[i][axis] = 0.;
                reflected.push(i);
            } else {
                p[axis] = -p[axis];
                reflected.push(mesh.vertices.len());
                mesh.vertices.push(p);
            }
        }
        for i in 0..mesh.edges.len() {
            let edge = mesh.edges[i];
            let mapped = edge.map(|v| reflected[v]);
            if mapped != edge {
                mesh.edges.push(mapped);
            }
        }
        for i in 0..mesh.faces.len() {
            let face = &mesh.faces[i];
            if face.iter().all(|&v| v == reflected[v]) {
                continue;
            }
            let mut mapped: Vec<_> = face.iter().map(|&v| reflected[v]).collect();
            mapped[1..].reverse();
            mesh.faces.push(mapped);
        }
    }
    Ok(())
}
fn unit_x() -> [f64; 3] {
    [1., 0., 0.]
}
fn array(
    mesh: &mut Mesh,
    count: usize,
    fit_length: Option<f32>,
    relative: [f64; 3],
    constant: [f64; 3],
) -> Result<(), String> {
    if fit_length.is_some_and(|v| !v.is_finite() || v < 0.) {
        return Err("fit_length must be finite and nonnegative".into());
    }
    if fit_length.is_none() && count == 0 {
        return Err("array count must be positive".into());
    }
    if (fit_length.is_none() && count == 1) || mesh.vertices.is_empty() {
        return Ok(());
    }
    let n = mesh.vertices.len();
    let edges = mesh.edges.len();
    let faces = mesh.faces.len();
    let corners = mesh.faces.iter().map(Vec::len).sum::<usize>();
    let mut lo = mesh.vertices[0];
    let mut hi = lo;
    for p in &mesh.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let step: [f64; 3] = std::array::from_fn(|k| {
        if relative[k] == 0. {
            constant[k]
        } else {
            constant[k] + relative[k] * (hi[k] - lo[k])
        }
    });
    let count = if let Some(length) = fit_length {
        let dist = step
            .map(|v| v as f32)
            .iter()
            .map(|v| v * v)
            .sum::<f32>()
            .sqrt();
        if !dist.is_finite() {
            return Err("array offset overflow".into());
        }
        if dist > 1e-6 {
            ((length + 1e-6) / dist + 1.) as usize
        } else {
            1
        }
    } else {
        count
    };
    if n.saturating_add(edges)
        .saturating_add(corners)
        .saturating_mul(count)
        > 4_000_000
    {
        return Err("array exceeds mesh capacity".into());
    }
    for copy in 1..count {
        let offset = copy * n;
        for i in 0..n {
            let p: [f64; 3] = std::array::from_fn(|k| mesh.vertices[i][k] + step[k] * copy as f64);
            if p.iter().any(|x| !x.is_finite()) {
                return Err("array coordinate overflow".into());
            }
            mesh.vertices.push(p);
        }
        for i in 0..edges {
            mesh.edges.push(mesh.edges[i].map(|v| v + offset));
        }
        for i in 0..faces {
            let face = mesh.faces[i].iter().map(|v| v + offset).collect();
            mesh.faces.push(face);
        }
    }
    Ok(())
}
fn shuffle_build_elements<T>(elements: &mut [T], seed: Option<u32>) {
    let Some(seed) = seed else { return };
    for (i, random) in (0..elements.len()).rev().zip(crate::blender_random(seed)) {
        let j = random as usize % elements.len();
        elements.swap(i, j);
    }
}

pub(super) fn ordered_edges(mesh: &Mesh, edge_order: &[[usize; 2]]) -> Vec<[usize; 2]> {
    let key = |a: usize, b: usize| [a.min(b), a.max(b)];
    let mut ordered = mesh.edges.clone();
    let mut seen: BTreeSet<_> = ordered.iter().map(|&[a, b]| key(a, b)).collect();
    for face in &mesh.faces {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            if seen.insert(key(a, b)) {
                ordered.push([a, b]);
            }
        }
    }
    if !edge_order.is_empty()
        && edge_order.len() == ordered.len()
        && edge_order
            .iter()
            .map(|&[a, b]| key(a, b))
            .collect::<BTreeSet<_>>()
            == seen
    {
        ordered = edge_order.to_vec();
    }
    ordered
}

fn build(mesh: &mut Mesh, fraction: f32, edge_order: &[[usize; 2]], random_seed: Option<u32>) {
    let count = |total| (fraction * total as f32) as usize;
    let face_count = count(mesh.faces.len());
    let mut vertices = Vec::new();
    let mut remap = vec![None; mesh.vertices.len()];
    let mut add = |i: usize| {
        *remap[i].get_or_insert_with(|| {
            vertices.push(mesh.vertices[i]);
            vertices.len() - 1
        })
    };
    let key = |a: usize, b: usize| [a.min(b), a.max(b)];
    let mut edges = Vec::new();
    let mut ordered = ordered_edges(mesh, edge_order);
    if face_count > 0 {
        shuffle_build_elements(&mut mesh.faces, random_seed);
        mesh.faces.truncate(face_count);
        let mut boundary = BTreeSet::new();
        for face in &mut mesh.faces {
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                boundary.insert(key(a, b));
            }
            for v in face {
                *v = add(*v);
            }
        }
        for &[a, b] in &ordered {
            if let (Some(x), Some(y)) = (remap[a], remap[b])
                && !boundary.contains(&key(a, b))
            {
                edges.push([x, y]);
            }
        }
    } else {
        mesh.faces.clear();
        let edge_count = count(ordered.len());
        if edge_count > 0 {
            shuffle_build_elements(&mut ordered, random_seed);
            for [a, b] in ordered.into_iter().take(edge_count) {
                edges.push([add(a), add(b)]);
            }
        } else if random_seed.is_some() {
            let mut order: Vec<_> = (0..mesh.vertices.len()).collect();
            shuffle_build_elements(&mut order, random_seed);
            vertices.extend(
                order
                    .into_iter()
                    .take(count(mesh.vertices.len()))
                    .map(|i| mesh.vertices[i]),
            );
        } else {
            vertices.extend_from_slice(&mesh.vertices[..count(mesh.vertices.len())]);
        }
    }
    mesh.vertices = vertices;
    mesh.edges = edges;
}

pub(crate) fn four() -> usize {
    4
}
pub(crate) fn all_axes() -> [bool; 3] {
    [true; 3]
}

pub fn evaluate(mesh: &Mesh, for_render: bool, frame: f64) -> Result<Cow<'_, Mesh>, String> {
    evaluate_stack(mesh, &mesh.modifiers, for_render, frame)
}

pub fn apply_prefix(
    mesh: &mut Mesh,
    count: usize,
    frame: f64,
    for_render: bool,
) -> Result<(), String> {
    let prefix = mesh
        .modifiers
        .get(..count)
        .ok_or("modifier count exceeds stack length")?;
    match evaluate_stack(mesh, prefix, for_render, frame)? {
        Cow::Owned(mut baked) => {
            baked.modifiers = mesh.modifiers.split_off(count);
            *mesh = baked;
        }
        Cow::Borrowed(_) => {
            mesh.modifiers.drain(..count);
        }
    }
    Ok(())
}

fn evaluate_stack<'a>(
    mesh: &'a Mesh,
    stack: &[Modifier],
    for_render: bool,
    frame: f64,
) -> Result<Cow<'a, Mesh>, String> {
    let mut result = Cow::Borrowed(mesh);
    for modifier in stack {
        match modifier {
            Modifier::Weld {
                connected,
                loose_edges,
                edge_order,
                distance,
                viewport,
                render,
            } => {
                if if for_render { *render } else { *viewport } {
                    if *connected {
                        crate::weld::connected(
                            result.to_mut(),
                            *distance,
                            *loose_edges,
                            edge_order,
                            None,
                        )?;
                    } else {
                        crate::weld::by_distance(result.to_mut(), *distance, edge_order, None)?;
                    }
                }
            }
            Modifier::Build {
                start,
                duration,
                reverse,
                viewport,
                render,
                edge_order,
                random_seed,
            } => {
                if *duration <= 0. || !duration.is_finite() {
                    return Err("Build duration must be positive and finite".into());
                }
                if !(if for_render { *render } else { *viewport }) {
                    continue;
                }
                let fraction = ((frame as f32 - *start as f32) / *duration as f32).clamp(0., 1.);
                build(
                    result.to_mut(),
                    if *reverse { 1. - fraction } else { fraction },
                    edge_order,
                    *random_seed,
                );
            }
            Modifier::GeometryNodes {
                fps,
                tree,
                output,
                viewport,
                render,
            } => {
                if if for_render { *render } else { *viewport } {
                    let generated = tree.evaluate_mesh(output, Some(&result), frame, *fps)?;
                    let mesh = result.to_mut();
                    mesh.vertices = generated.vertices;
                    mesh.edges = generated.edges;
                    mesh.faces = generated.faces;
                }
            }
            Modifier::Mirror {
                axes,
                merge_distance,
            } => mirror(result.to_mut(), *axes, *merge_distance)?,
            Modifier::Array {
                count,
                fit_length,
                relative_offset,
                constant_offset,
            } => array(
                result.to_mut(),
                *count,
                *fit_length,
                *relative_offset,
                *constant_offset,
            )?,
            Modifier::Triangulate {
                min_vertices,
                quad_method,
                ngon_method,
            } => {
                if *min_vertices < 4 {
                    return Err("min_vertices must be at least four".into());
                }
                let mesh = result.to_mut();
                quad_method.triangulate_bmesh_faces(
                    &mesh.vertices,
                    &mut mesh.faces,
                    std::iter::repeat(true),
                    *min_vertices,
                    *ngon_method,
                )?;
            }
            Modifier::Displace {
                direction,
                strength,
                midlevel,
            } => {
                let distance = ((1. - midlevel) * strength).clamp(-10000., 10000.);
                let normals = matches!(direction, DisplaceDirection::Normal)
                    .then(|| crate::sculpt::vertex_normals(&result));
                for (i, p) in result.to_mut().vertices.iter_mut().enumerate() {
                    let axis = match direction {
                        DisplaceDirection::X => [1., 0., 0.],
                        DisplaceDirection::Y => [0., 1., 0.],
                        DisplaceDirection::Z => [0., 0., 1.],
                        DisplaceDirection::Normal => {
                            crate::sculpt::unit(normals.as_ref().unwrap()[i])
                                .or_else(|| crate::sculpt::unit(*p))
                                .unwrap_or([0.; 3])
                        }
                    };
                    for k in 0..3 {
                        p[k] += distance * axis[k];
                    }
                }
            }
            Modifier::Cast(cast) => {
                if if for_render {
                    cast.render
                } else {
                    cast.viewport
                } {
                    cast.deform(&mut result.to_mut().vertices, frame)?;
                }
            }
            Modifier::SimpleDeform(settings) => settings.apply(&mut result.to_mut().vertices)?,
            Modifier::SubdivisionSurface {
                levels,
                render_levels,
                simple,
            } => {
                let level = if for_render {
                    render_levels.unwrap_or(*levels)
                } else {
                    *levels
                };
                for _ in 0..level {
                    result = Cow::Owned(crate::subdivision::subdivide(&result, *simple)?);
                }
            }
            Modifier::Smooth {
                factor,
                axes,
                repeat,
            } => {
                let mesh = result.to_mut();
                let edges = mesh.unique_edges();
                let mut sums = vec![([0.; 3], 0usize); mesh.vertices.len()];
                for _ in 0..*repeat {
                    sums.fill(([0.; 3], 0));
                    for &(a, b) in &edges {
                        for i in [a, b] {
                            sums[i].1 += 1;
                            for k in 0..3 {
                                sums[i].0[k] +=
                                    mesh.vertices[a][k] * 0.5 + mesh.vertices[b][k] * 0.5;
                            }
                        }
                    }
                    for (v, (sum, count)) in mesh.vertices.iter_mut().zip(sums.iter().copied()) {
                        for k in 0..3 {
                            if axes[k] {
                                v[k] = (1. - factor) * v[k] + factor * sum[k] / count.max(1) as f64;
                            }
                        }
                    }
                    if mesh.vertices.iter().flatten().any(|x| !x.is_finite()) {
                        return Err("smooth coordinate overflow".into());
                    }
                }
            }
        }
    }
    if let Cow::Owned(mesh) = &mut result {
        mesh.modifiers.clear();
    }
    Ok(result)
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum StackEdit {
    Insert {
        index: usize,
        modifier: Modifier,
    },
    Replace {
        index: usize,
        modifier: Modifier,
    },
    Remove {
        index: usize,
    },
    /// Move a modifier to its final zero-based index.
    Move {
        from: usize,
        to: usize,
    },
}

impl StackEdit {
    pub fn apply(self, stack: &mut Vec<Modifier>) -> Result<(), String> {
        match self {
            Self::Insert { index, modifier } if index <= stack.len() => {
                stack.insert(index, modifier)
            }
            Self::Replace { index, modifier } if index < stack.len() => stack[index] = modifier,
            Self::Remove { index } if index < stack.len() => {
                stack.remove(index);
            }
            Self::Move { from, to } if from < stack.len() && to < stack.len() => {
                let modifier = stack.remove(from);
                stack.insert(to, modifier);
            }
            _ => return Err("modifier stack index out of range".into()),
        }
        Ok(())
    }
}
