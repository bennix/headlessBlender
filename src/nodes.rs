use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Deserialize, JsonSchema)]
pub struct Arguments {
    pub command: Command,
}
#[derive(Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Command {
    /// Import a graph of supported geometry, scalar, color and surface nodes from a named Blender node group or material.
    ImportBlend {
        path: String,
        source: String,
        owner: crate::blend_mesh::TreeOwner,
        name: String,
    },
    RenameNode {
        name: String,
        id: String,
        new_id: String,
    },
    Put {
        name: String,
        tree: Tree,
    },
    Get {
        name: String,
    },
    Edit {
        name: String,
        edits: Vec<Edit>,
    },
    /// Evaluate a node at a fractional scene frame and playback rate.
    EvaluateAt {
        name: String,
        node: String,
        output: Option<Output>,
        frame: f64,
        fps: f64,
    },
    Evaluate {
        name: String,
        node: String,
        #[serde(default)]
        output: Option<Output>,
    },
}
#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq)]
pub enum Output {
    Min,
    Max,
    #[serde(rename = "Bounding Box")]
    BoundingBox,
    Seconds,
    Frame,
    Index,
    Boolean,
    Integer,
    Vector,
    Normal,
    Position,
    #[serde(rename = "BSDF")]
    Bsdf,
    Determinant,
    Result,
    Transform,
    Geometry,
    Color,
    Shader,
    Surface,
    Emission,
    Val,
    Value,
    Mesh,
    #[serde(rename = "UV Map")]
    UvMap,
}
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct Tree {
    tree_type: TreeType,
    nodes: BTreeMap<String, Node>,
}
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
enum TreeType {
    GeometryNodeTree,
    ShaderNodeTree,
}
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type")]
pub enum Node {
    GeometryNodeInputSceneTime,
    ShaderNodeBsdfDiffuse {
        #[serde(default = "diffuse_gray")]
        color: [f32; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_link: Option<ShaderLink>,
        #[serde(default = "zero_input")]
        roughness: Input,
    },
    FunctionNodeMatrixDeterminant {
        #[serde(default = "identity_matrix")]
        matrix: [[f32; 4]; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        matrix_link: Option<ShaderLink>,
    },
    FunctionNodeCombineTransform {
        #[serde(default)]
        translation: [f32; 3],
        #[serde(default)]
        rotation: [f32; 3],
        #[serde(default = "unit_scale")]
        scale: [f32; 3],
    },
    #[serde(rename = "NodeGroupInput")]
    GroupInput,
    /// Group Output with one geometry interface socket.
    #[serde(rename = "NodeGroupOutput")]
    GroupOutput {
        #[serde(default)]
        geometry: Option<ShaderLink>,
    },
    ShaderNodeCombineXYZ {
        #[serde(default = "black_inputs")]
        inputs: [Input; 3],
    },
    FunctionNodeInputVector {
        vector: [f32; 3],
    },
    GeometryNodeInputIndex,
    GeometryNodeInputNormal,
    GeometryNodeInputPosition,
    GeometryNodeSetPosition {
        /// Optional Position or Normal field links for the Position and Offset sockets.
        #[serde(default)]
        field_links: [Option<ShaderLink>; 2],
        #[serde(default)]
        geometry: Option<ShaderLink>,
        #[serde(default = "default_true")]
        selection: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection_link: Option<ShaderLink>,
        /// Constant base position. Omit to use each vertex position.
        #[serde(default)]
        position: Option<[f32; 3]>,
        #[serde(default)]
        offset: [f32; 3],
    },
    GeometryNodeTriangulate {
        #[serde(default)]
        geometry: Option<ShaderLink>,
        #[serde(default = "default_true")]
        selection: bool,
        #[serde(default)]
        selection_link: Option<ShaderLink>,
        #[serde(default)]
        quad_method: crate::modifiers::QuadMethod,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minimum_vertices: Option<Input>,
        #[serde(default)]
        ngon_method: crate::modifiers::NgonMethod,
    },
    GeometryNodeFlipFaces {
        #[serde(default)]
        geometry: Option<ShaderLink>,
        #[serde(default = "default_true")]
        selection: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection_link: Option<ShaderLink>,
    },
    GeometryNodeBoundBox {
        #[serde(default)]
        geometry: Option<ShaderLink>,
    },
    GeometryNodeMergeByDistance {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection_link: Option<ShaderLink>,
        #[serde(default)]
        geometry: Option<ShaderLink>,
        #[serde(default = "default_true")]
        selection: bool,
        #[serde(default)]
        connected: bool,
        #[serde(default = "merge_node_distance")]
        distance: Input,
    },
    GeometryNodeSubdivideMesh {
        #[serde(default)]
        geometry: Option<ShaderLink>,
        #[serde(default = "one")]
        level: Input,
    },
    GeometryNodeTransform {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transform_link: Option<ShaderLink>,
        #[serde(default)]
        mode: TransformMode,
        /// Four matrix rows applied to a column position [x,y,z,1]. Translation occupies the last column.
        #[serde(default = "identity_matrix")]
        transform: [[f32; 4]; 4],
        #[serde(default)]
        geometry: Option<ShaderLink>,
        #[serde(default)]
        translation: [f32; 3],
        /// Local XYZ Euler angles in radians.
        #[serde(default)]
        rotation: [f32; 3],
        #[serde(default = "unit_scale")]
        scale: [f32; 3],
    },
    ShaderNodeRGBToBW {
        #[serde(default = "middle_gray")]
        color: [f32; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_link: Option<ShaderLink>,
    },
    ShaderNodeBlackbody {
        #[serde(default = "default_temperature")]
        temperature: Input,
    },
    ShaderNodeGamma {
        #[serde(default = "one")]
        gamma: Input,
        #[serde(default = "white")]
        color: [f32; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_link: Option<ShaderLink>,
    },
    ShaderNodeInvert {
        #[serde(default = "one")]
        factor: Input,
        #[serde(default = "opaque_black")]
        color: [f32; 4],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_link: Option<ShaderLink>,
    },
    FunctionNodeCombineColor {
        #[serde(default)]
        mode: ColorMode,
        #[serde(default = "black_inputs")]
        inputs: [Input; 3],
        #[serde(default = "one")]
        alpha: Input,
    },
    ShaderNodeCombineColor {
        #[serde(default)]
        mode: ColorMode,
        #[serde(default = "black_inputs")]
        inputs: [Input; 3],
    },
    FunctionNodeInputColor {
        color: [f32; 4],
    },
    ShaderNodeRGB {
        color: [f32; 4],
    },
    ShaderNodeMixShader {
        #[serde(default)]
        factor: Input,
        #[serde(default)]
        inputs: [Option<ShaderLink>; 2],
    },
    ShaderNodeAddShader {
        #[serde(default)]
        inputs: [Option<ShaderLink>; 2],
    },
    ShaderNodeOutputMaterial {
        #[serde(default)]
        surface: Option<ShaderLink>,
    },
    ShaderNodeEmission {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        color_link: Option<ShaderLink>,
        #[serde(default = "white")]
        color: [f32; 4],
        #[serde(default = "one")]
        strength: Input,
    },
    GeometryNodeMeshIcoSphere {
        #[serde(default = "ico_defaults")]
        inputs: [Input; 2],
    },
    GeometryNodeMeshCircle {
        #[serde(default)]
        fill_type: CircleFill,
        #[serde(default = "circle_inputs")]
        inputs: [Input; 2],
    },
    GeometryNodeMeshCube {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size_link: Option<ShaderLink>,
        #[serde(default = "unit_scale")]
        size: [f32; 3],
        #[serde(default = "cube_counts")]
        counts: [Input; 3],
    },
    GeometryNodeMeshGrid {
        /// Size X, Size Y, Vertices X, Vertices Y, in Blender socket order.
        #[serde(default = "grid_defaults")]
        inputs: [Input; 4],
    },
    GeometryNodeMeshLine {
        #[serde(default)]
        mode: LineMode,
        #[serde(default)]
        count_mode: CountMode,
        #[serde(default = "line_count")]
        count: Input,
        #[serde(default = "line_resolution")]
        resolution: Input,
        #[serde(default)]
        start: [f32; 3],
        #[serde(default = "unit_z")]
        offset: [f32; 3],
    },
    ShaderNodeMapRange {
        #[serde(default)]
        interpolation_type: MapInterpolation,
        #[serde(default = "default_true")]
        clamp: bool,
        #[serde(default = "map_inputs")]
        inputs: [Input; 6],
    },
    ShaderNodeClamp {
        #[serde(default)]
        clamp_type: ClampType,
        #[serde(default = "clamp_inputs")]
        inputs: [Input; 3],
    },
    FunctionNodeInputBool {
        boolean: bool,
    },
    FunctionNodeInputInt {
        integer: i32,
    },
    ShaderNodeValue {
        value: f32,
    },
    ShaderNodeMath {
        #[serde(default)]
        operation: Math,
        #[serde(default)]
        inputs: Vec<Input>,
        #[serde(default)]
        use_clamp: bool,
    },
}
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LineMode {
    #[default]
    Offset,
    EndPoints,
}
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CountMode {
    #[default]
    Total,
    Resolution,
}
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CircleFill {
    #[default]
    None,
    Ngon,
    TriangleFan,
}
const CIRCLE_DEFAULTS: [f32; 2] = [32., 1.];
fn circle_inputs() -> [Input; 2] {
    CIRCLE_DEFAULTS.map(Input::Constant)
}
fn circle(count: f32, radius: f32, fill: &CircleFill) -> Result<Value, String> {
    let n = count as usize;
    if n < 3 {
        return Ok(json!({"vertices":[],"edges":[],"faces":[]}));
    }
    if n > 1_000_000 {
        return Err("circle exceeds evaluation capacity".into());
    }
    let step = (std::f64::consts::TAU / n as f64) as f32;
    let mut vertices: Vec<_> = (0..n)
        .map(|i| {
            let (y, x) = (i as f32 * step).sin_cos();
            [radius * x, radius * y, 0.]
        })
        .collect();
    let mut edges: Vec<_> = (0..n).map(|i| [i, (i + 1) % n]).collect();
    let faces = match fill {
        CircleFill::None => vec![],
        CircleFill::Ngon => vec![(0..n).collect()],
        CircleFill::TriangleFan => {
            vertices.push([0.; 3]);
            edges.extend((0..n).map(|i| [n, i]));
            (0..n).map(|i| vec![i, (i + 1) % n, n]).collect()
        }
    };
    Ok(json!({"vertices":vertices,"edges":edges,"faces":faces}))
}
fn line_count() -> Input {
    Input::Constant(10.)
}
fn line_resolution() -> Input {
    Input::Constant(1.)
}
fn unit_z() -> [f32; 3] {
    [0., 0., 1.]
}
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Math {
    Power,
    Logarithm,
    Exponent,
    Sign,
    Compare,
    Snap,
    Wrap,
    Pingpong,
    SmoothMin,
    SmoothMax,
    Sinh,
    Cosh,
    Tanh,
    Arcsine,
    Arccosine,
    #[default]
    Add,
    Subtract,
    Multiply,
    Divide,
    Minimum,
    Maximum,
    MultiplyAdd,
    Absolute,
    Floor,
    Ceil,
    Round,
    Trunc,
    Fract,
    Sine,
    Cosine,
    Tangent,
    #[serde(rename = "ARCTANGENT", alias = "ARCTAN")]
    Arctan,
    Arctan2,
    Radians,
    Degrees,
    Sqrt,
    InverseSqrt,
    LessThan,
    GreaterThan,
    Modulo,
    FlooredModulo,
}
fn luminance([r, g, b, _]: [f32; 4]) -> f32 {
    r * 0.2126 + g * 0.7152 + b * 0.0722
}
fn smooth_min(a: f32, b: f32, k: f32) -> f32 {
    if k == 0. {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.) / k;
    a.min(b) - h * h * h * k * (1. / 6.)
}
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Input {
    Constant(f32),
    Link {
        from: String,
        #[serde(default, skip_serializing_if = "is_primary_socket")]
        source_socket: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        default: Option<f32>,
    },
}
#[derive(Clone, Serialize, Deserialize, JsonSchema)]
pub struct ShaderLink {
    #[serde(default, skip_serializing_if = "is_primary_socket")]
    source_socket: usize,
    from: String,
}

fn is_primary_socket(socket: &usize) -> bool {
    *socket == 0
}
impl Default for Input {
    fn default() -> Self {
        Self::Constant(0.5)
    }
}
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum ColorMode {
    #[default]
    Rgb,
    Hsv,
    Hsl,
}
fn zero_input() -> Input {
    Input::Constant(0.)
}
fn black_inputs() -> [Input; 3] {
    std::array::from_fn(|_| Input::Constant(0.))
}
fn unit_scale() -> [f32; 3] {
    [1.; 3]
}
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum TransformMode {
    #[default]
    Components,
    Matrix,
}
fn identity_matrix() -> [[f32; 4]; 4] {
    [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ]
}
fn determinant([a, b, c, d]: [[f32; 4]; 4]) -> f32 {
    // Expand in complementary pairs of columns from the first and last two rows.
    let top = |i: usize, j: usize| a[i] * b[j] - a[j] * b[i];
    let bottom = |i: usize, j: usize| c[i] * d[j] - c[j] * d[i];
    top(0, 1) * bottom(2, 3) - top(0, 2) * bottom(1, 3)
        + top(0, 3) * bottom(1, 2)
        + top(1, 2) * bottom(0, 3)
        - top(1, 3) * bottom(0, 2)
        + top(2, 3) * bottom(0, 1)
}

fn component_matrix(t: [f32; 3], r: [f32; 3], s: [f32; 3]) -> [[f32; 4]; 4] {
    let [(sx, cx), (sy, cy), (sz, cz)] = r.map(f32::sin_cos);
    [
        [
            cz * cy * s[0],
            (cz * sy * sx - sz * cx) * s[1],
            (cz * sy * cx + sz * sx) * s[2],
            t[0],
        ],
        [
            sz * cy * s[0],
            (sz * sy * sx + cz * cx) * s[1],
            (sz * sy * cx - cz * sx) * s[2],
            t[1],
        ],
        [-sy * s[0], cy * sx * s[1], cy * cx * s[2], t[2]],
        [0., 0., 0., 1.],
    ]
}
impl ColorMode {
    fn combine(&self, [a, b, c]: [f32; 3]) -> [f32; 4] {
        if matches!(self, Self::Rgb) {
            return [a, b, c, 1.];
        }
        let hue = a * 6.;
        let channels = [
            (hue - 3.).abs() - 1.,
            2. - (hue - 2.).abs(),
            2. - (hue - 4.).abs(),
        ]
        .map(|v| v.clamp(0., 1.));
        let [r, g, blue] = match self {
            Self::Hsv => channels.map(|v| ((v - 1.) * b + 1.) * c),
            Self::Hsl => {
                let chroma = (1. - (2. * c - 1.).abs()) * b;
                channels.map(|v| (v - 0.5) * chroma + c)
            }
            Self::Rgb => unreachable!(),
        };
        [r, g, blue, 1.]
    }
}
impl Node {
    fn combined_transform(&self) -> Result<[[f32; 4]; 4], String> {
        let Self::FunctionNodeCombineTransform {
            translation,
            rotation,
            scale,
        } = self
        else {
            return Err("expected a transform matrix source".into());
        };
        Ok(component_matrix(*translation, *rotation, *scale))
    }
    fn shader_slots_mut(&mut self) -> &mut [Option<ShaderLink>] {
        match self {
            Self::ShaderNodeOutputMaterial { surface } => std::slice::from_mut(surface),
            Self::FunctionNodeMatrixDeterminant { matrix_link, .. } => {
                std::slice::from_mut(matrix_link)
            }
            Self::GeometryNodeSetPosition { geometry, .. }
            | Self::GeometryNodeTriangulate { geometry, .. }
            | Self::GeometryNodeFlipFaces { geometry, .. }
            | Self::GeometryNodeBoundBox { geometry, .. }
            | Self::GeometryNodeMergeByDistance { geometry, .. }
            | Self::GeometryNodeSubdivideMesh { geometry, .. }
            | Self::GroupOutput { geometry }
            | Self::GeometryNodeTransform { geometry, .. } => std::slice::from_mut(geometry),
            Self::GeometryNodeMeshCube { size_link, .. } => std::slice::from_mut(size_link),
            Self::ShaderNodeRGBToBW { color_link, .. }
            | Self::ShaderNodeGamma { color_link, .. }
            | Self::ShaderNodeInvert { color_link, .. }
            | Self::ShaderNodeEmission { color_link, .. }
            | Self::ShaderNodeBsdfDiffuse { color_link, .. } => std::slice::from_mut(color_link),
            Self::ShaderNodeAddShader { inputs } | Self::ShaderNodeMixShader { inputs, .. } => {
                inputs
            }
            _ => &mut [],
        }
    }
    fn shader_socket_mut(&mut self, index: usize) -> Option<&mut Option<ShaderLink>> {
        if index == 1
            && let Self::GeometryNodeSetPosition { selection_link, .. }
            | Self::GeometryNodeTriangulate { selection_link, .. }
            | Self::GeometryNodeMergeByDistance { selection_link, .. }
            | Self::GeometryNodeFlipFaces { selection_link, .. } = self
        {
            return Some(selection_link);
        }
        if (2..=3).contains(&index)
            && let Self::GeometryNodeSetPosition { field_links, .. } = self
        {
            return field_links.get_mut(index - 2);
        }
        if index == 5
            && let Self::GeometryNodeTransform { transform_link, .. } = self
        {
            return Some(transform_link);
        }
        let offset = usize::from(matches!(
            self,
            Self::ShaderNodeMixShader { .. } | Self::ShaderNodeInvert { .. }
        ));
        self.shader_slots_mut().get_mut(index.checked_sub(offset)?)
    }
}
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum ClampType {
    #[default]
    MinMax,
    Range,
}
#[derive(Clone, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MapInterpolation {
    #[default]
    Linear,
    Stepped,
    Smoothstep,
    Smootherstep,
}
const MAP_DEFAULTS: [f32; 6] = [1., 0., 1., 0., 1., 4.];
fn map_inputs() -> [Input; 6] {
    MAP_DEFAULTS.map(Input::Constant)
}
fn merge_node_distance() -> Input {
    Input::Constant(0.001)
}
fn default_true() -> bool {
    true
}
const CLAMP_DEFAULTS: [f32; 3] = [1., 0., 1.];
fn clamp_inputs() -> [Input; 3] {
    CLAMP_DEFAULTS.map(Input::Constant)
}
fn opaque_black() -> [f32; 4] {
    [0., 0., 0., 1.]
}
fn middle_gray() -> [f32; 4] {
    [0.5, 0.5, 0.5, 1.]
}
fn diffuse_gray() -> [f32; 4] {
    [0.8, 0.8, 0.8, 1.]
}
type RoughLayers<'a> = BTreeMap<&'a str, ([f32; 3], f32, f32)>;
fn surface_result([rgb, albedo]: [[f32; 3]; 2], layers: &RoughLayers<'_>) -> Result<Value, String> {
    if !rgb.iter().chain(&albedo).all(|v| v.is_finite()) {
        return Err("non-finite material output".into());
    }
    if albedo != [0.; 3] {
        let mut result = json!({"closure":"diffuse_emission","radiance":rgb,"diffuse":albedo});
        if !layers.is_empty() {
            result["rough_layers"] = json!(layers.values().collect::<Vec<_>>());
        }
        return Ok(result);
    }
    Ok(json!({"closure":"emission","radiance":rgb}))
}

#[derive(Deserialize, JsonSchema)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// Change the Math operation in place. Omitted clamp retains its current setting.
    SetMathOperation {
        id: String,
        operation: Math,
        #[serde(default)]
        use_clamp: Option<bool>,
    },
    PutNode {
        id: String,
        node: Node,
    },
    RemoveNode {
        id: String,
    },
    Connect {
        from: String,
        /// Zero-based source output. Scene Time exposes Seconds (0) and Frame (1).
        #[serde(default)]
        source_socket: usize,
        to: String,
        socket: usize,
    },
    Disconnect {
        to: String,
        socket: usize,
    },
    SetDefault {
        to: String,
        socket: usize,
        value: SocketDefault,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum SocketDefault {
    /// Enum identifier for a menu socket (Triangulate quad and n-gon methods).
    Menu(String),
    Boolean(bool),
    Scalar(f32),
    Vector([f32; 3]),
    Color([f32; 4]),
    Matrix([[f32; 4]; 4]),
}

impl Input {
    fn fallback_or(&self, fallback: f32) -> f32 {
        match self {
            Self::Constant(value) => *value,
            Self::Link { default, .. } => default.unwrap_or(fallback),
        }
    }
}

fn ico_defaults() -> [Input; 2] {
    [1., 1.].map(Input::Constant)
}
fn grid_defaults() -> [Input; 4] {
    [1., 1., 3., 3.].map(Input::Constant)
}
fn default_temperature() -> Input {
    Input::Constant(6500.)
}

// Linear Rec.709 fit coefficients from Blender Cycles kernel/tables.h.
#[allow(clippy::excessive_precision)]
fn blackbody(t: f32) -> [f32; 4] {
    const R: [[f32; 3]; 7] = [
        [1619.191, -0.0020501092, 5.0299578],
        [2488.4546, -0.0011133091, 3.2262154],
        [3341.4319, -0.0004865512, 1.7648677],
        [4094.6174, -0.00012744658, 0.72573161],
        [4670.2803, 2.912582e-05, 0.12670344],
        [4595.0918, 2.8749564e-05, 0.15034503],
        [3787.1746, 9.3590779e-06, 0.39907587],
    ];
    const G: [[f32; 3]; 7] = [
        [-488.99976, 0.00060433074, -0.075580753],
        [-755.99426, 0.00031673009, 0.47830614],
        [-1023.6398, 0.00012022347, 0.93666232],
        [-1265.7131, 4.8734091e-06, 1.270545],
        [-1425.2933, -4.0115043e-05, 1.4397278],
        [-1175.5482, -2.1637805e-05, 1.3040802],
        [-500.79956, -4.5983202e-06, 1.0909877],
    ];
    const B: [[f32; 4]; 7] = [
        [5.9694534e-11, -4.8574289e-08, -9.7062228e-05, -0.0040793614],
        [2.4043037e-11, 5.5502106e-08, -0.00019850371, 0.028931286],
        [-1.4094973e-11, 1.8987897e-07, -0.00035663284, 0.091076776],
        [-3.6146086e-11, 2.8482202e-07, -0.00049321132, 0.15672344],
        [-1.9707574e-11, 1.7535935e-07, -0.00025054283, -0.022278327],
        [-1.6199795e-13, -1.64216e-08, 0.00038621627, -0.7380774],
        [6.726503e-13, -2.730788e-08, 0.00042409825, -0.75233567],
    ];
    if t < 800. {
        return [5.4132945, 0., 0., 1.];
    }
    if t >= 12000. {
        return [0.8262955, 0.994508, 1.5663077, 1.];
    }
    let i = [965., 1167., 1449., 1902., 3315., 6365.].partition_point(|&limit| t >= limit);
    let [a, b, c, d] = B[i];
    let channel = |[a, b, c]: [f32; 3]| (a * t.recip() + b * t + c).max(0.);
    [
        channel(R[i]),
        channel(G[i]),
        (((a * t + b) * t + c) * t + d).max(0.),
        1.,
    ]
}
fn white() -> [f32; 4] {
    [1.; 4]
}
fn one() -> Input {
    Input::Constant(1.)
}

fn ico_sphere(radius: f32, levels: f32, output: Output) -> Result<Value, String> {
    if !radius.is_finite() || !levels.is_finite() {
        return Err("nonfinite Ico Sphere input".into());
    }
    let levels = (levels as i32).max(1);
    if levels > 8 {
        return Err("Ico Sphere exceeds evaluation capacity".into());
    }
    if output == Output::UvMap {
        // Blender's bmo_primitive.cc icouvs, in the base triangle corner order.
        let mut triangles: Vec<[[f32; 3]; 3]> = vec![
            [
                [0.181819, 0.000000, 0.0],
                [0.272728, 0.157461, 0.0],
                [0.090910, 0.157461, 0.0],
            ],
            [
                [0.272728, 0.157461, 0.0],
                [0.363637, 0.000000, 0.0],
                [0.454546, 0.157461, 0.0],
            ],
            [
                [0.909091, 0.000000, 0.0],
                [1.000000, 0.157461, 0.0],
                [0.818182, 0.157461, 0.0],
            ],
            [
                [0.727273, 0.000000, 0.0],
                [0.818182, 0.157461, 0.0],
                [0.636364, 0.157461, 0.0],
            ],
            [
                [0.545455, 0.000000, 0.0],
                [0.636364, 0.157461, 0.0],
                [0.454546, 0.157461, 0.0],
            ],
            [
                [0.272728, 0.157461, 0.0],
                [0.454546, 0.157461, 0.0],
                [0.363637, 0.314921, 0.0],
            ],
            [
                [0.090910, 0.157461, 0.0],
                [0.272728, 0.157461, 0.0],
                [0.181819, 0.314921, 0.0],
            ],
            [
                [0.818182, 0.157461, 0.0],
                [1.000000, 0.157461, 0.0],
                [0.909091, 0.314921, 0.0],
            ],
            [
                [0.636364, 0.157461, 0.0],
                [0.818182, 0.157461, 0.0],
                [0.727273, 0.314921, 0.0],
            ],
            [
                [0.454546, 0.157461, 0.0],
                [0.636364, 0.157461, 0.0],
                [0.545455, 0.314921, 0.0],
            ],
            [
                [0.272728, 0.157461, 0.0],
                [0.363637, 0.314921, 0.0],
                [0.181819, 0.314921, 0.0],
            ],
            [
                [0.090910, 0.157461, 0.0],
                [0.181819, 0.314921, 0.0],
                [0.000000, 0.314921, 0.0],
            ],
            [
                [0.818182, 0.157461, 0.0],
                [0.909091, 0.314921, 0.0],
                [0.727273, 0.314921, 0.0],
            ],
            [
                [0.636364, 0.157461, 0.0],
                [0.727273, 0.314921, 0.0],
                [0.545455, 0.314921, 0.0],
            ],
            [
                [0.454546, 0.157461, 0.0],
                [0.545455, 0.314921, 0.0],
                [0.363637, 0.314921, 0.0],
            ],
            [
                [0.181819, 0.314921, 0.0],
                [0.363637, 0.314921, 0.0],
                [0.272728, 0.472382, 0.0],
            ],
            [
                [0.000000, 0.314921, 0.0],
                [0.181819, 0.314921, 0.0],
                [0.090910, 0.472382, 0.0],
            ],
            [
                [0.727273, 0.314921, 0.0],
                [0.909091, 0.314921, 0.0],
                [0.818182, 0.472382, 0.0],
            ],
            [
                [0.545455, 0.314921, 0.0],
                [0.727273, 0.314921, 0.0],
                [0.636364, 0.472382, 0.0],
            ],
            [
                [0.363637, 0.314921, 0.0],
                [0.545455, 0.314921, 0.0],
                [0.454546, 0.472382, 0.0],
            ],
        ];
        for _ in 1..levels {
            let mut next = Vec::with_capacity(triangles.len() * 4);
            for [a, b, c] in triangles {
                let [ab, bc, ca] = [(a, b), (b, c), (c, a)]
                    .map(|(p, q)| std::array::from_fn(|i| (p[i] + q[i]) * 0.5));
                next.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
            }
            triangles = next;
        }
        return Ok(json!({"domain":"CORNER","values":triangles.as_flattened()}));
    }
    let mut vertices: Vec<[f64; 3]> = vec![
        [0., 0., -200.],
        [144.72, -105.144, -89.443],
        [-55.277, -170.128, -89.443],
        [-178.885, 0., -89.443],
        [-55.277, 170.128, -89.443],
        [144.72, 105.144, -89.443],
        [55.277, -170.128, 89.443],
        [-144.72, -105.144, 89.443],
        [-144.72, 105.144, 89.443],
        [55.277, 170.128, 89.443],
        [178.885, 0., 89.443],
        [0., 0., 200.],
    ];
    for p in &mut vertices {
        *p = p.map(|x| x / 200.);
    }
    let mut faces = vec![
        [0, 1, 2],
        [1, 0, 5],
        [0, 2, 3],
        [0, 3, 4],
        [0, 4, 5],
        [1, 5, 10],
        [2, 1, 6],
        [3, 2, 7],
        [4, 3, 8],
        [5, 4, 9],
        [1, 10, 6],
        [2, 6, 7],
        [3, 7, 8],
        [4, 8, 9],
        [5, 9, 10],
        [6, 10, 11],
        [7, 6, 11],
        [8, 7, 11],
        [9, 8, 11],
        [10, 9, 11],
    ];
    for _ in 1..levels {
        let mut mids = BTreeMap::new();
        let mut next = Vec::with_capacity(faces.len() * 4);
        for [a, b, c] in faces {
            let [ab, bc, ca] = [(a, b), (b, c), (c, a)].map(|(i, j): (usize, usize)| {
                *mids.entry((i.min(j), i.max(j))).or_insert_with(|| {
                    let p =
                        glam::DVec3::from_array(vertices[i]) + glam::DVec3::from_array(vertices[j]);
                    vertices.push(p.normalize().to_array());
                    vertices.len() - 1
                })
            });
            next.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
        }
        faces = next;
    }
    for p in &mut vertices {
        *p = p.map(|x| x * f64::from(radius));
    }
    let mut edges = std::collections::BTreeSet::new();
    for &[a, b, c] in &faces {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            edges.insert([i.min(j), i.max(j)]);
        }
    }
    Ok(json!({"vertices":vertices,"edges":edges,"faces":faces}))
}

fn cube_counts() -> [Input; 3] {
    std::array::from_fn(|_| Input::Constant(2.))
}
fn cube(size: [f32; 3], counts: [f32; 3], output: Output) -> Result<Value, String> {
    let n = counts.map(|v| v as usize);
    if output == Output::UvMap && (n.contains(&0) || n.iter().filter(|&&v| v > 1).count() < 2) {
        return Ok(json!({"domain":"CORNER","values":[]}));
    }
    if n.contains(&0) {
        return Ok(json!({"vertices":[],"edges":[],"faces":[]}));
    }
    if n.into_iter().fold(1usize, usize::saturating_mul) > 1_000_000 {
        return Err("cube exceeds evaluation capacity".into());
    }
    if n.contains(&1) {
        let mut active = (0..3).filter(|&axis| n[axis] > 1);
        let Some(axis) = active.next() else {
            return Ok(json!({"vertices":[[0.,0.,0.]],"edges":[],"faces":[]}));
        };
        if active.next().is_none() {
            let step = size[axis] / (n[axis] - 1) as f32;
            let vertices: Vec<_> = (0..n[axis])
                .map(|i| {
                    let mut p = [0.; 3];
                    p[axis] = -size[axis] * 0.5 + step * i as f32;
                    p
                })
                .collect();
            let edges: Vec<_> = (1..n[axis]).map(|i| [i - 1, i]).collect();
            return Ok(json!({"vertices":vertices,"edges":edges,"faces":[]}));
        }
        let (u, v) = if n[2] == 1 {
            (0, 1)
        } else if n[1] == 1 {
            (0, 2)
        } else {
            (2, 1)
        };
        let mut mesh = grid([size[u], size[v], counts[u], counts[v]], output)?;
        if output == Output::UvMap {
            return Ok(mesh);
        }
        if n[2] != 1 {
            let rot = if n[1] == 1 {
                glam::Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)
            } else {
                glam::Quat::from_rotation_y(std::f32::consts::FRAC_PI_2)
            };
            let matrix = glam::Mat3::from_quat(rot);
            for p in mesh["vertices"]
                .as_array_mut()
                .ok_or("missing grid vertices")?
            {
                let xyz: [f32; 3] =
                    serde_json::from_value(p.take()).map_err(|_| "invalid grid vertex")?;
                *p = json!((matrix * glam::Vec3::from_array(xyz)).to_array());
            }
        }
        return Ok(mesh);
    }
    let end = n.map(|v| v - 1);
    if output == Output::UvMap {
        let step = end.map(|n| 0.25 / n as f32);
        let mut values = Vec::new();
        // Atlas tiles in mesh face order: bottom, front, top, back, left, right.
        for (u, v, origin, du, dv, reversed) in [
            (0, 1, [0.25, 0.375], step[0], -step[1], true),
            (0, 2, [0.25, 0.375], step[0], step[2], false),
            (0, 1, [0.25, 0.625], step[0], step[1], false),
            (0, 2, [1., 0.375], -step[0], step[2], true),
            (1, 2, [0.25, 0.375], -step[1], step[2], true),
            (1, 2, [0.5, 0.375], step[1], step[2], false),
        ] {
            for j in 0..end[v] {
                for i in 0..end[u] {
                    let mut corners = [[0, 0], [1, 0], [1, 1], [0, 1]];
                    if reversed {
                        corners[1..].reverse();
                    }
                    values.extend(corners.map(|[x, y]| {
                        [
                            origin[0] + (i + x) as f32 * du,
                            origin[1] + (j + y) as f32 * dv,
                            0.,
                        ]
                    }));
                }
            }
        }
        return Ok(json!({"domain":"CORNER","values":values}));
    }
    let mut indices = BTreeMap::new();
    let mut vertices = Vec::new();
    for z in 0..n[2] {
        for y in 0..n[1] {
            for x in 0..n[0] {
                let p = [x, y, z];
                if (0..3).all(|a| p[a] > 0 && p[a] < end[a]) {
                    continue;
                }
                indices.insert(p, vertices.len());
                vertices.push(std::array::from_fn::<_, 3, _>(|a| {
                    -size[a] * 0.5 + (size[a] / end[a] as f32) * p[a] as f32
                }));
            }
        }
    }
    let mut faces = Vec::new();
    let mut edges = Vec::new();
    let mut seen = BTreeSet::new();
    // Blender emits bottom, front, top, back, left, then right quads.
    for (u, v, w, layer, reverse) in [
        (0, 1, 2, 0, true),
        (0, 2, 1, 0, false),
        (0, 1, 2, end[2], false),
        (0, 2, 1, end[1], true),
        (1, 2, 0, 0, true),
        (1, 2, 0, end[0], false),
    ] {
        for j in 0..end[v] {
            for i in 0..end[u] {
                let mut face = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|[du, dv]| {
                    let mut p = [0; 3];
                    p[u] = i + du;
                    p[v] = j + dv;
                    p[w] = layer;
                    indices[&p]
                });
                if reverse {
                    face[1..].reverse();
                }
                for k in 0..4 {
                    let (a, b) = (face[(k + 3) % 4], face[k]);
                    let edge = [a.min(b), a.max(b)];
                    if seen.insert(edge) {
                        edges.push(edge);
                    }
                }
                faces.push(face);
            }
        }
    }
    // Blender serializes each edge map in insertion order, then concatenates the maps.
    if faces.len() >= 1000 {
        let threads = std::thread::available_parallelism().map_or(1, usize::from);
        let maps = 1usize << threads.min(8).ilog2();
        edges.sort_by_key(|edge| edge[0] & (maps - 1));
    }
    Ok(json!({"vertices":vertices,"edges":edges,"faces":faces}))
}

fn grid([sx, sy, nx, ny]: [f32; 4], output: Output) -> Result<Value, String> {
    if ![sx, sy, nx, ny].iter().all(|v| v.is_finite()) {
        return Err("non-finite grid input".into());
    }
    let (nx, ny) = (nx as usize, ny as usize);
    if nx.saturating_mul(ny) > 1_000_000 {
        return Err("grid exceeds evaluation capacity".into());
    }
    if output == Output::UvMap {
        let mut values = Vec::new();
        if nx > 1 && ny > 1 {
            let du = if sx == 0. { 0. } else { 1. / (nx - 1) as f32 };
            let dv = if sy == 0. { 0. } else { 1. / (ny - 1) as f32 };
            for x in 0..nx - 1 {
                for y in 0..ny - 1 {
                    for (i, j) in [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)] {
                        values.push([i as f32 * du, j as f32 * dv, 0.]);
                    }
                }
            }
        }
        return Ok(json!({"domain":"CORNER","values":values}));
    }
    if nx == 0 || ny == 0 {
        return Ok(json!({"vertices":[],"edges":[],"faces":[]}));
    }
    let coordinate = |i: usize, n: usize, size: f32| {
        if n == 1 {
            return 0.;
        }
        let intervals = (n - 1) as f32;
        (i as f32 - intervals * 0.5) * (size / intervals)
    };
    let mut vertices = Vec::with_capacity(nx * ny);
    let mut faces = Vec::new();
    let mut edges = Vec::new();
    for x in 0..nx {
        for y in 0..ny {
            let i = x * ny + y;
            vertices.push([coordinate(x, nx, sx), coordinate(y, ny, sy), 0.]);
            if y + 1 < ny {
                edges.push([i, i + 1]);
                if x + 1 < nx {
                    faces.push([i, i + ny, i + ny + 1, i + 1]);
                }
            }
        }
    }
    for y in 0..ny {
        for x in 0..nx - 1 {
            let i = x * ny + y;
            edges.push([i, i + ny]);
        }
    }
    Ok(json!({"vertices":vertices,"edges":edges,"faces":faces}))
}

fn blend_scalar_inputs<const N: usize>(src: &Value) -> Result<[Input; N], String> {
    let inputs = src["inputs"].as_array().ok_or("missing node inputs")?;
    let sockets = inputs
        .iter()
        .map(|s| {
            s["default_value"]
                .as_f64()
                .map(|v| Input::Constant(v as f32))
                .ok_or("missing numeric socket value")
        })
        .collect::<Result<Vec<_>, _>>()?;
    sockets
        .try_into()
        .map_err(|_| format!("expected {N} input sockets"))
}

pub fn mesh_output(value: Value) -> Result<crate::Mesh, String> {
    let mut mesh: crate::Mesh =
        serde_json::from_value(value).map_err(|_| "node output must be a mesh")?;
    // Scene meshes store loose edges explicitly and derive surface edges from polygons.
    let mut surface = std::collections::BTreeSet::new();
    for face in &mesh.faces {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            surface.insert((a.min(b), a.max(b)));
        }
    }
    mesh.edges
        .retain(|&[a, b]| !surface.contains(&(a.min(b), a.max(b))));
    Ok(mesh)
}
impl Tree {
    pub(crate) fn evaluate_mesh(
        &self,
        output: &str,
        input: Option<&crate::Mesh>,
        frame: f64,
        fps: f64,
    ) -> Result<crate::Mesh, String> {
        mesh_output(self.evaluate_mesh_value(output, input, frame, fps)?)
    }
    pub(crate) fn evaluate_mesh_value(
        &self,
        output: &str,
        input: Option<&crate::Mesh>,
        frame: f64,
        fps: f64,
    ) -> Result<Value, String> {
        self.order(None)?;
        self.evaluate_with_input(output, Some(Output::Mesh), input, frame, fps)
    }
    pub(crate) fn from_blend_graph(graph: &Value) -> Result<Self, String> {
        // Numeric IDs are Blender DNA NodeMathOperation values in file order.
        use Math::*;
        let operations = [
            Add,
            Subtract,
            Multiply,
            Divide,
            Sine,
            Cosine,
            Tangent,
            Arcsine,
            Arccosine,
            Arctan,
            Power,
            Logarithm,
            Minimum,
            Maximum,
            Round,
            LessThan,
            GreaterThan,
            Modulo,
            Absolute,
            Arctan2,
            Floor,
            Ceil,
            Fract,
            Sqrt,
            InverseSqrt,
            Sign,
            Exponent,
            Radians,
            Degrees,
            Sinh,
            Cosh,
            Tanh,
            Trunc,
            Snap,
            Wrap,
            Compare,
            MultiplyAdd,
            Pingpong,
            SmoothMin,
            SmoothMax,
            FlooredModulo,
        ];
        let tree_type = serde_json::from_value(graph["tree_type"].clone())
            .map_err(|_| "unsupported node tree type")?;
        let mut nodes = BTreeMap::new();
        let scalar = |v: &Value| {
            v["default_value"]
                .as_f64()
                .map(|n| n as f32)
                .ok_or("missing scalar socket default")
        };
        let color = |v: &Value| {
            serde_json::from_value::<[f32; 4]>(v["default_value"].clone())
                .map_err(|_| "missing RGBA socket default")
        };
        for src in graph["nodes"].as_array().ok_or("missing node list")? {
            let name = src["name"].as_str().ok_or("missing node name")?;
            if src["mute"] == true {
                return Err(format!("unsupported muted node {name}"));
            }
            let node = match src["type"].as_str() {
                Some("GeometryNodeTransform" | "FunctionNodeCombineTransform") => {
                    let sockets = src["inputs"]
                        .as_array()
                        .ok_or("missing transform sockets")?;
                    let input = |id: &str| {
                        sockets
                            .iter()
                            .find(|s| s["identifier"] == id)
                            .map(|s| &s["default_value"])
                    };
                    let vector = |id: &str| -> Result<[f32; 3], String> {
                        serde_json::from_value(
                            input(id).ok_or_else(|| format!("missing {id}"))?.clone(),
                        )
                        .map_err(|_| format!("invalid {id}"))
                    };
                    let translation = vector("Translation")?;
                    let rotation = vector("Rotation")?;
                    let scale = vector("Scale")?;
                    if src["type"] == "FunctionNodeCombineTransform" {
                        Node::FunctionNodeCombineTransform {
                            translation,
                            rotation,
                            scale,
                        }
                    } else {
                        let mode = match input("Mode").unwrap_or(&src["legacy_mode_id"]).as_i64() {
                            Some(0) => TransformMode::Components,
                            Some(1) => TransformMode::Matrix,
                            _ => return Err("unsupported transform mode".into()),
                        };
                        Node::GeometryNodeTransform {
                            geometry: None,
                            transform_link: None,
                            translation,
                            rotation,
                            scale,
                            mode,
                            transform: identity_matrix(),
                        }
                    }
                }
                Some("NodeGroupOutput" | "NodeGroupInput") => {
                    let is_input = src["type"] == "NodeGroupInput";
                    let sockets = src[if is_input { "outputs" } else { "inputs" }]
                        .as_array()
                        .ok_or("missing group interface")?;
                    if sockets
                        .first()
                        .is_none_or(|s| s["type"] != "NodeSocketGeometry")
                        || sockets
                            .iter()
                            .skip(1)
                            .any(|s| s["type"] != "NodeSocketVirtual")
                    {
                        return Err("Group interface requires one geometry interface socket".into());
                    }
                    if is_input {
                        Node::GroupInput
                    } else {
                        Node::GroupOutput { geometry: None }
                    }
                }
                Some("ShaderNodeCombineXYZ") => Node::ShaderNodeCombineXYZ {
                    inputs: blend_scalar_inputs(src)?,
                },
                Some("FunctionNodeInputVector") => Node::FunctionNodeInputVector {
                    vector: serde_json::from_value(src["vector"].clone())
                        .map_err(|_| "invalid Vector node value")?,
                },
                Some("GeometryNodeInputIndex") => Node::GeometryNodeInputIndex,
                Some("GeometryNodeInputNormal") => Node::GeometryNodeInputNormal,
                Some("GeometryNodeInputPosition") => Node::GeometryNodeInputPosition,
                Some("GeometryNodeSetPosition") => Node::GeometryNodeSetPosition {
                    selection_link: None,
                    field_links: [None, None],
                    geometry: None,
                    selection: src["inputs"][1]["default_value"]
                        .as_bool()
                        .ok_or("missing Set Position selection")?,
                    position: None,
                    offset: serde_json::from_value(src["inputs"][3]["default_value"].clone())
                        .map_err(|_| "invalid Set Position offset")?,
                },
                Some("GeometryNodeTriangulate") => {
                    use crate::modifiers::{NgonMethod, QuadMethod};
                    let minimum = &src["inputs"][2];
                    let threshold = minimum["identifier"] == "Minimum Vertices";
                    let legacy = threshold || minimum.is_null();
                    let (quad, ngon) = if legacy {
                        (&src["legacy_quad_method"], &src["legacy_ngon_method"])
                    } else {
                        (
                            &minimum["default_value"],
                            &src["inputs"][3]["default_value"],
                        )
                    };
                    Node::GeometryNodeTriangulate {
                        geometry: None,
                        selection_link: None,
                        selection: src["inputs"][1]["default_value"]
                            .as_bool()
                            .ok_or("missing Triangulate selection")?,
                        minimum_vertices: if threshold {
                            Some(Input::Constant(scalar(minimum)?))
                        } else {
                            None
                        },
                        quad_method: match quad.as_i64() {
                            Some(0) => QuadMethod::Beauty,
                            Some(1) => QuadMethod::Fixed,
                            Some(2) => QuadMethod::FixedAlternate,
                            Some(3) => QuadMethod::ShortestDiagonal,
                            Some(4) => QuadMethod::LongestDiagonal,
                            _ => return Err("unsupported Triangulate quad method".into()),
                        },
                        ngon_method: match ngon.as_i64() {
                            Some(0) => NgonMethod::Beauty,
                            Some(1) => NgonMethod::Clip,
                            _ => return Err("unsupported Triangulate n-gon method".into()),
                        },
                    }
                }
                Some("GeometryNodeFlipFaces") => Node::GeometryNodeFlipFaces {
                    selection_link: None,
                    geometry: None,
                    selection: src["inputs"][1]["default_value"]
                        .as_bool()
                        .ok_or("missing Flip Faces selection")?,
                },
                Some("GeometryNodeBoundBox") => Node::GeometryNodeBoundBox { geometry: None },
                Some("GeometryNodeMergeByDistance") => {
                    let legacy = src["inputs"][2]["identifier"] == "Distance";
                    let (mode, distance) = if legacy {
                        (&src["legacy_merge_mode"], &src["inputs"][2])
                    } else {
                        (&src["inputs"][2]["default_value"], &src["inputs"][3])
                    };
                    Node::GeometryNodeMergeByDistance {
                        selection_link: None,
                        geometry: None,
                        selection: src["inputs"][1]["default_value"]
                            .as_bool()
                            .ok_or("missing merge selection")?,
                        connected: match mode.as_i64() {
                            Some(0) => false,
                            Some(1) => true,
                            _ => return Err("unsupported Merge by Distance mode".into()),
                        },
                        distance: Input::Constant(scalar(distance)?),
                    }
                }
                Some("GeometryNodeSubdivideMesh") => Node::GeometryNodeSubdivideMesh {
                    geometry: None,
                    level: Input::Constant(scalar(&src["inputs"][1])?),
                },
                Some("GeometryNodeMeshCube") => Node::GeometryNodeMeshCube {
                    size_link: None,
                    size: serde_json::from_value(src["inputs"][0]["default_value"].clone())
                        .map_err(|_| "invalid cube size")?,
                    counts: [1, 2, 3]
                        .map(|i| scalar(&src["inputs"][i]).map(Input::Constant))
                        .into_iter()
                        .collect::<Result<Vec<_>, _>>()?
                        .try_into()
                        .unwrap_or_else(|_| unreachable!()),
                },
                Some("GeometryNodeMeshGrid") => Node::GeometryNodeMeshGrid {
                    inputs: blend_scalar_inputs(src)?,
                },
                Some("GeometryNodeMeshIcoSphere") => Node::GeometryNodeMeshIcoSphere {
                    inputs: blend_scalar_inputs(src)?,
                },
                Some("GeometryNodeMeshCircle") => Node::GeometryNodeMeshCircle {
                    inputs: blend_scalar_inputs(src)?,
                    fill_type: match src["fill_type_id"].as_u64() {
                        Some(0) => CircleFill::None,
                        Some(1) => CircleFill::Ngon,
                        Some(2) => CircleFill::TriangleFan,
                        _ => return Err("unsupported Mesh Circle fill".into()),
                    },
                },
                Some("GeometryNodeMeshLine") => Node::GeometryNodeMeshLine {
                    count: Input::Constant(scalar(&src["inputs"][0])?),
                    resolution: Input::Constant(scalar(&src["inputs"][1])?),
                    start: serde_json::from_value(src["inputs"][2]["default_value"].clone())
                        .map_err(|_| "invalid Mesh Line start")?,
                    offset: serde_json::from_value(src["inputs"][3]["default_value"].clone())
                        .map_err(|_| "invalid Mesh Line offset")?,
                    mode: match src["mode_id"].as_u64() {
                        Some(0) => LineMode::EndPoints,
                        Some(1) => LineMode::Offset,
                        _ => return Err("unsupported Mesh Line mode".into()),
                    },
                    count_mode: match src["count_mode_id"].as_u64() {
                        Some(0) => CountMode::Total,
                        Some(1) => CountMode::Resolution,
                        _ => return Err("unsupported Mesh Line count mode".into()),
                    },
                },
                Some("FunctionNodeInputColor") => Node::FunctionNodeInputColor {
                    color: serde_json::from_value(src["color"].clone())
                        .map_err(|_| "invalid Color node value")?,
                },
                Some("ShaderNodeRGB") => Node::ShaderNodeRGB {
                    color: color(&src["outputs"][0])?,
                },
                Some("ShaderNodeBsdfDiffuse") => Node::ShaderNodeBsdfDiffuse {
                    color: color(&src["inputs"][0])?,
                    color_link: None,
                    roughness: Input::Constant(scalar(&src["inputs"][1])?),
                },
                Some("ShaderNodeMapRange") => {
                    if src["data_type_id"].as_u64() != Some(10) {
                        return Err("only floating-point Map Range import is supported".into());
                    }
                    let mut inputs = map_inputs();
                    for (index, input) in inputs.iter_mut().enumerate() {
                        *input = Input::Constant(scalar(&src["inputs"][index])?);
                    }
                    Node::ShaderNodeMapRange {
                        inputs,
                        interpolation_type: match src["interpolation_id"].as_u64() {
                            Some(0) => MapInterpolation::Linear,
                            Some(1) => MapInterpolation::Stepped,
                            Some(2) => MapInterpolation::Smoothstep,
                            Some(3) => MapInterpolation::Smootherstep,
                            _ => return Err("unsupported Map Range interpolation".into()),
                        },
                        clamp: src["clamp"]
                            .as_bool()
                            .ok_or("missing Map Range clamp setting")?,
                    }
                }
                Some("ShaderNodeClamp") => Node::ShaderNodeClamp {
                    clamp_type: match src["clamp_type_id"].as_i64() {
                        Some(0) => ClampType::MinMax,
                        Some(1) => ClampType::Range,
                        _ => return Err("unsupported Clamp mode".into()),
                    },
                    inputs: blend_scalar_inputs(src)?,
                },
                Some(kind @ ("ShaderNodeCombineColor" | "FunctionNodeCombineColor")) => {
                    let mode = match src["color_mode_id"].as_u64() {
                        Some(0) => ColorMode::Rgb,
                        Some(1) => ColorMode::Hsv,
                        Some(2) => ColorMode::Hsl,
                        _ => return Err("unsupported Combine Color mode".into()),
                    };
                    if kind == "FunctionNodeCombineColor" {
                        let [r, g, b, alpha] = blend_scalar_inputs(src)?;
                        Node::FunctionNodeCombineColor {
                            mode,
                            inputs: [r, g, b],
                            alpha,
                        }
                    } else {
                        Node::ShaderNodeCombineColor {
                            mode,
                            inputs: blend_scalar_inputs(src)?,
                        }
                    }
                }
                Some("ShaderNodeBlackbody") => Node::ShaderNodeBlackbody {
                    temperature: Input::Constant(scalar(&src["inputs"][0])?),
                },
                Some("ShaderNodeEmission") => Node::ShaderNodeEmission {
                    color: color(&src["inputs"][0])?,
                    color_link: None,
                    strength: Input::Constant(scalar(&src["inputs"][1])?),
                },
                Some("ShaderNodeGamma") => Node::ShaderNodeGamma {
                    color: color(&src["inputs"][0])?,
                    color_link: None,
                    gamma: Input::Constant(scalar(&src["inputs"][1])?),
                },
                Some("ShaderNodeInvert") => Node::ShaderNodeInvert {
                    color: color(&src["inputs"][1])?,
                    color_link: None,
                    factor: Input::Constant(scalar(&src["inputs"][0])?),
                },
                Some("ShaderNodeRGBToBW") => Node::ShaderNodeRGBToBW {
                    color: color(&src["inputs"][0])?,
                    color_link: None,
                },
                Some("ShaderNodeOutputMaterial") => {
                    Node::ShaderNodeOutputMaterial { surface: None }
                }
                Some("ShaderNodeMixShader") => Node::ShaderNodeMixShader {
                    factor: Input::Constant(scalar(&src["inputs"][0])?),
                    inputs: [None, None],
                },
                Some("ShaderNodeAddShader") => Node::ShaderNodeAddShader {
                    inputs: [None, None],
                },
                Some("FunctionNodeInputBool") => Node::FunctionNodeInputBool {
                    boolean: src["boolean"].as_bool().ok_or("missing Boolean value")?,
                },
                Some("GeometryNodeInputSceneTime") => Node::GeometryNodeInputSceneTime,
                Some("FunctionNodeInputInt") => Node::FunctionNodeInputInt {
                    integer: serde_json::from_value(src["integer"].clone())
                        .map_err(|_| "invalid Integer node value")?,
                },
                Some("ShaderNodeValue") => Node::ShaderNodeValue {
                    value: scalar(&src["outputs"][0])?,
                },
                Some("ShaderNodeMath") => {
                    let id = src["operation_id"]
                        .as_u64()
                        .ok_or("missing Math operation")?;
                    let operation = operations
                        .get(id as usize)
                        .ok_or("unsupported Math operation")?
                        .clone();
                    let inputs = src["inputs"]
                        .as_array()
                        .ok_or("missing Math sockets")?
                        .iter()
                        .map(|s| scalar(s).map(Input::Constant))
                        .collect::<Result<_, _>>()?;
                    Node::ShaderNodeMath {
                        operation,
                        inputs,
                        use_clamp: src["use_clamp"] == true,
                    }
                }
                _ => return Err(format!("unsupported imported node {name}: {}", src["type"])),
            };
            nodes.insert(name.to_owned(), node);
        }
        let mut tree = Self { tree_type, nodes };
        let mut connected = BTreeSet::new();
        for link in graph["links"].as_array().ok_or("missing link list")? {
            if link["mute"] == true {
                continue;
            }
            let to = &link["to"];
            let socket = to["index"].as_u64().ok_or("missing input index")? as usize;
            let to = to["node"].as_str().ok_or("missing destination")?.to_owned();
            let socket = if matches!(
                tree.nodes.get(&to),
                Some(Node::GeometryNodeTransform { .. })
            ) && link["to"]["socket"] == "Transform"
            {
                5
            } else if matches!(
                tree.nodes.get(&to),
                Some(Node::GeometryNodeMergeByDistance { .. })
            ) && link["to"]["socket"] == "Distance"
            {
                3
            } else {
                socket
            };
            if !connected.insert((to.clone(), socket)) {
                return Err("multiple links to one input".into());
            }
            let source_socket = link["from"]["index"]
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .ok_or("invalid source output index")?;
            let from = link["from"]["node"]
                .as_str()
                .ok_or("missing source")?
                .to_owned();
            tree.edit(Edit::Connect {
                from,
                to,
                socket,
                source_socket,
            })?;
        }
        Ok(tree)
    }

    fn socket(&mut self, to: &str, socket: usize) -> Result<(&mut Input, f32), String> {
        let node = self.nodes.get_mut(to).ok_or("unknown destination node")?;
        if let Node::GeometryNodeTriangulate {
            minimum_vertices: Some(minimum),
            ..
        } = node
        {
            return if socket == 2 {
                Ok((minimum, 4.))
            } else {
                Err("expected Minimum Vertices socket 2".into())
            };
        }
        if let Node::GeometryNodeMergeByDistance { distance, .. } = node {
            return if socket == 3 {
                Ok((distance, 0.001))
            } else {
                Err("expected Distance socket 3".into())
            };
        }
        if let Node::GeometryNodeSubdivideMesh { level, .. } = node {
            return if socket == 1 {
                Ok((level, 1.))
            } else {
                Err("unknown Subdivide Mesh socket".into())
            };
        }
        if let Node::ShaderNodeBlackbody { temperature } = node {
            return if socket == 0 {
                Ok((temperature, 6500.))
            } else {
                Err("unknown Blackbody socket".into())
            };
        }
        if let Node::ShaderNodeGamma { gamma, .. } = node {
            return if socket == 1 {
                Ok((gamma, 1.))
            } else {
                Err("expected Gamma socket 1".into())
            };
        }
        if let Node::ShaderNodeInvert { factor, .. } = node {
            return if socket == 0 {
                Ok((factor, 1.))
            } else {
                Err("expected Invert factor socket 0".into())
            };
        }
        if let Node::FunctionNodeCombineColor { inputs, alpha, .. } = node {
            return if socket == 3 {
                Ok((alpha, 1.))
            } else {
                inputs
                    .get_mut(socket)
                    .map(|v| (v, 0.))
                    .ok_or_else(|| "unknown Combine Color socket".into())
            };
        }
        if let Node::ShaderNodeCombineXYZ { inputs } | Node::ShaderNodeCombineColor { inputs, .. } =
            node
        {
            return inputs
                .get_mut(socket)
                .map(|v| (v, 0.))
                .ok_or_else(|| "unknown Combine Color socket".into());
        }
        if let Node::ShaderNodeMixShader { factor, .. } = node {
            return if socket == 0 {
                Ok((factor, 0.5))
            } else {
                Err("expected Mix Shader factor socket 0".into())
            };
        }
        if let Node::ShaderNodeBsdfDiffuse { roughness, .. } = node {
            return if socket == 1 {
                Ok((roughness, 0.))
            } else {
                Err("expected Diffuse Roughness socket 1".into())
            };
        }
        if let Node::ShaderNodeEmission { strength, .. } = node {
            return if socket == 1 {
                Ok((strength, 1.))
            } else {
                Err("expected Emission Strength socket 1".into())
            };
        }
        if let Node::GeometryNodeMeshIcoSphere { inputs } = node {
            return inputs
                .get_mut(socket)
                .map(|v| (v, 1.))
                .ok_or_else(|| "unknown Ico Sphere socket".into());
        }
        if let Node::GeometryNodeMeshCircle { inputs, .. } = node {
            return inputs
                .get_mut(socket)
                .map(|v| (v, CIRCLE_DEFAULTS[socket]))
                .ok_or_else(|| "unknown Circle socket".into());
        }
        if let Node::GeometryNodeMeshCube { counts, .. } = node {
            return socket
                .checked_sub(1)
                .and_then(|i| counts.get_mut(i))
                .map(|v| (v, 2.))
                .ok_or_else(|| "unknown cube count socket".into());
        }
        if let Node::GeometryNodeMeshGrid { inputs } = node {
            return inputs
                .get_mut(socket)
                .map(|input| (input, if socket < 2 { 1. } else { 3. }))
                .ok_or_else(|| "unknown Grid socket".into());
        }
        if let Node::GeometryNodeMeshLine {
            count, resolution, ..
        } = node
        {
            return match socket {
                0 => Ok((count, 10.)),
                1 => Ok((resolution, 1.)),
                _ => Err("expected scalar Count or Resolution socket".into()),
            };
        }
        if let Node::ShaderNodeMapRange { inputs, .. } = node {
            return inputs
                .get_mut(socket)
                .map(|v| (v, MAP_DEFAULTS[socket]))
                .ok_or_else(|| "unknown Map Range socket".into());
        }
        if let Node::ShaderNodeClamp { inputs, .. } = node {
            return inputs
                .get_mut(socket)
                .map(|v| (v, CLAMP_DEFAULTS[socket]))
                .ok_or_else(|| "unknown Clamp socket".into());
        }
        let Node::ShaderNodeMath { inputs, .. } = node else {
            return Err("node has no input sockets".into());
        };
        if socket >= 3 {
            return Err("Math socket index must be 0, 1 or 2".into());
        }
        if inputs.len() <= socket {
            inputs.resize_with(socket + 1, Input::default);
        }
        Ok((&mut inputs[socket], 0.5))
    }
    fn update_sources(&mut self, id: &str, replacement: Option<&str>) {
        for node in self.nodes.values_mut() {
            let update = |slot: &mut Option<ShaderLink>| {
                if slot.as_ref().is_some_and(|link| link.from == id) {
                    if let (Some(link), Some(from)) = (slot.as_mut(), replacement) {
                        link.from = from.to_owned();
                    } else {
                        *slot = None;
                    }
                }
            };
            if let Node::GeometryNodeTransform { transform_link, .. } = node {
                update(transform_link);
            }
            if let Node::GeometryNodeSetPosition { field_links, .. } = node {
                field_links.iter_mut().for_each(update);
            }
            if let Node::GeometryNodeSetPosition { selection_link, .. }
            | Node::GeometryNodeTriangulate { selection_link, .. }
            | Node::GeometryNodeMergeByDistance { selection_link, .. }
            | Node::GeometryNodeFlipFaces { selection_link, .. } = node
            {
                update(selection_link);
            }
            node.shader_slots_mut().iter_mut().for_each(update);
            let slots: Vec<_> = match node {
                Node::FunctionNodeCombineColor { inputs, alpha, .. } => inputs
                    .iter_mut()
                    .map(|v| (v, 0.))
                    .chain(std::iter::once((alpha, 1.)))
                    .collect(),
                Node::ShaderNodeCombineXYZ { inputs }
                | Node::ShaderNodeCombineColor { inputs, .. } => {
                    inputs.iter_mut().map(|v| (v, 0.)).collect()
                }
                Node::ShaderNodeMapRange { inputs, .. } => {
                    inputs.iter_mut().zip(MAP_DEFAULTS).collect()
                }
                Node::ShaderNodeClamp { inputs, .. } => {
                    inputs.iter_mut().zip(CLAMP_DEFAULTS).collect()
                }
                Node::GeometryNodeTriangulate {
                    minimum_vertices: Some(v),
                    ..
                } => vec![(v, 4.)],
                Node::GeometryNodeMergeByDistance { distance, .. } => vec![(distance, 0.001)],
                Node::GeometryNodeSubdivideMesh { level, .. } => vec![(level, 1.)],
                Node::ShaderNodeBlackbody { temperature } => vec![(temperature, 6500.)],
                Node::ShaderNodeGamma { gamma, .. } => vec![(gamma, 1.)],
                Node::ShaderNodeInvert { factor, .. } => vec![(factor, 1.)],
                Node::ShaderNodeMixShader { factor, .. } => vec![(factor, 0.5)],
                Node::ShaderNodeBsdfDiffuse { roughness, .. } => vec![(roughness, 0.)],
                Node::ShaderNodeEmission { strength, .. } => vec![(strength, 1.)],
                Node::GeometryNodeMeshIcoSphere { inputs } => {
                    inputs.iter_mut().map(|v| (v, 1.)).collect()
                }
                Node::GeometryNodeMeshCircle { inputs, .. } => {
                    inputs.iter_mut().zip(CIRCLE_DEFAULTS).collect()
                }
                Node::GeometryNodeMeshCube { counts, .. } => {
                    counts.iter_mut().map(|v| (v, 2.)).collect()
                }
                Node::GeometryNodeMeshGrid { inputs } => {
                    inputs.iter_mut().zip([1., 1., 3., 3.]).collect()
                }
                Node::ShaderNodeMath { inputs, .. } => {
                    inputs.iter_mut().map(|v| (v, 0.5)).collect()
                }
                Node::GeometryNodeMeshLine {
                    count, resolution, ..
                } => vec![(count, 10.), (resolution, 1.)],
                _ => vec![],
            };
            for (slot, fallback) in slots {
                if let Input::Link { from, .. } = slot
                    && from == id
                {
                    if let Some(name) = replacement {
                        name.clone_into(from);
                        continue;
                    }
                    *slot = Input::Constant(slot.fallback_or(fallback));
                }
            }
        }
    }
    fn edit(&mut self, edit: Edit) -> Result<(), String> {
        match edit {
            Edit::SetMathOperation {
                id,
                operation,
                use_clamp,
            } => {
                let node = self.nodes.get_mut(&id).ok_or("unknown node")?;
                let Node::ShaderNodeMath {
                    operation: current,
                    use_clamp: clamp,
                    ..
                } = node
                else {
                    return Err("expected a Math node".into());
                };
                *current = operation;
                if let Some(value) = use_clamp {
                    *clamp = value;
                }
            }
            Edit::PutNode { id, node } => {
                self.nodes.insert(id, node);
            }
            Edit::RemoveNode { id } => {
                self.nodes.remove(&id).ok_or("unknown node")?;
                self.update_sources(&id, None);
            }
            Edit::Connect {
                from,
                to,
                socket,
                source_socket,
            } => {
                let bounds_vector = matches!(source_socket, 1 | 2)
                    && matches!(
                        self.nodes.get(&from),
                        Some(Node::GeometryNodeBoundBox { .. })
                    )
                    && matches!(
                        (self.nodes.get(&to), socket),
                        (Some(Node::GeometryNodeSetPosition { .. }), 2 | 3)
                            | (Some(Node::GeometryNodeMeshCube { .. }), 0)
                    );
                let cube_frame = source_socket == 1
                    && socket == 0
                    && matches!(
                        self.nodes.get(&from),
                        Some(Node::GeometryNodeInputSceneTime)
                    )
                    && matches!(self.nodes.get(&to), Some(Node::GeometryNodeMeshCube { .. }));
                if let Some(surface) = self
                    .nodes
                    .get_mut(&to)
                    .and_then(|n| n.shader_socket_mut(socket))
                {
                    if source_socket != 0 && !bounds_vector && !cube_frame {
                        return Err("unsupported source output index for this input".into());
                    }
                    *surface = Some(ShaderLink {
                        from,
                        source_socket,
                    });
                    return Ok(());
                }
                let (slot, fallback) = self.socket(&to, socket)?;
                *slot = Input::Link {
                    from,
                    source_socket,
                    default: Some(slot.fallback_or(fallback)),
                };
            }
            Edit::Disconnect { to, socket } => {
                if let Some(surface) = self
                    .nodes
                    .get_mut(&to)
                    .and_then(|n| n.shader_socket_mut(socket))
                {
                    *surface = None;
                    return Ok(());
                }
                let (slot, fallback) = self.socket(&to, socket)?;
                *slot = Input::Constant(slot.fallback_or(fallback));
            }
            Edit::SetDefault {
                to,
                socket,
                value: SocketDefault::Scalar(value),
            } => match self.socket(&to, socket)?.0 {
                Input::Constant(v) => *v = value,
                Input::Link { default, .. } => *default = Some(value),
            },
            Edit::SetDefault { to, socket, value } => {
                let node = self.nodes.get_mut(&to).ok_or("unknown destination node")?;
                match (node, socket, value) {
                    (Node::GeometryNodeMeshCube { size, .. }, 0, SocketDefault::Vector(v)) => {
                        *size = v
                    }
                    (
                        Node::GeometryNodeTriangulate { quad_method, .. },
                        2,
                        SocketDefault::Menu(method),
                    ) => {
                        *quad_method =
                            serde_json::from_value(Value::String(method.to_ascii_lowercase()))
                                .map_err(|_| "invalid Triangulate quad method")?;
                    }
                    (
                        Node::GeometryNodeTriangulate { ngon_method, .. },
                        3,
                        SocketDefault::Menu(method),
                    ) => {
                        *ngon_method =
                            serde_json::from_value(Value::String(method.to_ascii_lowercase()))
                                .map_err(|_| "invalid Triangulate n-gon method")?;
                    }
                    (
                        Node::GeometryNodeMergeByDistance { selection, .. },
                        1,
                        SocketDefault::Boolean(v),
                    ) => *selection = v,
                    (
                        Node::GeometryNodeMergeByDistance { connected, .. },
                        2,
                        SocketDefault::Menu(v),
                    ) => {
                        *connected = match v.to_ascii_lowercase().as_str() {
                            "all" => false,
                            "connected" => true,
                            _ => return Err("unknown merge mode".into()),
                        }
                    }
                    (
                        Node::GeometryNodeSetPosition { position, .. },
                        2,
                        SocketDefault::Vector(v),
                    ) => *position = Some(v),
                    (Node::GeometryNodeSetPosition { offset, .. }, 3, SocketDefault::Vector(v)) => {
                        *offset = v
                    }
                    (
                        Node::GeometryNodeSetPosition { selection, .. },
                        1,
                        SocketDefault::Boolean(v),
                    )
                    | (
                        Node::GeometryNodeTriangulate { selection, .. }
                        | Node::GeometryNodeFlipFaces { selection, .. },
                        1,
                        SocketDefault::Boolean(v),
                    ) => *selection = v,
                    (
                        Node::ShaderNodeRGBToBW { color, .. }
                        | Node::ShaderNodeGamma { color, .. }
                        | Node::ShaderNodeEmission { color, .. }
                        | Node::ShaderNodeBsdfDiffuse { color, .. },
                        0,
                        SocketDefault::Color(v),
                    )
                    | (Node::ShaderNodeInvert { color, .. }, 1, SocketDefault::Color(v)) => {
                        *color = v
                    }
                    (
                        Node::GeometryNodeMeshLine { start: slot, .. },
                        2,
                        SocketDefault::Vector(v),
                    )
                    | (
                        Node::GeometryNodeMeshLine { offset: slot, .. },
                        3,
                        SocketDefault::Vector(v),
                    )
                    | (
                        Node::FunctionNodeCombineTransform {
                            translation: slot, ..
                        },
                        0,
                        SocketDefault::Vector(v),
                    )
                    | (
                        Node::FunctionNodeCombineTransform { rotation: slot, .. },
                        1,
                        SocketDefault::Vector(v),
                    )
                    | (
                        Node::FunctionNodeCombineTransform { scale: slot, .. },
                        2,
                        SocketDefault::Vector(v),
                    )
                    | (
                        Node::GeometryNodeTransform {
                            translation: slot, ..
                        },
                        2,
                        SocketDefault::Vector(v),
                    )
                    | (
                        Node::GeometryNodeTransform { rotation: slot, .. },
                        3,
                        SocketDefault::Vector(v),
                    )
                    | (
                        Node::GeometryNodeTransform { scale: slot, .. },
                        4,
                        SocketDefault::Vector(v),
                    ) => *slot = v,
                    (
                        Node::GeometryNodeTransform {
                            transform: slot, ..
                        },
                        5,
                        SocketDefault::Matrix(v),
                    )
                    | (
                        Node::FunctionNodeMatrixDeterminant { matrix: slot, .. },
                        0,
                        SocketDefault::Matrix(v),
                    ) => *slot = v,
                    _ => return Err("default value does not match the input socket".into()),
                }
            }
        }
        Ok(())
    }
    fn dependencies<'a>(&'a self, id: &str, node: &'a Node) -> Result<BTreeSet<&'a str>, String> {
        if id.is_empty() {
            return Err("empty node id".into());
        }
        let mut deps = BTreeSet::new();
        let inputs: Vec<_> = match node {
            Node::FunctionNodeMatrixDeterminant { matrix_link, .. } => {
                if let Some(link) = matrix_link {
                    if !matches!(
                        self.nodes.get(&link.from),
                        Some(Node::FunctionNodeCombineTransform { .. })
                    ) {
                        return Err("expected a transform matrix source".into());
                    }
                    deps.insert(link.from.as_str());
                }
                vec![]
            }
            Node::FunctionNodeCombineTransform { .. } => {
                if !matches!(self.tree_type, TreeType::GeometryNodeTree) {
                    return Err("Combine Transform requires a geometry tree".into());
                }
                vec![]
            }
            Node::GeometryNodeInputSceneTime
            | Node::FunctionNodeInputBool { .. }
            | Node::FunctionNodeInputInt { .. }
            | Node::FunctionNodeInputVector { .. }
            | Node::GeometryNodeInputNormal
            | Node::GeometryNodeInputIndex
            | Node::GeometryNodeInputPosition
            | Node::GroupInput => {
                if !matches!(self.tree_type, TreeType::GeometryNodeTree) {
                    return Err("geometry input requires a geometry tree".into());
                }
                vec![]
            }
            Node::GeometryNodeSetPosition { geometry, .. }
            | Node::GeometryNodeTriangulate { geometry, .. }
            | Node::GeometryNodeFlipFaces { geometry, .. }
            | Node::GeometryNodeBoundBox { geometry, .. }
            | Node::GeometryNodeMergeByDistance { geometry, .. }
            | Node::GeometryNodeSubdivideMesh { geometry, .. }
            | Node::GroupOutput { geometry }
            | Node::GeometryNodeTransform { geometry, .. } => {
                if !matches!(self.tree_type, TreeType::GeometryNodeTree) {
                    return Err("geometry socket requires a geometry tree".into());
                }
                if let Node::GeometryNodeSetPosition {
                    selection_link: Some(link),
                    ..
                }
                | Node::GeometryNodeTriangulate {
                    selection_link: Some(link),
                    ..
                }
                | Node::GeometryNodeMergeByDistance {
                    selection_link: Some(link),
                    ..
                }
                | Node::GeometryNodeFlipFaces {
                    selection_link: Some(link),
                    ..
                } = node
                {
                    if !matches!(
                        self.nodes.get(&link.from),
                        Some(
                            Node::FunctionNodeInputBool { .. }
                                | Node::FunctionNodeInputInt { .. }
                                | Node::ShaderNodeValue { .. }
                                | Node::ShaderNodeMath { .. }
                                | Node::ShaderNodeClamp { .. }
                                | Node::ShaderNodeMapRange { .. }
                                | Node::GeometryNodeInputSceneTime
                                | Node::GeometryNodeInputIndex
                        )
                    ) {
                        return Err(
                            "expected a supported Boolean or numeric selection field".into()
                        );
                    }
                    deps.insert(link.from.as_str());
                }
                if let Node::GeometryNodeSetPosition { field_links, .. } = node {
                    for link in field_links.iter().flatten() {
                        if matches!(
                            self.nodes.get(&link.from),
                            Some(Node::GeometryNodeBoundBox { .. })
                        ) && matches!(link.source_socket, 1 | 2)
                        {
                            deps.insert(link.from.as_str());
                            continue;
                        }
                        if link.source_socket != 0 {
                            return Err("unsupported vector source socket".into());
                        }
                        if !matches!(
                            self.nodes.get(&link.from),
                            Some(
                                Node::ShaderNodeValue { .. }
                                    | Node::ShaderNodeMath { .. }
                                    | Node::ShaderNodeMapRange { .. }
                                    | Node::ShaderNodeClamp { .. }
                                    | Node::GeometryNodeInputSceneTime
                                    | Node::FunctionNodeInputInt { .. }
                                    | Node::ShaderNodeCombineXYZ { .. }
                                    | Node::FunctionNodeInputVector { .. }
                                    | Node::GeometryNodeInputIndex
                                    | Node::GeometryNodeInputPosition
                                    | Node::GeometryNodeInputNormal
                            )
                        ) {
                            return Err("expected a supported vector field".into());
                        }
                        deps.insert(link.from.as_str());
                    }
                }
                if let Node::GeometryNodeTransform {
                    transform_link: Some(link),
                    ..
                } = node
                {
                    if !matches!(
                        self.nodes.get(&link.from),
                        Some(Node::FunctionNodeCombineTransform { .. })
                    ) {
                        return Err("expected a transform matrix source".into());
                    }
                    deps.insert(link.from.as_str());
                }
                if let Some(link) = geometry {
                    if !matches!(
                        self.nodes.get(&link.from),
                        Some(
                            Node::GroupInput
                                | Node::GeometryNodeSetPosition { .. }
                                | Node::GeometryNodeTriangulate { .. }
                                | Node::GeometryNodeFlipFaces { .. }
                                | Node::GeometryNodeBoundBox { .. }
                                | Node::GeometryNodeMergeByDistance { .. }
                                | Node::GeometryNodeSubdivideMesh { .. }
                                | Node::GeometryNodeMeshIcoSphere { .. }
                                | Node::GeometryNodeMeshCircle { .. }
                                | Node::GeometryNodeMeshCube { .. }
                                | Node::GeometryNodeMeshGrid { .. }
                                | Node::GeometryNodeMeshLine { .. }
                                | Node::GeometryNodeTransform { .. }
                        )
                    ) {
                        return Err("expected a geometry output".into());
                    }
                    deps.insert(link.from.as_str());
                }
                if let Node::GeometryNodeSubdivideMesh { level, .. }
                | Node::GeometryNodeMergeByDistance {
                    distance: level, ..
                } = node
                {
                    vec![level]
                } else if let Node::GeometryNodeTriangulate {
                    minimum_vertices: Some(minimum),
                    ..
                } = node
                {
                    vec![minimum]
                } else {
                    vec![]
                }
            }
            Node::ShaderNodeOutputMaterial { .. }
            | Node::ShaderNodeAddShader { .. }
            | Node::ShaderNodeMixShader { .. } => {
                if !matches!(self.tree_type, TreeType::ShaderNodeTree) {
                    return Err("Material Output requires a shader node tree".into());
                }
                let slots: &[Option<ShaderLink>] = match node {
                    Node::ShaderNodeOutputMaterial { surface } => std::slice::from_ref(surface),
                    Node::ShaderNodeAddShader { inputs }
                    | Node::ShaderNodeMixShader { inputs, .. } => inputs,
                    _ => unreachable!(),
                };
                for link in slots.iter().flatten() {
                    if !matches!(
                        self.nodes.get(&link.from),
                        Some(
                            Node::ShaderNodeEmission { .. }
                                | Node::ShaderNodeBsdfDiffuse { .. }
                                | Node::ShaderNodeAddShader { .. }
                                | Node::ShaderNodeMixShader { .. }
                        )
                    ) {
                        return Err("Surface needs a supported shader source".into());
                    }
                    deps.insert(link.from.as_str());
                }
                if let Node::ShaderNodeMixShader { factor, .. } = node {
                    vec![factor]
                } else {
                    vec![]
                }
            }
            Node::ShaderNodeBlackbody { temperature } => vec![temperature],
            Node::ShaderNodeRGBToBW { color_link, .. }
            | Node::ShaderNodeGamma { color_link, .. }
            | Node::ShaderNodeInvert { color_link, .. }
            | Node::ShaderNodeEmission { color_link, .. }
            | Node::ShaderNodeBsdfDiffuse { color_link, .. } => {
                if matches!(
                    node,
                    Node::ShaderNodeEmission { .. } | Node::ShaderNodeBsdfDiffuse { .. }
                ) && !matches!(self.tree_type, TreeType::ShaderNodeTree)
                {
                    return Err("material node requires a shader node tree".into());
                }
                if let Some(link) = color_link {
                    if !matches!(
                        self.nodes.get(&link.from),
                        Some(
                            Node::ShaderNodeValue { .. }
                                | Node::ShaderNodeCombineXYZ { .. }
                                | Node::FunctionNodeInputVector { .. }
                                | Node::ShaderNodeMath { .. }
                                | Node::ShaderNodeMapRange { .. }
                                | Node::ShaderNodeClamp { .. }
                                | Node::ShaderNodeRGBToBW { .. }
                                | Node::FunctionNodeMatrixDeterminant { .. }
                                | Node::FunctionNodeInputInt { .. }
                                | Node::FunctionNodeInputBool { .. }
                                | Node::GeometryNodeInputSceneTime
                                | Node::FunctionNodeInputColor { .. }
                                | Node::ShaderNodeRGB { .. }
                                | Node::ShaderNodeBlackbody { .. }
                                | Node::ShaderNodeGamma { .. }
                                | Node::ShaderNodeInvert { .. }
                                | Node::FunctionNodeCombineColor { .. }
                                | Node::ShaderNodeCombineColor { .. }
                        )
                    ) {
                        return Err("expected a color, scalar or vector source".into());
                    }
                    deps.insert(link.from.as_str());
                }
                match node {
                    Node::ShaderNodeGamma { gamma, .. } => vec![gamma],
                    Node::ShaderNodeInvert { factor, .. } => vec![factor],
                    Node::ShaderNodeBsdfDiffuse { roughness, .. } => vec![roughness],
                    Node::ShaderNodeEmission { strength, .. } => vec![strength],
                    _ => vec![],
                }
            }
            Node::GeometryNodeMeshIcoSphere { inputs }
            | Node::GeometryNodeMeshCircle { inputs, .. } => {
                if !matches!(self.tree_type, TreeType::GeometryNodeTree) {
                    return Err("mesh primitive requires a geometry node tree".into());
                }
                inputs.iter().collect()
            }
            Node::GeometryNodeMeshCube {
                counts, size_link, ..
            } => {
                if !matches!(self.tree_type, TreeType::GeometryNodeTree) {
                    return Err("Cube requires a geometry tree".into());
                }
                if let Some(link) = size_link {
                    if !matches!(
                        (self.nodes.get(&link.from), link.source_socket),
                        (
                            Some(
                                Node::FunctionNodeInputVector { .. }
                                    | Node::ShaderNodeCombineXYZ { .. }
                                    | Node::ShaderNodeValue { .. }
                                    | Node::ShaderNodeMath { .. }
                                    | Node::ShaderNodeClamp { .. }
                                    | Node::ShaderNodeMapRange { .. }
                                    | Node::FunctionNodeInputInt { .. }
                                    | Node::FunctionNodeInputBool { .. }
                            ),
                            0
                        ) | (Some(Node::GeometryNodeBoundBox { .. }), 1 | 2)
                            | (Some(Node::GeometryNodeInputSceneTime), 0 | 1)
                    ) {
                        return Err("expected a vector output for Cube Size".into());
                    }
                    deps.insert(link.from.as_str());
                }
                counts.iter().collect()
            }
            Node::GeometryNodeMeshGrid { inputs } => {
                if !matches!(self.tree_type, TreeType::GeometryNodeTree) {
                    return Err("Grid requires a geometry node tree".into());
                }
                inputs.iter().collect()
            }
            Node::GeometryNodeMeshLine {
                count, resolution, ..
            } => {
                if !matches!(self.tree_type, TreeType::GeometryNodeTree) {
                    return Err("Mesh Line requires a geometry node tree".into());
                }
                vec![count, resolution]
            }
            Node::ShaderNodeValue { .. }
            | Node::FunctionNodeInputColor { .. }
            | Node::ShaderNodeRGB { .. } => vec![],
            Node::FunctionNodeCombineColor { inputs, alpha, .. } => {
                inputs.iter().chain(std::iter::once(alpha)).collect()
            }
            Node::ShaderNodeMapRange { inputs, .. } => inputs.iter().collect(),
            Node::ShaderNodeCombineXYZ { inputs }
            | Node::ShaderNodeCombineColor { inputs, .. }
            | Node::ShaderNodeClamp { inputs, .. } => inputs.iter().collect(),
            Node::ShaderNodeMath { inputs, .. } => {
                if inputs.len() > 3 {
                    return Err("Math has three value sockets".into());
                }
                inputs.iter().collect()
            }
        };
        for input in inputs {
            if let Input::Link {
                from,
                source_socket,
                ..
            } = input
            {
                if *source_socket != 0
                    && !(*source_socket == 1
                        && matches!(self.nodes.get(from), Some(Node::GeometryNodeInputSceneTime)))
                {
                    return Err("unsupported source output index".into());
                }
                if matches!(
                    self.nodes.get(from),
                    Some(
                        Node::GeometryNodeMeshLine { .. }
                            | Node::GeometryNodeInputNormal
                            | Node::GeometryNodeInputPosition
                            | Node::GroupInput
                            | Node::GeometryNodeSetPosition { .. }
                            | Node::GeometryNodeTriangulate { .. }
                            | Node::GeometryNodeFlipFaces { .. }
                            | Node::GeometryNodeBoundBox { .. }
                            | Node::GeometryNodeMergeByDistance { .. }
                            | Node::GeometryNodeSubdivideMesh { .. }
                            | Node::GroupOutput { .. }
                            | Node::GeometryNodeTransform { .. }
                            | Node::FunctionNodeCombineTransform { .. }
                            | Node::GeometryNodeMeshIcoSphere { .. }
                            | Node::GeometryNodeMeshCircle { .. }
                            | Node::GeometryNodeMeshCube { .. }
                            | Node::GeometryNodeMeshGrid { .. }
                            | Node::ShaderNodeEmission { .. }
                            | Node::ShaderNodeBsdfDiffuse { .. }
                            | Node::ShaderNodeOutputMaterial { .. }
                            | Node::ShaderNodeAddShader { .. }
                            | Node::ShaderNodeMixShader { .. }
                    )
                ) {
                    return Err("expected a scalar output".into());
                }
                if !self.nodes.contains_key(from) {
                    return Err(format!("unknown source {from}"));
                }
                deps.insert(from.as_str());
            }
        }
        Ok(deps)
    }

    fn order(&self, target: Option<&str>) -> Result<Vec<&str>, String> {
        let mut incoming = BTreeMap::new();
        let mut outgoing = BTreeMap::<&str, Vec<&str>>::new();
        let mut ready = VecDeque::new();
        let mut pending: Vec<&str> = match target {
            Some(id) => vec![self.nodes.get_key_value(id).ok_or("unknown target node")?.0],
            None => self.nodes.keys().map(String::as_str).collect(),
        };
        while let Some(id) = pending.pop() {
            if incoming.contains_key(id) {
                continue;
            }
            let deps = self.dependencies(id, &self.nodes[id])?;
            incoming.insert(id, deps.len());
            if deps.is_empty() {
                ready.push_back(id);
            }
            for src in deps {
                outgoing.entry(src).or_default().push(id);
                if target.is_some() {
                    pending.push(src);
                }
            }
        }
        let mut ordered = Vec::new();
        while let Some(id) = ready.pop_front() {
            ordered.push(id);
            for &dest in outgoing.get(id).into_iter().flatten() {
                let n = incoming.get_mut(dest).unwrap();
                *n -= 1;
                if *n == 0 {
                    ready.push_back(dest)
                }
            }
        }
        if ordered.len() != incoming.len() {
            return Err("cyclic scalar graph".into());
        }
        Ok(ordered)
    }
    fn evaluate(&self, target: &str, output: Option<Output>) -> Result<Value, String> {
        self.evaluate_with_input(target, output, None, 1., 24.)
    }
    fn evaluate_with_input(
        &self,
        target: &str,
        output: Option<Output>,
        input: Option<&crate::Mesh>,
        frame: f64,
        fps: f64,
    ) -> Result<Value, String> {
        self.evaluate_at_index(target, output, input, frame, fps, None)
    }
    fn evaluate_at_index(
        &self,
        target: &str,
        output: Option<Output>,
        input: Option<&crate::Mesh>,
        frame: f64,
        fps: f64,
        element: Option<(usize, &[&str])>,
    ) -> Result<Value, String> {
        if !frame.is_finite() || !fps.is_finite() || fps <= 0. {
            return Err("invalid scene time".into());
        }
        let target_node = self.nodes.get(target).ok_or("unknown target node")?;
        let primary = match target_node {
            Node::GeometryNodeInputSceneTime => Output::Seconds,
            Node::ShaderNodeCombineXYZ { .. } | Node::FunctionNodeInputVector { .. } => {
                Output::Vector
            }
            Node::FunctionNodeInputBool { .. } => Output::Boolean,
            Node::FunctionNodeInputInt { .. } => Output::Integer,
            Node::GeometryNodeInputIndex => Output::Index,
            Node::GeometryNodeInputNormal => Output::Normal,
            Node::GeometryNodeInputPosition => Output::Position,
            Node::ShaderNodeRGBToBW { .. } => Output::Val,
            Node::ShaderNodeMapRange { .. } => Output::Result,
            Node::ShaderNodeClamp { .. } => Output::Result,
            Node::FunctionNodeMatrixDeterminant { .. } => Output::Determinant,
            Node::FunctionNodeCombineTransform { .. } => Output::Transform,
            Node::GroupInput
            | Node::GeometryNodeSetPosition { .. }
            | Node::GeometryNodeTriangulate { .. }
            | Node::GeometryNodeFlipFaces { .. }
            | Node::GeometryNodeBoundBox { .. }
            | Node::GeometryNodeMergeByDistance { .. }
            | Node::GeometryNodeSubdivideMesh { .. }
            | Node::GroupOutput { .. }
            | Node::GeometryNodeTransform { .. } => Output::Geometry,
            Node::FunctionNodeInputColor { .. }
            | Node::ShaderNodeRGB { .. }
            | Node::ShaderNodeBlackbody { .. }
            | Node::ShaderNodeGamma { .. }
            | Node::ShaderNodeInvert { .. }
            | Node::FunctionNodeCombineColor { .. }
            | Node::ShaderNodeCombineColor { .. } => Output::Color,
            Node::ShaderNodeAddShader { .. } | Node::ShaderNodeMixShader { .. } => Output::Shader,
            Node::ShaderNodeOutputMaterial { .. } => Output::Surface,
            Node::ShaderNodeEmission { .. } => Output::Emission,
            Node::ShaderNodeBsdfDiffuse { .. } => Output::Bsdf,
            Node::GeometryNodeMeshIcoSphere { .. }
            | Node::GeometryNodeMeshCircle { .. }
            | Node::GeometryNodeMeshCube { .. }
            | Node::GeometryNodeMeshGrid { .. }
            | Node::GeometryNodeMeshLine { .. } => Output::Mesh,
            _ => Output::Value,
        };
        let output = output.unwrap_or(primary);
        if output != primary
            && !(matches!(target_node, Node::GeometryNodeBoundBox { .. })
                && matches!(output, Output::Min | Output::Max | Output::BoundingBox))
            && !(primary == Output::Seconds && output == Output::Frame)
            && !(primary == Output::Geometry && output == Output::Mesh)
            && !(output == Output::UvMap
                && matches!(
                    target_node,
                    Node::GeometryNodeMeshCube { .. }
                        | Node::GeometryNodeMeshGrid { .. }
                        | Node::GeometryNodeMeshIcoSphere { .. }
                ))
        {
            return Err("node has no such output socket".into());
        }
        if let Node::FunctionNodeInputVector { vector } = target_node {
            return Ok(json!(vector));
        }
        if matches!(
            target_node,
            Node::GeometryNodeInputIndex
                | Node::GeometryNodeInputPosition
                | Node::GeometryNodeInputNormal
        ) {
            return Err("field requires a geometry evaluation context".into());
        }
        if matches!(target_node, Node::GroupInput) {
            return Ok(match input {
                Some(mesh) => {
                    json!({"vertices":mesh.vertices,"edges":mesh.edges,"faces":mesh.faces})
                }
                None => json!({"vertices":[],"edges":[],"faces":[]}),
            });
        }
        let selection_mask =
            |default: bool, link: &Option<ShaderLink>, count: usize| -> Result<Vec<bool>, String> {
                let Some(link) = link else {
                    return Ok(vec![default; count]);
                };
                if matches!(self.nodes[&link.from], Node::GeometryNodeInputIndex) {
                    return Ok((0..count).map(|i| i > 0).collect());
                }
                let order = self.order(Some(&link.from))?;
                let selected = |index| {
                    let value = self.evaluate_at_index(
                        &link.from,
                        None,
                        input,
                        frame,
                        fps,
                        Some((index, &order)),
                    )?;
                    value
                        .as_bool()
                        .or_else(|| value.as_f64().map(|v| v > 0.))
                        .ok_or_else(|| "expected numeric selection".to_owned())
                };
                if order
                    .iter()
                    .any(|id| matches!(self.nodes[*id], Node::GeometryNodeInputIndex))
                {
                    (0..count).map(selected).collect()
                } else {
                    Ok(vec![selected(0)?; count])
                }
            };
        if let Node::GeometryNodeSetPosition {
            geometry,
            selection,
            selection_link,
            position,
            offset,
            field_links,
        } = target_node
        {
            let Some(link) = geometry else {
                return Ok(json!({"vertices":[],"edges":[],"faces":[]}));
            };
            let mut mesh =
                self.evaluate_with_input(&link.from, Some(Output::Mesh), input, frame, fps)?;
            let mask = selection_mask(
                *selection,
                selection_link,
                mesh["vertices"]
                    .as_array()
                    .ok_or("expected mesh vertices")?
                    .len(),
            )?;
            if mask.iter().any(|&selected| selected) {
                let sources = field_links
                    .each_ref()
                    .map(|link| link.as_ref().map(|l| &self.nodes[&l.from]));
                let evaluate_vector =
                    |name: &str, index, order: &[&str]| -> Result<[f32; 3], String> {
                        let value = self.evaluate_at_index(
                            name,
                            None,
                            input,
                            frame,
                            fps,
                            Some((index, order)),
                        )?;
                        if let Some(v) = value.as_f64() {
                            Ok([v as f32; 3])
                        } else {
                            serde_json::from_value(value)
                                .map_err(|_| "expected vector field output".into())
                        }
                    };
                let mut constants = [None; 2];
                let mut indexed = [None, None];
                for (i, link) in field_links.iter().enumerate() {
                    if let Some(link) = link {
                        if matches!(sources[i], Some(Node::GeometryNodeBoundBox { .. })) {
                            let output = if link.source_socket == 1 {
                                Output::Min
                            } else {
                                Output::Max
                            };
                            let value = self.evaluate_with_input(
                                &link.from,
                                Some(output),
                                input,
                                frame,
                                fps,
                            )?;
                            constants[i] = Some(
                                serde_json::from_value(value)
                                    .map_err(|_| "invalid bounding box vector")?,
                            );
                            continue;
                        }
                        if matches!(
                            sources[i],
                            Some(
                                Node::GeometryNodeInputIndex
                                    | Node::GeometryNodeInputPosition
                                    | Node::GeometryNodeInputNormal
                            )
                        ) {
                            continue;
                        }
                        let order = self.order(Some(&link.from))?;
                        if order
                            .iter()
                            .any(|id| matches!(self.nodes[*id], Node::GeometryNodeInputIndex))
                        {
                            indexed[i] = Some((link.from.as_str(), order));
                        } else {
                            constants[i] = Some(evaluate_vector(&link.from, 0, &order)?);
                        }
                    }
                }
                let normals = if sources
                    .iter()
                    .any(|s| matches!(s, Some(Node::GeometryNodeInputNormal)))
                {
                    let geometry: crate::Mesh = serde_json::from_value(mesh.clone())
                        .map_err(|_| "invalid mesh for normal field")?;
                    crate::sculpt::point_normals(&geometry)
                } else {
                    Vec::new()
                };
                for (i, point) in mesh["vertices"]
                    .as_array_mut()
                    .ok_or("expected mesh vertices")?
                    .iter_mut()
                    .enumerate()
                    .filter(|(i, _)| mask[*i])
                {
                    let original: [f32; 3] = serde_json::from_value(point.take())
                        .map_err(|_| "invalid vertex position")?;
                    let field = |slot: usize, fallback| -> Result<[f32; 3], String> {
                        if let Some((name, order)) = &indexed[slot] {
                            return evaluate_vector(name, i, order);
                        }
                        Ok(match sources[slot] {
                            Some(Node::GeometryNodeInputIndex) => [i as f32; 3],
                            Some(Node::GeometryNodeInputNormal) => normals[i],
                            Some(Node::GeometryNodeInputPosition) => original,
                            _ => constants[slot].unwrap_or(fallback),
                        })
                    };
                    let base = field(0, position.unwrap_or(original))?;
                    let offset = field(1, *offset)?;
                    let result = std::array::from_fn::<_, 3, _>(|i| base[i] + offset[i]);
                    if !result.iter().all(|v| v.is_finite()) {
                        return Err("Set Position coordinate overflow".into());
                    }
                    *point = json!(result);
                }
            }
            return Ok(mesh);
        }
        if let Node::GeometryNodeTriangulate {
            geometry,
            selection,
            selection_link,
            quad_method,
            ngon_method,
            minimum_vertices,
        } = target_node
        {
            let Some(link) = geometry else {
                return Ok(json!({"vertices":[],"edges":[],"faces":[]}));
            };
            let mut mesh =
                self.evaluate_with_input(&link.from, Some(Output::Mesh), input, frame, fps)?;
            let vertices: Vec<[f64; 3]> = serde_json::from_value(mesh["vertices"].clone())
                .map_err(|_| "invalid mesh vertices")?;
            let faces: Vec<Vec<usize>> =
                serde_json::from_value(mesh["faces"].take()).map_err(|_| "invalid mesh faces")?;
            let mask = selection_mask(*selection, selection_link, faces.len())?;
            let minimum = match minimum_vertices {
                None => 4,
                Some(Input::Constant(v)) => *v as usize,
                Some(Input::Link {
                    from,
                    source_socket,
                    ..
                }) => self
                    .evaluate_with_input(
                        from,
                        (*source_socket == 1).then_some(Output::Frame),
                        input,
                        frame,
                        fps,
                    )?
                    .as_f64()
                    .ok_or("expected numeric Minimum Vertices")? as usize,
            }
            .max(4);
            if minimum_vertices.is_some() {
                let mut faces = faces;
                quad_method.triangulate_bmesh_faces(
                    &vertices,
                    &mut faces,
                    mask.into_iter(),
                    minimum,
                    *ngon_method,
                )?;
                mesh["faces"] = json!(faces);
                return Ok(mesh);
            }
            let mut result = Vec::new();
            let mut quads = Vec::new();
            let mut unchanged = Vec::new();
            for (face, selected) in faces.into_iter().zip(mask) {
                match (selected && face.len() >= minimum, face.as_slice()) {
                    (true, &[a, b, c, d]) => {
                        let pair = if quad_method.split_ac(&vertices, [a, b, c, d]) {
                            [[c, a, b], [a, c, d]]
                        } else {
                            [[b, d, a], [d, b, c]]
                        };
                        quads.extend(pair.map(Vec::from));
                    }
                    (true, corners) if corners.len() > 4 => {
                        quad_method.triangulate(&vertices, corners, *ngon_method, &mut result)?;
                    }
                    _ => unchanged.push(face),
                }
            }
            result.extend(quads);
            let triangle_key = |face: &[usize]| {
                let mut key = [face[0], face[1], face[2]];
                key.sort_unstable();
                key
            };
            let mut generated = BTreeSet::new();
            result.retain(|face| generated.insert(triangle_key(face)));
            result.extend(
                unchanged
                    .into_iter()
                    .filter(|face| face.len() != 3 || !generated.contains(&triangle_key(face))),
            );
            mesh["faces"] = json!(result);
            return Ok(mesh);
        }
        if let Node::GeometryNodeFlipFaces {
            geometry,
            selection,
            selection_link,
        } = target_node
        {
            let Some(link) = geometry else {
                return Ok(json!({"vertices":[],"edges":[],"faces":[]}));
            };
            let mut mesh =
                self.evaluate_with_input(&link.from, Some(Output::Mesh), input, frame, fps)?;
            let mask = selection_mask(
                *selection,
                selection_link,
                mesh["faces"].as_array().ok_or("expected mesh faces")?.len(),
            )?;
            {
                for (_, face) in mesh["faces"]
                    .as_array_mut()
                    .ok_or("expected mesh faces")?
                    .iter_mut()
                    .enumerate()
                    .filter(|(i, _)| mask[*i])
                {
                    let corners = face.as_array_mut().ok_or("expected face corners")?;
                    if let Some(rest) = corners.get_mut(1..) {
                        rest.reverse();
                    }
                }
            }
            return Ok(mesh);
        }
        if let Node::GeometryNodeBoundBox { geometry } = target_node {
            let mut min = [f64::INFINITY; 3];
            let mut max = [f64::NEG_INFINITY; 3];
            if let Some(link) = geometry {
                let source =
                    self.evaluate_with_input(&link.from, Some(Output::Mesh), input, frame, fps)?;
                for point in source["vertices"]
                    .as_array()
                    .ok_or("expected mesh vertices")?
                {
                    for axis in 0..3 {
                        let x = point[axis].as_f64().ok_or("expected vertex coordinate")?;
                        min[axis] = min[axis].min(x);
                        max[axis] = max[axis].max(x);
                    }
                }
            }
            if !min[0].is_finite() {
                return Ok(if matches!(output, Output::Min | Output::Max) {
                    json!([0., 0., 0.])
                } else {
                    json!({"vertices":[],"edges":[],"faces":[]})
                });
            }
            if output == Output::Min {
                return Ok(json!(min));
            }
            if output == Output::Max {
                return Ok(json!(max));
            }
            let vertices: Vec<[f64; 3]> = (0..8)
                .map(|i| std::array::from_fn(|k| if i & (1 << k) == 0 { min[k] } else { max[k] }))
                .collect();
            return Ok(json!({"vertices":vertices,
                "edges":[[0,1],[0,2],[2,3],[1,3],[0,4],[1,5],[4,5],[4,6],[5,7],[6,7],[2,6],[3,7]],
                "faces":[[0,2,3,1],[0,1,5,4],[4,5,7,6],[2,6,7,3],[0,4,6,2],[1,3,7,5]]}));
        }
        if let Node::GeometryNodeSubdivideMesh { geometry, level }
        | Node::GeometryNodeMergeByDistance {
            geometry,
            distance: level,
            ..
        } = target_node
        {
            let Some(geometry) = geometry else {
                return Ok(json!({"vertices":[],"edges":[],"faces":[]}));
            };
            let source =
                self.evaluate_with_input(&geometry.from, Some(Output::Mesh), input, frame, fps)?;
            let level = match level {
                Input::Constant(v) => *v,
                Input::Link {
                    from,
                    source_socket,
                    ..
                } => self
                    .evaluate_with_input(
                        from,
                        (*source_socket == 1).then_some(Output::Frame),
                        input,
                        frame,
                        fps,
                    )?
                    .as_f64()
                    .ok_or("expected numeric mesh operation input")? as f32,
            };
            if let Node::GeometryNodeMergeByDistance {
                selection,
                selection_link,
                connected,
                ..
            } = target_node
            {
                let mask = selection_mask(
                    *selection,
                    selection_link,
                    source["vertices"]
                        .as_array()
                        .ok_or("expected mesh vertices")?
                        .len(),
                )?;
                if !mask.iter().any(|&b| b) {
                    return Ok(source);
                }
                let mut mesh: crate::Mesh =
                    serde_json::from_value(source).map_err(|_| "expected mesh geometry")?;
                if *connected {
                    crate::weld::connected(&mut mesh, level.max(0.), false, &[], Some(&mask))?;
                } else {
                    crate::weld::by_distance(&mut mesh, level.max(0.), &[], Some(&mask))?;
                }
                return Ok(json!({"vertices":mesh.vertices,"edges":mesh.edges,"faces":mesh.faces}));
            }
            let level = level as i32;
            if level <= 0 {
                return Ok(source);
            }
            let mut mesh = mesh_output(source)?;
            for _ in 0..level.min(11) {
                mesh = crate::subdivision::subdivide(&mesh, true)?;
            }
            let mut edges: BTreeSet<_> = mesh.edges.into_iter().collect();
            for face in &mesh.faces {
                for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                    edges.insert([a.min(b), a.max(b)]);
                }
            }
            return Ok(json!({"vertices":mesh.vertices,"edges":edges,"faces":mesh.faces}));
        }
        if let Node::GroupOutput { geometry } = target_node {
            return match geometry {
                Some(link) => {
                    self.evaluate_with_input(&link.from, Some(Output::Mesh), input, frame, fps)
                }
                None => Ok(json!({"vertices":[],"edges":[],"faces":[]})),
            };
        }
        let mut values = BTreeMap::new();
        if matches!(target_node, Node::GeometryNodeTransform { .. }) {
            let mut chain = Vec::new();
            let mut source = target;
            while let Node::GeometryNodeTransform {
                geometry,
                translation,
                rotation,
                scale,
                mode,
                transform,
                transform_link,
            } = &self.nodes[source]
            {
                let Some(link) = geometry else {
                    return Ok(json!({"vertices":[],"edges":[],"faces":[]}));
                };
                chain.push(match mode {
                    TransformMode::Matrix => match transform_link {
                        Some(link) => self.nodes[&link.from].combined_transform()?,
                        None => *transform,
                    },
                    TransformMode::Components => component_matrix(*translation, *rotation, *scale),
                });
                source = &link.from;
            }
            let mut mesh =
                self.evaluate_with_input(source, Some(Output::Mesh), input, frame, fps)?;
            let vertices = mesh["vertices"]
                .as_array_mut()
                .ok_or("expected mesh vertices")?;
            for vertex in vertices {
                let mut p: [f32; 3] =
                    serde_json::from_value(vertex.take()).map_err(|_| "invalid mesh vertex")?;
                for matrix in chain.iter().rev() {
                    p = std::array::from_fn(|i| {
                        let [a, b, c, d] = matrix[i];
                        a * p[0] + b * p[1] + c * p[2] + d
                    });
                }
                if !p.iter().all(|v| v.is_finite()) {
                    return Err("transformed vertex overflow".into());
                }
                *vertex = json!(p);
            }
            return Ok(mesh);
        }
        if let Node::ShaderNodeOutputMaterial { surface } = target_node {
            return match surface {
                Some(link) => self.evaluate_with_input(&link.from, None, input, frame, fps),
                None => Ok(Value::Null),
            };
        }
        let mut rough_layers = BTreeMap::<&str, RoughLayers>::new();
        let mut surfaces = BTreeMap::<&str, [[f32; 3]; 2]>::new();
        let mut colors = BTreeMap::new();
        let computed_order;
        let order = match element {
            Some((_, order)) => order,
            None => {
                computed_order = self.order(Some(target))?;
                &computed_order
            }
        };
        for &id in order {
            let linked_color = |link: &ShaderLink| {
                colors.get(link.from.as_str()).copied().unwrap_or_else(|| {
                    let v = values[&(link.from.as_str(), 0)];
                    [v, v, v, 1.]
                })
            };
            let value = match &self.nodes[id] {
                Node::FunctionNodeMatrixDeterminant {
                    matrix,
                    matrix_link,
                } => determinant(match matrix_link {
                    Some(link) => self.nodes[&link.from].combined_transform()?,
                    None => *matrix,
                }),
                node @ (Node::FunctionNodeInputVector { .. }
                | Node::ShaderNodeCombineXYZ { .. }) => {
                    let vector = match node {
                        Node::FunctionNodeInputVector { vector } => *vector,
                        Node::ShaderNodeCombineXYZ { inputs } => {
                            inputs.each_ref().map(|v| match v {
                                Input::Constant(n) => *n,
                                Input::Link {
                                    from,
                                    source_socket,
                                    ..
                                } => values[&(from.as_str(), *source_socket)],
                            })
                        }
                        _ => unreachable!(),
                    };
                    if id == target {
                        return Ok(json!(vector));
                    }
                    let [x, y, z] = vector;
                    colors.insert(id, [x, y, z, 1.]);
                    vector.iter().sum::<f32>() / 3.
                }
                node @ Node::FunctionNodeCombineTransform { .. } => {
                    if id == target {
                        return Ok(json!(node.combined_transform()?));
                    }
                    continue;
                }
                Node::GeometryNodeInputIndex => {
                    element.ok_or("Index requires a geometry element")?.0 as f32
                }
                Node::ShaderNodeOutputMaterial { .. }
                | Node::GeometryNodeInputNormal
                | Node::GeometryNodeInputPosition
                | Node::GroupInput
                | Node::GeometryNodeSetPosition { .. }
                | Node::GeometryNodeTriangulate { .. }
                | Node::GeometryNodeFlipFaces { .. }
                | Node::GeometryNodeBoundBox { .. }
                | Node::GeometryNodeMergeByDistance { .. }
                | Node::GeometryNodeSubdivideMesh { .. }
                | Node::GroupOutput { .. }
                | Node::GeometryNodeTransform { .. } => {
                    continue;
                }
                Node::ShaderNodeAddShader { inputs } | Node::ShaderNodeMixShader { inputs, .. } => {
                    let weights = if let Node::ShaderNodeMixShader { factor, .. } = &self.nodes[id]
                    {
                        let t = match factor {
                            Input::Constant(v) => *v,
                            Input::Link {
                                from,
                                source_socket,
                                ..
                            } => values[&(from.as_str(), *source_socket)],
                        }
                        .clamp(0., 1.);
                        [1. - t, t]
                    } else {
                        [1., 1.]
                    };
                    let mut sum = [[0.; 3]; 2];
                    let mut layers = RoughLayers::new();
                    for (slot, weight) in inputs.iter().zip(weights) {
                        let Some(link) = slot else { continue };
                        if weight == 0. {
                            continue;
                        }
                        for (&key, &(color, r, w)) in &rough_layers[link.from.as_str()] {
                            layers.entry(key).or_insert((color, r, 0.)).2 += weight * w;
                        }
                        for (v, s) in sum
                            .iter_mut()
                            .flatten()
                            .zip(surfaces[link.from.as_str()].into_iter().flatten())
                        {
                            *v += s * weight;
                        }
                    }
                    if id == target {
                        return surface_result(sum, &layers);
                    }
                    rough_layers.insert(id, layers);
                    surfaces.insert(id, sum);
                    continue;
                }
                node @ (Node::FunctionNodeInputColor { .. }
                | Node::ShaderNodeRGB { .. }
                | Node::ShaderNodeBlackbody { .. }
                | Node::ShaderNodeGamma { .. }
                | Node::ShaderNodeInvert { .. }
                | Node::FunctionNodeCombineColor { .. }
                | Node::ShaderNodeCombineColor { .. }) => {
                    let color = match node {
                        Node::ShaderNodeGamma {
                            gamma,
                            color,
                            color_link,
                        } => {
                            let mut rgba = color_link.as_ref().map_or(*color, linked_color);
                            let exponent = match gamma {
                                Input::Constant(v) => *v,
                                Input::Link {
                                    from,
                                    source_socket,
                                    ..
                                } => values[&(from.as_str(), *source_socket)],
                            };
                            for c in &mut rgba[..3] {
                                if exponent == 0.
                                    && matches!(self.tree_type, TreeType::ShaderNodeTree)
                                {
                                    *c = 1.;
                                } else if *c > 0. {
                                    *c = c.powf(exponent);
                                }
                            }
                            rgba
                        }
                        Node::ShaderNodeInvert {
                            factor,
                            color,
                            color_link,
                        } => {
                            let mut rgba = color_link.as_ref().map_or(*color, linked_color);
                            let fac = match factor {
                                Input::Constant(v) => *v,
                                Input::Link {
                                    from,
                                    source_socket,
                                    ..
                                } => values[&(from.as_str(), *source_socket)],
                            };
                            for c in &mut rgba[..3] {
                                *c = (1. - fac) * *c + fac * (1. - *c);
                            }
                            rgba
                        }
                        Node::ShaderNodeBlackbody { temperature } => blackbody(match temperature {
                            Input::Constant(v) => *v,
                            Input::Link {
                                from,
                                source_socket,
                                ..
                            } => values[&(from.as_str(), *source_socket)],
                        }),
                        Node::FunctionNodeInputColor { color } | Node::ShaderNodeRGB { color } => {
                            *color
                        }
                        Node::FunctionNodeCombineColor { mode, inputs, .. }
                        | Node::ShaderNodeCombineColor { mode, inputs } => {
                            let read = |input: &Input| match input {
                                Input::Constant(v) => *v,
                                Input::Link {
                                    from,
                                    source_socket,
                                    ..
                                } => values[&(from.as_str(), *source_socket)],
                            };
                            let mut channels = inputs.each_ref().map(read);
                            if matches!(node, Node::ShaderNodeCombineColor { .. })
                                && !matches!(mode, ColorMode::Rgb)
                            {
                                channels[0] = channels[0].rem_euclid(1.);
                            }
                            let mut rgba = mode.combine(channels);
                            if let Node::FunctionNodeCombineColor { alpha, .. } = node {
                                rgba[3] = read(alpha);
                            }
                            rgba
                        }
                        _ => unreachable!(),
                    };
                    if id == target {
                        if !color.iter().all(|v| v.is_finite()) {
                            return Err("non-finite color".into());
                        }
                        return Ok(json!(color));
                    }
                    values.insert((id, 0), luminance(color));
                    colors.insert(id, color);
                    continue;
                }
                Node::ShaderNodeEmission {
                    color, color_link, ..
                }
                | Node::ShaderNodeBsdfDiffuse {
                    color, color_link, ..
                } => {
                    let color = color_link.as_ref().map_or(*color, linked_color);
                    let surface = if let Node::ShaderNodeEmission { strength, .. } = &self.nodes[id]
                    {
                        let strength = match strength {
                            Input::Constant(v) => *v,
                            Input::Link {
                                from,
                                source_socket,
                                ..
                            } => values[&(from.as_str(), *source_socket)],
                        };
                        [std::array::from_fn(|i| color[i] * strength), [0.; 3]]
                    } else {
                        [[0.; 3], std::array::from_fn(|i| color[i].max(0.))]
                    };
                    let mut layers = RoughLayers::new();
                    if let Node::ShaderNodeBsdfDiffuse { roughness, .. } = &self.nodes[id] {
                        let r = match roughness {
                            Input::Constant(v) => *v,
                            Input::Link {
                                from,
                                source_socket,
                                ..
                            } => values[&(from.as_str(), *source_socket)],
                        };
                        if r > 0. {
                            layers.insert(id, (surface[1], r.min(1.), 1.));
                        }
                    }
                    if id == target {
                        return surface_result(surface, &layers);
                    }
                    rough_layers.insert(id, layers);
                    surfaces.insert(id, surface);
                    continue;
                }
                Node::GeometryNodeMeshIcoSphere { inputs } => {
                    if id != target {
                        continue;
                    }
                    let [radius, levels] = inputs.each_ref().map(|input| match input {
                        Input::Constant(v) => *v,
                        Input::Link {
                            from,
                            source_socket,
                            ..
                        } => values[&(from.as_str(), *source_socket)],
                    });
                    return ico_sphere(radius, levels, output);
                }
                Node::GeometryNodeMeshCircle { inputs, fill_type } => {
                    if id != target {
                        continue;
                    }
                    let [count, radius] = inputs.each_ref().map(|input| match input {
                        Input::Constant(v) => *v,
                        Input::Link {
                            from,
                            source_socket,
                            ..
                        } => values[&(from.as_str(), *source_socket)],
                    });
                    return circle(count, radius, fill_type);
                }
                Node::GeometryNodeMeshCube {
                    size,
                    counts,
                    size_link,
                } => {
                    if id != target {
                        continue;
                    }
                    let size = if let Some(link) = size_link {
                        let output = match (&self.nodes[&link.from], link.source_socket) {
                            (Node::GeometryNodeBoundBox { .. }, 1) => Some(Output::Min),
                            (Node::GeometryNodeBoundBox { .. }, 2) => Some(Output::Max),
                            (Node::GeometryNodeInputSceneTime, 1) => Some(Output::Frame),
                            _ => None,
                        };
                        let value =
                            self.evaluate_with_input(&link.from, output, input, frame, fps)?;
                        if let Some(number) = value.as_f64() {
                            [number as f32; 3]
                        } else if let Some(flag) = value.as_bool() {
                            [u8::from(flag) as f32; 3]
                        } else {
                            serde_json::from_value(value)
                                .map_err(|_| "expected vector or scalar Cube Size")?
                        }
                    } else {
                        *size
                    };
                    return cube(
                        size,
                        counts.each_ref().map(|v| match v {
                            Input::Constant(n) => *n,
                            Input::Link {
                                from,
                                source_socket,
                                ..
                            } => values[&(from.as_str(), *source_socket)],
                        }),
                        output,
                    );
                }
                Node::GeometryNodeMeshGrid { inputs } => {
                    if id != target {
                        continue;
                    }
                    return grid(
                        inputs.each_ref().map(|input| match input {
                            Input::Constant(v) => *v,
                            Input::Link {
                                from,
                                source_socket,
                                ..
                            } => values[&(from.as_str(), *source_socket)],
                        }),
                        output,
                    );
                }
                Node::GeometryNodeMeshLine {
                    mode,
                    count_mode,
                    count,
                    resolution,
                    start,
                    offset,
                } => {
                    if id != target {
                        continue;
                    }
                    let scalar = |input: &Input| match input {
                        Input::Constant(v) => *v,
                        Input::Link {
                            from,
                            source_socket,
                            ..
                        } => values[&(from.as_str(), *source_socket)],
                    };
                    let mut n = scalar(count).trunc();
                    let mut delta = *offset;
                    if matches!(mode, LineMode::EndPoints) {
                        let diff: [f32; 3] = std::array::from_fn(|k| offset[k] - start[k]);
                        if matches!(count_mode, CountMode::Resolution) {
                            let length = diff.iter().map(|x| x * x).sum::<f32>().sqrt();
                            let step = scalar(resolution).max(0.0001);
                            n = (length / step + 1.).trunc();
                            delta = diff.map(|x| if length == 0. { 0. } else { x / length * step });
                        } else {
                            delta = diff.map(|x| if n <= 1. { 0. } else { x / (n - 1.) });
                        }
                    }
                    if !n.is_finite() || n > 1_000_000. {
                        return Err("line exceeds evaluation capacity".into());
                    }
                    let n = n.max(0.) as usize;
                    let mut vertices = Vec::with_capacity(n);
                    for i in 0..n {
                        let p: [f32; 3] = std::array::from_fn(|k| start[k] + i as f32 * delta[k]);
                        if !p.iter().all(|v| v.is_finite()) {
                            return Err("non-finite mesh position".into());
                        }
                        vertices.push(p);
                    }
                    let edges: Vec<_> = (1..n).map(|i| [i - 1, i]).collect();
                    return Ok(json!({"vertices":vertices,"edges":edges,"faces":[]}));
                }
                Node::ShaderNodeMapRange {
                    inputs,
                    interpolation_type,
                    clamp,
                } => {
                    let [value, from_min, from_max, to_min, to_max, steps] =
                        inputs.each_ref().map(|input| match input {
                            Input::Constant(v) => *v,
                            Input::Link {
                                from,
                                source_socket,
                                ..
                            } => values[&(from.as_str(), *source_socket)],
                        });
                    let shader = matches!(self.tree_type, TreeType::ShaderNodeTree);
                    let t = if from_max == from_min {
                        0.
                    } else {
                        (value - from_min) / (from_max - from_min)
                    };
                    let bounded = t.clamp(0., 1.);
                    let factor = match interpolation_type {
                        MapInterpolation::Linear => t,
                        MapInterpolation::Stepped if steps == 0. || (shader && steps < 0.) => 0.,
                        MapInterpolation::Stepped => (t * (steps + 1.)).floor() / steps,
                        MapInterpolation::Smoothstep => bounded * bounded * (3. - 2. * bounded),
                        MapInterpolation::Smootherstep => {
                            bounded.powi(3) * (bounded * (bounded * 6. - 15.) + 10.)
                        }
                    };
                    let result = if shader && from_min == from_max {
                        0.
                    } else {
                        to_min + factor * (to_max - to_min)
                    };
                    if *clamp
                        && matches!(
                            interpolation_type,
                            MapInterpolation::Linear | MapInterpolation::Stepped
                        )
                    {
                        result.clamp(to_min.min(to_max), to_min.max(to_max))
                    } else {
                        result
                    }
                }
                Node::ShaderNodeClamp { inputs, clamp_type } => {
                    let [v, a, b] = inputs.each_ref().map(|input| match input {
                        Input::Constant(v) => *v,
                        Input::Link {
                            from,
                            source_socket,
                            ..
                        } => values[&(from.as_str(), *source_socket)],
                    });
                    match clamp_type {
                        ClampType::MinMax => v.max(a).min(b),
                        ClampType::Range => v.clamp(a.min(b), a.max(b)),
                    }
                }
                Node::ShaderNodeRGBToBW { color, color_link } => {
                    let rgba = color_link.as_ref().map_or(*color, linked_color);
                    luminance(rgba)
                }
                Node::FunctionNodeInputBool { boolean } => {
                    if id == target {
                        return Ok(json!(boolean));
                    }
                    u8::from(*boolean) as f32
                }
                Node::FunctionNodeInputInt { integer } => {
                    if id == target {
                        return Ok(json!(integer));
                    }
                    *integer as f32
                }
                Node::GeometryNodeInputSceneTime => {
                    values.insert((id, 1), frame as f32);
                    if id == target && output == Output::Frame {
                        frame as f32
                    } else {
                        (frame / fps) as f32
                    }
                }
                Node::ShaderNodeValue { value } => *value,

                Node::ShaderNodeMath {
                    operation,
                    inputs,
                    use_clamp,
                } => {
                    let [a, b, c] = std::array::from_fn(|i| match inputs.get(i) {
                        None => 0.5,
                        Some(Input::Constant(v)) => *v,
                        Some(Input::Link {
                            from,
                            source_socket,
                            ..
                        }) => values[&(from.as_str(), *source_socket)],
                    });
                    let out = match operation {
                        Math::Power => {
                            if b == 0. {
                                1.
                            } else if a < 0. && b.trunc() != b {
                                0.
                            } else {
                                a.powf(b)
                            }
                        }
                        Math::Logarithm => {
                            if a <= 0. || b <= 0. || b == 1. {
                                0.
                            } else {
                                a.ln() / b.ln()
                            }
                        }
                        Math::Exponent => a.exp(),
                        Math::Sign => {
                            if a == 0. {
                                0.
                            } else {
                                a.signum()
                            }
                        }
                        Math::Compare => {
                            u8::from(a == b || (a - b).abs() <= c.max(f32::EPSILON)) as f32
                        }
                        Math::Snap => {
                            if b == 0. {
                                0.
                            } else {
                                (a / b).floor() * b
                            }
                        }
                        Math::Wrap => {
                            if b == c {
                                c
                            } else {
                                a - (b - c) * ((a - c) / (b - c)).floor()
                            }
                        }
                        Math::Pingpong => {
                            if b == 0. {
                                0.
                            } else {
                                let t = (a - b) / (2. * b);
                                ((t - t.floor()) * b * 2. - b).abs()
                            }
                        }
                        Math::SmoothMin => smooth_min(a, b, c),
                        Math::SmoothMax => -smooth_min(-a, -b, c),
                        Math::Sinh => a.sinh(),
                        Math::Cosh => a.cosh(),
                        Math::Tanh => a.tanh(),
                        Math::Arcsine => a.clamp(-1., 1.).asin(),
                        Math::Arccosine => a.clamp(-1., 1.).acos(),
                        Math::MultiplyAdd => a * b + c,
                        Math::Absolute => a.abs(),
                        Math::Floor => a.floor(),
                        Math::Ceil => a.ceil(),
                        Math::Round => (a + 0.5).floor(),
                        Math::Trunc => a.trunc(),
                        Math::Fract => a - a.floor(),
                        Math::Sine => a.sin(),
                        Math::Cosine => a.cos(),
                        Math::Tangent => a.tan(),
                        Math::Arctan => a.atan(),
                        Math::Arctan2 => a.atan2(b),
                        Math::Radians => a.to_radians(),
                        Math::Degrees => a.to_degrees(),
                        Math::Sqrt => a.max(0.).sqrt(),
                        Math::InverseSqrt => {
                            if a > 0. {
                                1. / a.sqrt()
                            } else {
                                0.
                            }
                        }
                        Math::LessThan => u8::from(a < b) as f32,
                        Math::GreaterThan => u8::from(a > b) as f32,
                        Math::Modulo => {
                            if b == 0. {
                                0.
                            } else {
                                a % b
                            }
                        }
                        Math::FlooredModulo => {
                            if b == 0. {
                                0.
                            } else {
                                a - (a / b).floor() * b
                            }
                        }
                        Math::Add => a + b,
                        Math::Subtract => a - b,
                        Math::Multiply => a * b,
                        Math::Divide => {
                            if b == 0.0 {
                                0.0
                            } else {
                                a / b
                            }
                        }
                        Math::Minimum => a.min(b),
                        Math::Maximum => a.max(b),
                    };
                    if *use_clamp { out.clamp(0., 1.) } else { out }
                }
            };
            if id == target {
                return if value.is_finite() {
                    Ok(json!(value))
                } else {
                    Err("non-finite scalar output".into())
                };
            }
            values.insert((id, 0), value);
        }
        Err("unknown target node".into())
    }
}

#[derive(Default)]
pub struct Trees(BTreeMap<String, Tree>);
impl Trees {
    pub(crate) fn get(&self, name: &str) -> Result<&Tree, String> {
        self.0.get(name).ok_or_else(|| "unknown tree".into())
    }

    pub fn execute(&mut self, cmd: Command) -> Result<Value, String> {
        match cmd {
            Command::ImportBlend {
                path,
                source,
                owner,
                name,
            } => {
                if self.0.contains_key(&name) {
                    return Err("destination tree already exists".into());
                }
                let graph = crate::blend_mesh::read_node_tree(&path, &source, owner)?;
                let tree = Tree::from_blend_graph(&graph)?;
                self.execute(Command::Put { name, tree })
            }
            Command::Put { name, tree } => {
                tree.order(None)?;
                self.0.insert(name.clone(), tree);
                Ok(json!({"name":name}))
            }
            Command::RenameNode { name, id, new_id } => {
                let tree = self.0.get_mut(&name).ok_or("unknown tree")?;
                if new_id.is_empty() || (id != new_id && tree.nodes.contains_key(&new_id)) {
                    return Err("new node id must be nonempty and unique".into());
                }
                let node = tree.nodes.remove(&id).ok_or("unknown node")?;
                tree.nodes.insert(new_id.clone(), node);
                tree.update_sources(&id, Some(&new_id));
                Ok(json!({"name":name,"node":new_id}))
            }
            Command::Get { name } => Ok(json!(self.0.get(&name).ok_or("unknown tree")?)),
            Command::Edit { name, edits } => {
                let stored = self.0.get_mut(&name).ok_or("unknown tree")?;
                let mut tree = stored.clone();
                for edit in edits {
                    tree.edit(edit)?;
                }
                tree.order(None)?;
                *stored = tree;
                Ok(json!({"name":name}))
            }
            Command::EvaluateAt {
                name,
                node,
                output,
                frame,
                fps,
            } => self
                .0
                .get(&name)
                .ok_or("unknown tree")?
                .evaluate_with_input(&node, output, None, frame, fps),
            Command::Evaluate { name, node, output } => self
                .0
                .get(&name)
                .ok_or("unknown tree")?
                .evaluate(&node, output),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_combine_color_outside_unit_range() {
        // Blender 5.1 geometry-node outputs with linked float inputs.
        for (mode, inputs, expected) in [
            (
                ColorMode::Hsv,
                [-0.33, 1.2, 1.4],
                [1.4, -0.28000006, -0.28000006, 1.],
            ),
            (
                ColorMode::Hsl,
                [1.75, -0.4, -0.25],
                [-0.15, -0.35, -0.35, 1.],
            ),
        ] {
            assert_eq!(mode.combine(inputs), expected);
        }
    }

    #[test]
    fn legacy_triangulate_threshold() {
        let graph = json!({"tree_type":"GeometryNodeTree","nodes":[
            {"type":"NodeGroupInput","name":"mesh","outputs":[{"type":"NodeSocketGeometry"}]},
            {"type":"FunctionNodeInputInt","name":"threshold","integer":5},
            {"type":"GeometryNodeTriangulate","name":"tri","legacy_quad_method":1,"legacy_ngon_method":1,
             "inputs":[{},{"default_value":true},{"identifier":"Minimum Vertices","default_value":4}]}
        ],"links":[
            {"from":{"node":"mesh","index":0},"to":{"node":"tri","index":0}},
            {"from":{"node":"threshold","index":0},"to":{"node":"tri","index":2}}
        ]});
        let mut tree = Tree::from_blend_graph(&graph).unwrap();
        let mesh = serde_json::from_value(
            json!({"vertices":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],"faces":[[0,1,2,3]]}),
        )
        .unwrap();
        let evaluate = |tree: &Tree| {
            tree.evaluate_with_input("tri", None, Some(&mesh), 1., 24.)
                .unwrap()["faces"]
                .clone()
        };
        assert_eq!(evaluate(&tree), json!([[0, 1, 2, 3]]));
        tree.edit(Edit::Disconnect {
            to: "tri".into(),
            socket: 2,
        })
        .unwrap();
        assert_eq!(evaluate(&tree), json!([[0, 2, 3], [0, 1, 2]]));
    }

    #[test]
    fn target_order_visits_only_transitive_sources() {
        let tree: Tree = serde_json::from_value(json!({"tree_type":"ShaderNodeTree","nodes":{
            "factor":{"type":"ShaderNodeValue","value":2},
            "square":{"type":"ShaderNodeMath","operation":"MULTIPLY","inputs":[{"from":"factor"},{"from":"factor"}]},
            "light":{"type":"ShaderNodeEmission","strength":{"from":"square"}},
            "unused":{"type":"ShaderNodeValue","value":3}
        }})).unwrap();
        assert_eq!(
            tree.order(Some("light")).unwrap(),
            ["factor", "square", "light"]
        );
        assert_eq!(tree.order(None).unwrap().len(), 4);
    }
}
