use crate::{
    Scene,
    nodes::{Command, Output, Trees},
};
#[derive(serde::Serialize)]
pub struct Frame {
    pub(crate) width: usize,
    pub(crate) height: usize,
    #[serde(skip)]
    pub(crate) pixel_aspect: [f64; 2],
    pub(crate) pixels: Vec<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) alpha: Option<Vec<f32>>,
    pub(crate) color_space: &'static str,
}

// H.264 extended SAR stores a 16-bit numerator and denominator. Use the
// closest bounded continued-fraction approximation for fractional pixel sizes.
pub(crate) fn sample_aspect_ratio([width, height]: [f64; 2]) -> (u32, u32) {
    const LIMIT: u32 = 65535;
    let ratio = (width / height).clamp(1. / f64::from(LIMIT), f64::from(LIMIT));
    let mut x = ratio;
    let (mut p0, mut q0) = (0u32, 1u32);
    let (mut p1, mut q1) = (1u32, 0u32);
    loop {
        let bound = |prev: u32, cur: u32| (LIMIT - prev).checked_div(cur).unwrap_or(LIMIT);
        let max = bound(p0, p1).min(bound(q0, q1));
        if x.floor() > f64::from(max) {
            let (p, q) = (p0 + max * p1, q0 + max * q1);
            if q > 0
                && (f64::from(p) / f64::from(q) - ratio).abs()
                    < (f64::from(p1) / f64::from(q1) - ratio).abs()
            {
                return (p, q);
            }
            return (p1, q1);
        }
        let k = x.floor() as u32;
        (p0, p1) = (p1, p0 + k * p1);
        (q0, q1) = (q1, q0 + k * q1);
        if x.fract() == 0. {
            return (p1, q1);
        }
        x = 1. / x.fract();
    }
}

impl Frame {
    pub(crate) fn resolve(self, grid: usize) -> Self {
        if grid == 1 {
            return self;
        }
        let width = self.width / grid;
        let height = self.height / grid;
        let mut pixels = vec![[0.; 3]; width * height];
        let mut alpha = self.alpha.as_ref().map(|_| vec![0.; width * height]);
        let weight = 1.0 / (grid * grid) as f64;
        for y in 0..height {
            for x in 0..width {
                let mut rgb = [0f64; 3];
                let mut coverage = 0.;
                for j in 0..grid {
                    for k in 0..grid {
                        let i = (y * grid + j) * self.width + x * grid + k;
                        for (sum, v) in rgb.iter_mut().zip(self.pixels[i]) {
                            *sum += f64::from(v);
                        }
                        if let Some(a) = &self.alpha {
                            coverage += f64::from(a[i]);
                        }
                    }
                }
                pixels[y * width + x] = rgb.map(|sum| (sum * weight) as f32);
                if let Some(a) = &mut alpha {
                    a[y * width + x] = (coverage * weight) as f32;
                }
            }
        }
        Self {
            width,
            height,
            pixels,
            alpha,
            pixel_aspect: self.pixel_aspect,
            color_space: self.color_space,
        }
    }
    pub fn write_exr(&self, file: &mut std::fs::File) -> Result<(), String> {
        use exr::prelude::*;
        let channels = SpecificChannels::rgba(|Vec2(x, y): Vec2<usize>| {
            let i = y * self.width + x;
            let [r, g, b] = self.pixels[i];
            (r, g, b, self.alpha.as_ref().map_or(1., |alpha| alpha[i]))
        });
        let mut image = Image::from_channels((self.width, self.height), channels);
        image.attributes.pixel_aspect = (self.pixel_aspect[0] / self.pixel_aspect[1]) as f32;
        image.write().to_unbuffered(file).map_err(|e| e.to_string())
    }
    pub fn png(&self) -> Result<Vec<u8>, png::EncodingError> {
        let mut buffer = Vec::new();
        let mut encoder = png::Encoder::new(&mut buffer, self.width as u32, self.height as u32);
        if self.pixel_aspect[0] != self.pixel_aspect[1] {
            let (width, height) = sample_aspect_ratio(self.pixel_aspect);
            encoder.set_pixel_dims(Some(png::PixelDimensions {
                xppu: height,
                yppu: width,
                unit: png::Unit::Unspecified,
            }));
        }
        encoder.set_color(if self.alpha.is_some() {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
        let mut writer = encoder.write_header()?;
        let mut bytes =
            Vec::with_capacity(self.pixels.len() * (3 + usize::from(self.alpha.is_some())));
        for (i, pixel) in self.pixels.iter().enumerate() {
            bytes.extend(pixel.map(|v| {
                let opacity = self.alpha.as_ref().map_or(1., |a| a[i]);
                let linear = if opacity > 0. {
                    (v / opacity).clamp(0., 1.)
                } else {
                    0.
                };
                let display = if linear <= 0.0031308 {
                    12.92 * linear
                } else {
                    1.055 * linear.powf(1. / 2.4) - 0.055
                };
                (display * 255.).round() as u8
            }));
            if let Some(alpha) = &self.alpha {
                bytes.push((alpha[i] * 255.).round() as u8);
            }
        }
        writer.write_image_data(&bytes)?;
        writer.finish()?;
        Ok(buffer)
    }
}

#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
pub struct Sun {
    /// Trace visibility rays to this light. Disabled by default.
    #[serde(default)]
    shadows: bool,
    /// World direction from the surface towards the distant light.
    direction: [f64; 3],
    /// Linear RGB irradiance on a perpendicular surface.
    irradiance: [f32; 3],
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
pub struct PointLight {
    /// Optional spotlight cone; power retains the isotropic point source normalization.
    #[serde(default)]
    spot: Option<Spot>,
    position: [f64; 3],
    /// Isotropic total radiant power per RGB channel. Scene distances are in meters.
    power: [f32; 3],
    #[serde(default)]
    shadows: bool,
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
struct Spot {
    /// World direction from the lamp into the scene.
    direction: [f64; 3],
    /// Full cone angle in radians.
    angle: f64,
    /// Fractional transition width in cosine space, from zero (hard edge) to one.
    blend: f64,
}
struct Cone {
    axis: [f64; 3],
    cutoff: f64,
    width: f64,
}
enum AngularProfile {
    Isotropic,
    Spot(Cone),
    Lambert {
        normal: [f64; 3],
        spread: Option<(f64, f64)>,
    },
}
impl AngularProfile {
    fn attenuation(&self, to_light: [f64; 3]) -> f64 {
        match self {
            Self::Isotropic => 1.,
            Self::Spot(cone) => cone.attenuation(to_light),
            // A Lambertian emitter distributes total power over pi projected steradians.
            Self::Lambert { normal, spread } => {
                let cosine =
                    (-normal.iter().zip(to_light).map(|(n, d)| n * d).sum::<f64>()).clamp(0., 1.);
                if cosine == 0. {
                    return 0.;
                }
                let gain = spread.map_or(1., |(tangent_limit, normalization)| {
                    let tangent = ((1. - cosine) * (1. + cosine)).sqrt() / cosine;
                    (tangent_limit - tangent).max(0.) * normalization
                });
                4. * cosine * gain
            }
        }
    }
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
pub struct AreaLight {
    /// Full emission spread in radians, greater than zero through pi. Defaults to the full hemisphere.
    #[serde(default)]
    spread: Option<f64>,
    #[serde(default)]
    shape: AreaShape,
    position: [f64; 3],
    /// Full edge vectors in world space. Their cross product points towards the emitting side.
    edge_u: [f64; 3],
    edge_v: [f64; 3],
    /// Total emitted power per RGB channel.
    power: [f32; 3],
    samples_per_axis: usize,
    #[serde(default)]
    shadows: bool,
}
#[derive(Default, Clone, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
enum AreaShape {
    #[default]
    Rectangle,
    Disk,
    Ellipse,
}

// Equal-area concentric map from the unit square centered at zero to the disk of diameter one.
fn disk_sample(u: f64, v: f64) -> (f64, f64) {
    if u == 0. && v == 0. {
        return (0., 0.);
    }
    let (r, angle) = if u.abs() > v.abs() {
        (u, std::f64::consts::FRAC_PI_4 * (v / u))
    } else {
        (
            v,
            std::f64::consts::FRAC_PI_2 - std::f64::consts::FRAC_PI_4 * (u / v),
        )
    };
    let (sin, cos) = angle.sin_cos();
    (r * cos, r * sin)
}
impl AreaLight {
    fn sample_into(
        &self,
        lights: &mut Vec<PointLight>,
        profiles: &mut Vec<AngularProfile>,
    ) -> Result<(), String> {
        let n = self.samples_per_axis;
        if !(1..=128).contains(&n) {
            return Err("area light samples_per_axis must be 1 through 128".into());
        }
        let a = self.edge_u;
        let b = self.edge_v;
        let normal = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let area = normal[0].hypot(normal[1]).hypot(normal[2]);
        if area == 0. || !area.is_finite() {
            return Err("area light needs two independent finite edges".into());
        }
        let axis = normal.map(|v| v / area);
        // Disk uses edge_u as its diameter and edge_v to orient the emitting side.
        let b = if matches!(self.shape, AreaShape::Disk) {
            [
                axis[1] * a[2] - axis[2] * a[1],
                axis[2] * a[0] - axis[0] * a[2],
                axis[0] * a[1] - axis[1] * a[0],
            ]
        } else {
            b
        };
        let angle = self.spread.unwrap_or(std::f64::consts::PI);
        if !(angle > 0. && angle <= std::f64::consts::PI) {
            return Err("area light spread must be in (0, pi]".into());
        }
        let spread = if angle == std::f64::consts::PI {
            None
        } else {
            let half = angle * 0.5;
            let tangent = half.tan();
            // Cycles uses a small-angle expansion to avoid cancellation.
            let normalization = if half > 0.05 {
                1. / (tangent - half)
            } else {
                3. / half.powi(3)
            };
            if !normalization.is_finite() {
                return Err("area spread exceeds numeric precision".into());
            }
            Some((tangent, normalization))
        };
        let power = self.power.map(|p| p / (n * n) as f32);
        for i in 0..n {
            for j in 0..n {
                let u = (i as f64 + 0.5) / n as f64 - 0.5;
                let v = (j as f64 + 0.5) / n as f64 - 0.5;
                let (u, v) = match self.shape {
                    AreaShape::Rectangle => (u, v),
                    AreaShape::Disk | AreaShape::Ellipse => disk_sample(u, v),
                };
                let position = std::array::from_fn(|k| self.position[k] + u * a[k] + v * b[k]);
                if !position.iter().all(|p| p.is_finite()) {
                    return Err("area sample position overflow".into());
                }
                lights.push(PointLight {
                    position,
                    power,
                    spot: None,
                    shadows: self.shadows,
                });
                profiles.push(AngularProfile::Lambert {
                    normal: axis,
                    spread,
                });
            }
        }
        Ok(())
    }
}
impl Spot {
    fn prepare(&self) -> Result<Cone, String> {
        let [x, y, z] = self.direction;
        let length = x.hypot(y).hypot(z);
        if length == 0.
            || !length.is_finite()
            || self.angle <= 0.
            || self.angle > std::f64::consts::PI
            || !(0.0..=1.0).contains(&self.blend)
        {
            return Err("spot requires a nonzero axis, angle in (0,pi], and blend in [0,1]".into());
        }
        let cutoff = (self.angle * 0.5).cos();
        Ok(Cone {
            axis: self.direction.map(|v| v / length),
            cutoff,
            width: (1. - cutoff) * self.blend,
        })
    }
}
impl Cone {
    fn attenuation(&self, to_light: [f64; 3]) -> f64 {
        let axial = -self
            .axis
            .iter()
            .zip(to_light)
            .map(|(a, d)| a * d)
            .sum::<f64>();
        if axial <= self.cutoff {
            return 0.;
        }
        if self.width == 0. {
            return 1.;
        }
        let t = ((axial - self.cutoff) / self.width).min(1.);
        t * t * (3. - 2. * t)
    }
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
struct Environment {
    width: usize,
    height: usize,
    /// Scene-linear RGB, row-major from the north pole.
    pixels: Vec<[f32; 3]>,
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
pub struct World {
    environment: Option<Environment>,
    /// Maximum diffuse ray segments per sample for world and mesh emission.
    #[serde(default = "single_sample")]
    diffuse_bounces: usize,
    /// Constant scene-linear environment radiance, also visible to the camera.
    radiance: [f32; 3],
    /// Cosine-weighted hemisphere samples along each grid axis.
    samples_per_axis: usize,
}
impl World {
    fn sample(&self, [x, y, z]: [f64; 3]) -> [f32; 3] {
        let Some(map) = &self.environment else {
            return self.radiance;
        };
        let u = 0.5 - y.atan2(x) / std::f64::consts::TAU;
        let v = x.hypot(y).atan2(z) / std::f64::consts::PI;
        let col = u * map.width as f64 - 0.5;
        let row = (v * map.height as f64 - 0.5).clamp(0., (map.height - 1) as f64);
        let left = (col.floor() as isize).rem_euclid(map.width as isize) as usize;
        let right = (left + 1) % map.width;
        let blend = (col - col.floor()) as f32;
        let top = row.floor() as usize;
        let bottom = (top + 1).min(map.height - 1);
        std::array::from_fn(|k| {
            let line = |r: usize| {
                map.pixels[r * map.width + left][k] * (1. - blend)
                    + map.pixels[r * map.width + right][k] * blend
            };
            let t = row.fract() as f32;
            self.radiance[k] * (line(top) * (1. - t) + line(bottom) * t)
        })
    }
    fn hemisphere(&self) -> Result<Vec<[f64; 3]>, String> {
        if let Some(map) = &self.environment
            && (map.pixels.is_empty()
                || map.width.checked_mul(map.height) != Some(map.pixels.len())
                || map
                    .pixels
                    .iter()
                    .flatten()
                    .any(|x| !x.is_finite() || *x < 0.))
        {
            return Err("invalid world environment dimensions or radiance".into());
        }
        let n = self.samples_per_axis;
        if self.diffuse_bounces > 64 {
            return Err("diffuse_bounces must be at most 64".into());
        }
        if !(1..=128).contains(&n) || self.radiance.iter().any(|v| *v < 0.) {
            return Err(
                "world requires nonnegative radiance and 1 through 128 samples per axis".into(),
            );
        }
        let mut directions = Vec::with_capacity(n * n);
        for i in 0..n {
            for j in 0..n {
                let (x, y) = disk_sample(
                    (i as f64 + 0.5) / n as f64 - 0.5,
                    (j as f64 + 0.5) / n as f64 - 0.5,
                );
                let (x, y) = (2. * x, 2. * y);
                directions.push([x, y, (1. - x * x - y * y).max(0.).sqrt()]);
            }
        }
        Ok(directions)
    }
}
#[derive(Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub struct TransformKey {
    frame: f64,
    value: [f64; 3],
    #[serde(default)]
    interpolation: Interpolation,
    /// Per-axis [frame, value] incoming Bezier control points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    handle_left: Option<[[f64; 2]; 3]>,
    /// Per-axis [frame, value] outgoing Bezier control points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    handle_right: Option<[[f64; 2]; 3]>,
}
impl TransformKey {
    pub(crate) fn from_blend_point(coords: &[f32], mode: u8) -> Result<Self, String> {
        let [lx, ly, _, x, y, _, rx, ry, _] = *coords else {
            return Err("invalid Bezier triple".into());
        };
        Ok(Self {
            frame: x.into(),
            value: [y.into(); 3],
            handle_left: Some([[lx.into(), ly.into()]; 3]),
            handle_right: Some([[rx.into(), ry.into()]; 3]),
            interpolation: match mode {
                0 => Interpolation::Constant,
                1 => Interpolation::Linear,
                2 => Interpolation::Bezier,
                _ => return Err("unsupported Blender key interpolation".into()),
            },
        })
    }

    pub(crate) fn scalar_component(self, factor: f64) -> ScalarKey {
        let handle = |points: [[f64; 2]; 3]| [points[0][0], points[0][1] * factor];
        ScalarKey {
            frame: self.frame,
            value: self.value[0] * factor,
            interpolation: self.interpolation,
            handle_left: self.handle_left.map(handle),
            handle_right: self.handle_right.map(handle),
        }
    }

    pub(crate) fn constant(value: [f64; 3]) -> Self {
        Self {
            frame: 0.,
            value,
            interpolation: Interpolation::Constant,
            handle_left: None,
            handle_right: None,
        }
    }
}
#[derive(Default, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Interpolation {
    Bezier,
    Constant,
    #[default]
    Linear,
}

#[derive(Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
pub(crate) struct ScalarKey {
    frame: f64,
    value: f64,
    #[serde(default)]
    interpolation: Interpolation,
    /// Incoming [frame, value] Bezier control point.
    handle_left: Option<[f64; 2]>,
    /// Outgoing [frame, value] Bezier control point.
    handle_right: Option<[f64; 2]>,
}

impl From<ScalarKey> for TransformKey {
    fn from(key: ScalarKey) -> Self {
        Self {
            frame: key.frame,
            value: [key.value; 3],
            interpolation: key.interpolation,
            handle_left: key.handle_left.map(|h| [h; 3]),
            handle_right: key.handle_right.map(|h| [h; 3]),
        }
    }
}

fn sample_scalar_keys(keys: Vec<ScalarKey>, frame: f64, base: f64) -> Result<f64, String> {
    let mut keys: Vec<_> = keys.into_iter().map(TransformKey::from).collect();
    prepare_keys(&mut keys)?;
    Ok(sample_keys(&keys, frame, [base; 3])?[0])
}

#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
struct OrderedEulerTrack {
    order: i16,
    base: [f64; 3],
    delta: [f64; 3],
    axes: [Vec<ScalarKey>; 3],
    delta_axes: [Vec<ScalarKey>; 3],
}
impl OrderedEulerTrack {
    fn sample(self, frame: f64) -> Result<[f64; 3], String> {
        if !(1..=6).contains(&self.order) {
            return Err("invalid Blender Euler order".into());
        }
        let rotation =
            |mut angles: [f64; 3], curves: [Vec<ScalarKey>; 3]| -> Result<glam::DQuat, String> {
                for (axis, keys) in curves.into_iter().enumerate() {
                    angles[axis] = sample_scalar_keys(keys, frame, angles[axis])?;
                }
                Ok(crate::blend_mesh::ordered_rotation(self.order, angles))
            };
        Ok(crate::blend_mesh::xyz_angles(
            rotation(self.delta, self.delta_axes)? * rotation(self.base, self.axes)?,
        ))
    }
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
struct CameraRotationComponents {
    base: [f64; 4],
    axes: [Vec<ScalarKey>; 4],
}
impl CameraRotationComponents {
    fn sample(mut self, frame: f64) -> Result<[f64; 4], String> {
        for (axis, keys) in self.axes.into_iter().enumerate() {
            self.base[axis] = sample_scalar_keys(keys, frame, self.base[axis])?;
        }
        Ok(self.base)
    }
}
fn sample_camera_quaternions(
    [base, delta]: [CameraRotationComponents; 2],
    frame: f64,
) -> Result<glam::DQuat, String> {
    Ok(crate::normalized_quaternion(delta.sample(frame)?)
        * crate::normalized_quaternion(base.sample(frame)?))
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
struct ParentTranslation {
    base: [f64; 3],
    axes: [Vec<ScalarKey>; 3],
    basis: [f64; 9],
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
struct CameraAncestor {
    space: [f64; 16],
    inverse: [f64; 16],
    local: [[f64; 3]; 3],
    axes: [Vec<ScalarKey>; 3],
    scales: [Vec<ScalarKey>; 3],
    rotation: Option<OrderedEulerTrack>,
    axis_angle: Option<(CameraRotationComponents, [f64; 4])>,
    quaternions: Option<[CameraRotationComponents; 2]>,
}
impl CameraAncestor {
    fn world_delta(self, frame: f64) -> Result<glam::DMat4, String> {
        let [mut position, rotation, mut scale] = self.local;
        for (axis, keys) in self.axes.into_iter().enumerate() {
            position[axis] = sample_scalar_keys(keys, frame, position[axis])?;
        }
        for (axis, keys) in self.scales.into_iter().enumerate() {
            scale[axis] = sample_scalar_keys(keys, frame, scale[axis])?;
        }
        let orientation = if let Some((track, delta)) = self.axis_angle {
            crate::axis_angle_quat(delta) * crate::axis_angle_quat(track.sample(frame)?)
        } else if let Some(pair) = self.quaternions {
            sample_camera_quaternions(pair, frame)?
        } else {
            let angles = match self.rotation {
                Some(track) => track.sample(frame)?,
                None => rotation,
            };
            crate::blend_mesh::ordered_rotation(1, angles)
        };
        let local = glam::DMat4::from_scale_rotation_translation(
            scale.into(),
            orientation,
            position.into(),
        );
        Ok(glam::DMat4::from_cols_array(&self.space)
            * local
            * glam::DMat4::from_cols_array(&self.inverse))
    }
}
#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
struct CameraParentTransform {
    #[serde(default)]
    ancestors: Vec<CameraAncestor>,
    #[serde(default)]
    translations: Vec<ParentTranslation>,
    matrix: [f64; 16],
    position: [f64; 3],
    rotation: [f64; 3],
    scale: [f64; 3],
}
#[derive(Default, Clone, serde::Deserialize, schemars::JsonSchema)]
struct CameraAnimation {
    #[serde(default)]
    parent_transform: Option<CameraParentTransform>,
    #[serde(default)]
    quaternions: Option<[CameraRotationComponents; 2]>,
    #[serde(default)]
    axis_angle: Option<(CameraRotationComponents, [f64; 4])>,
    #[serde(default)]
    ordered_euler: Option<OrderedEulerTrack>,
    /// Independent X, Y and Z location curves in world space.
    #[serde(default)]
    position_axes: [Vec<ScalarKey>; 3],
    /// Physical lens focal length in millimeters at each keyframe.
    #[serde(default)]
    focal_length_mm: Vec<ScalarKey>,
    #[serde(default)]
    shift_x: Vec<ScalarKey>,
    #[serde(default)]
    shift_y: Vec<ScalarKey>,
    /// Horizontal orthographic span in world units at each keyframe.
    #[serde(default)]
    span: Vec<ScalarKey>,
    /// Scene frame, including fractional subframes.
    #[serde(default)]
    frame: f64,
    #[serde(default)]
    position: Vec<TransformKey>,
    /// XYZ Euler angles in radians, interpolated per component.
    #[serde(default)]
    rotation_euler: Vec<TransformKey>,
}
pub fn prepare_keys(keys: &mut [TransformKey]) -> Result<(), String> {
    keys.sort_by(|a, b| a.frame.total_cmp(&b.frame));
    if keys.windows(2).any(|pair| pair[0].frame == pair[1].frame) {
        return Err("duplicate keyframe".into());
    }
    for pair in keys.windows(2) {
        let [left, right] = [&pair[0], &pair[1]];
        if matches!(left.interpolation, Interpolation::Bezier) {
            let outgoing = left
                .handle_right
                .ok_or("Bezier segment requires outgoing handles")?;
            let incoming = right
                .handle_left
                .ok_or("Bezier segment requires incoming handles")?;
            if outgoing.iter().any(|h| h[0] < left.frame)
                || incoming.iter().any(|h| h[0] > right.frame)
            {
                return Err("Bezier handles must point toward the segment".into());
            }
        }
    }
    Ok(())
}

fn cubic(points: [f64; 4], t: f64) -> f64 {
    let mix = |a: f64, b: f64| (1. - t) * a + t * b;
    let [a, b, c, d] = points;
    let middle = mix(b, c);
    mix(mix(mix(a, b), middle), mix(middle, mix(c, d)))
}
fn bezier_handle(key: [f64; 2], handle: [f64; 2], span: f64) -> [f64; 2] {
    let width = (handle[0] - key[0]).abs();
    if width <= span {
        return handle;
    }
    let t = span / width;
    std::array::from_fn(|i| (1. - t) * key[i] + t * handle[i])
}

pub fn sample_keys(keys: &[TransformKey], frame: f64, base: [f64; 3]) -> Result<[f64; 3], String> {
    let Some(first) = keys.first() else {
        return Ok(base);
    };
    let end = keys.partition_point(|k| k.frame <= frame);
    if end == 0 {
        return Ok(first.value);
    }
    let left = &keys[end - 1];
    let Some(right) = keys.get(end) else {
        return Ok(left.value);
    };
    if matches!(left.interpolation, Interpolation::Constant) || left.frame == frame {
        return Ok(left.value);
    }
    if matches!(left.interpolation, Interpolation::Bezier) {
        let outgoing = left.handle_right.ok_or("missing outgoing handles")?;
        let incoming = right.handle_left.ok_or("missing incoming handles")?;
        let span = right.frame - left.frame;
        return Ok(std::array::from_fn(|k| {
            let a = bezier_handle([left.frame, left.value[k]], outgoing[k], span);
            let b = bezier_handle([right.frame, right.value[k]], incoming[k], span);
            let times = [left.frame, a[0], b[0], right.frame];
            let (mut lo, mut hi) = (0., 1.);
            for _ in 0..54 {
                let t = (lo + hi) * 0.5;
                let x = cubic(times, t);
                if x == frame {
                    lo = t;
                    hi = t;
                    break;
                }
                if x < frame {
                    lo = t;
                } else {
                    hi = t;
                }
            }
            cubic([left.value[k], a[1], b[1], right.value[k]], (lo + hi) * 0.5)
        }));
    }
    let t = (frame - left.frame) / (right.frame - left.frame);
    Ok(std::array::from_fn(|k| {
        (1. - t) * left.value[k] + t * right.value[k]
    }))
}

#[derive(Clone, Copy, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum SensorFit {
    #[default]
    Auto,
    Horizontal,
    Vertical,
}

#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Lens {
    focal_length_mm: f64,
    #[serde(default = "sensor_width")]
    sensor_width_mm: f64,
    #[serde(default = "sensor_height")]
    sensor_height_mm: f64,
    #[serde(default)]
    sensor_fit: SensorFit,
}

fn square_pixels() -> [f64; 2] {
    [1., 1.]
}
fn sensor_width() -> f64 {
    36.
}
fn sensor_height() -> f64 {
    24.
}

#[derive(Clone, Copy, Default, serde::Deserialize, schemars::JsonSchema)]
enum Engine {
    #[default]
    #[serde(rename = "CYCLES")]
    Cycles,
    #[serde(rename = "BLENDER_EEVEE", alias = "BLENDER_EEVEE_NEXT")]
    Eevee,
}

#[derive(Clone, serde::Deserialize, schemars::JsonSchema)]
pub struct Camera {
    /// Optional ray-traced studio lighting and per-object finishes. Replaces scene shaders, lights and world.
    #[serde(default)]
    studio: Option<crate::studio::Studio>,
    /// Blender engine identifier. Currently selects Diffuse BSDF roughness behavior.
    #[serde(default)]
    engine: Engine,
    #[serde(default)]
    animation: Option<CameraAnimation>,
    #[serde(default)]
    pub world: Option<World>,
    #[serde(default)]
    pub area_lights: Vec<AreaLight>,
    #[serde(default)]
    pub point_lights: Vec<PointLight>,
    /// Directional lights for Lambertian surfaces.
    #[serde(default)]
    pub suns: Vec<Sun>,
    /// Regular subpixel samples per axis. Transparent linear RGB is premultiplied; PNG uses straight alpha.
    #[serde(default = "single_sample")]
    pub samples_per_axis: usize,
    pub width: usize,
    pub height: usize,
    /// Relative pixel width and height. Defaults to square pixels.
    #[serde(default = "square_pixels")]
    pub pixel_aspect: [f64; 2],
    /// Shift the view right/up in units of the fitted frame dimension.
    #[serde(default)]
    pub shift_x: f64,
    #[serde(default)]
    pub shift_y: f64,
    /// Camera position in world coordinates.
    pub position: [f64; 3],
    /// Local-to-world XYZ Euler angles in radians. Local -Z looks forward and +Y is up.
    #[serde(default)]
    pub rotation_euler: [f64; 3],
    /// Distances along the view axis. Default near distance is 0 for orthographic and 0.01 for perspective. The far limit is optional.
    #[serde(default)]
    pub clip_start: f64,
    #[serde(default)]
    pub clip_end: Option<f64>,
    /// Horizontal span in world units.
    pub span: Option<f64>,
    /// Horizontal perspective field of view in radians. Specify this instead of span.
    pub horizontal_fov: Option<f64>,
    /// Physical perspective camera with Blender sensor fit.
    pub lens: Option<Lens>,
    #[serde(default)]
    pub background: [f32; 3],
    /// Return transparent black for camera rays that miss all surfaces.
    #[serde(default)]
    pub film_transparent: bool,
}
impl Camera {
    pub fn at_frame(&self, frame: i32) -> Self {
        let mut camera = self.clone();
        camera.animation.get_or_insert_with(Default::default).frame = f64::from(frame);
        camera
    }
}
pub fn euler_axes(rotation_euler: [f64; 3]) -> [[f64; 3]; 3] {
    let [(sx, cx), (sy, cy), (sz, cz)] = rotation_euler.map(f64::sin_cos);
    // Columns of Rz * Ry * Rx are the rotated local axes.
    [
        [cz * cy, sz * cy, -sy],
        [cz * sy * sx - sz * cx, sz * sy * sx + cz * cx, cy * sx],
        [cz * sy * cx + sz * sx, sz * sy * cx - cz * sx, cy * cx],
    ]
}
fn single_sample() -> usize {
    1
}

struct ShadowFace<'a> {
    layers: &'a [RoughLayer],
    albedo: [f32; 3],
    emitted: [f32; 3],
    indices: &'a [usize],
    vertices: &'a [[f64; 3]],
    normal: [f64; 3],
    u: usize,
    v: usize,
}
type RoughLayer = ([f32; 3], f32, f32);

// Energy-preserving Oren-Nayar, as evaluated by Cycles. Return the departure
// from Lambert albedo so smooth and rough lobes can share the lighting loop.
fn diffuse_response(
    albedo: [f32; 3],
    layers: &[RoughLayer],
    n: [f64; 3],
    view: [f64; 3],
    light: [f64; 3],
) -> [f32; 3] {
    use std::f32::consts::{FRAC_PI_2, PI};
    if layers.is_empty() {
        return albedo;
    }
    let dot = |a: [f64; 3], b: [f64; 3]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>() as f32;
    let nv = dot(n, view).clamp(0., 1.);
    let nl = dot(n, light).clamp(0., 1.);
    let g = |c: f32| {
        if c < 1e-6 {
            return FRAC_PI_2 - 2. / 3. - c;
        }
        let s = (1. - c * c).max(0.).sqrt();
        s * (c.acos() - 2. / 3. - s * c) + (2. / 3.) * (s / c) * (1. - s * s * s)
    };
    let mut t = dot(view, light) - nl * nv;
    if t > 0. {
        t /= nl.max(nv) + f32::MIN_POSITIVE;
    }
    let mut correction = [0.; 3];
    for &(color, r, weight) in layers {
        let a = 1. / (PI + r * (FRAC_PI_2 - 2. / 3.));
        let b = r * a;
        let avg = a * PI + ((2. * PI - 5.6) / 3.) * b;
        for k in 0..3 {
            let c = color[k].clamp(0., 1.);
            let multi = if avg < 1. {
                c * c * avg / (1. - avg) / (1. - c * (1. - avg))
                    * (1. - (a * PI + b * g(nv)))
                    * (1. - (a * PI + b * g(nl)))
            } else {
                0.
            };
            correction[k] += weight * color[k] * ((a + b * t) * PI + multi - 1.);
        }
    }
    std::array::from_fn(|k| albedo[k] + correction[k])
}
fn diffuse_direction(n: [f64; 3], u: f64, v: f64, h: f64) -> [f64; 3] {
    let [x, y, z] = n;
    let tangent = if z.abs() < 0.9 {
        [-y, x, 0.]
    } else {
        [z, 0., -x]
    };
    let length = tangent[0].hypot(tangent[1]).hypot(tangent[2]);
    let [a, b, c] = tangent.map(|t| t / length);
    let bitangent = [y * c - z * b, z * a - x * c, x * b - y * a];
    std::array::from_fn(|k| [a, b, c][k] * u + bitangent[k] * v + n[k] * h)
}
fn uniform(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *seed;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}
struct Lighting<'a> {
    faces: &'a [ShadowFace<'a>],
    suns: &'a [Sun],
    points: &'a [PointLight],
    profiles: &'a [AngularProfile],
}
impl PointLight {
    fn incident(
        &self,
        profile: &AngularProfile,
        origin: [f64; 3],
    ) -> Option<([f64; 3], f64, [f64; 3])> {
        let d: [f64; 3] = std::array::from_fn(|k| self.position[k] - origin[k]);
        let r = d[0].hypot(d[1]).hypot(d[2]);
        if r == 0. {
            return None;
        }
        let dir = d.map(|v| v / r);
        let factor = profile.attenuation(dir) / (4. * std::f64::consts::PI * r * r);
        Some((dir, r, self.power.map(|p| f64::from(p) * factor)))
    }
}
impl World {
    fn incoming(
        &self,
        lighting: &Lighting,
        previous_face: &[usize],
        mut origin: [f64; 3],
        mut direction: [f64; 3],
        mut seed: u64,
    ) -> [f32; 3] {
        let mut previous = previous_face.as_ptr();
        let mut result = [0.; 3];
        let mut weight = [1.; 3];
        for bounce in 0..self.diffuse_bounces {
            let mut nearest = f64::INFINITY;
            let mut hit = None;
            for f in lighting.faces {
                if !std::ptr::eq(previous, f.indices.as_ptr())
                    && let Some(t) = f.hit(origin, direction, nearest)
                {
                    nearest = t;
                    hit = Some(f);
                }
            }
            let light = hit.map_or_else(|| self.sample(direction), |f| f.emitted);
            for k in 0..3 {
                result[k] += weight[k] * light[k];
            }
            let Some(f) = hit else { break };
            if f.albedo == [0.; 3] {
                break;
            }
            origin = std::array::from_fn(|k| origin[k] + nearest * direction[k]);
            let n = f.normal;
            let mut len = n[0].hypot(n[1]).hypot(n[2]);
            if n.iter().zip(direction).map(|(v, d)| v * d).sum::<f64>() > 0. {
                len = -len
            }
            let normal = n.map(|v| v / len);
            let view = direction.map(|v| -v);
            let mut accumulate =
                |dir: [f64; 3], limit: f64, irradiance: [f64; 3], shadows: bool| {
                    let cosine = normal
                        .iter()
                        .zip(dir)
                        .map(|(v, d)| v * d)
                        .sum::<f64>()
                        .clamp(0., 1.);
                    if cosine == 0.
                        || (shadows
                            && lighting.faces.iter().any(|b| {
                                !std::ptr::eq(b.indices, f.indices)
                                    && b.hit(origin, dir, limit).is_some()
                            }))
                    {
                        return;
                    }
                    let response = diffuse_response(f.albedo, f.layers, normal, view, dir);
                    for k in 0..3 {
                        result[k] += (f64::from(weight[k] * response[k]) * irradiance[k] * cosine
                            / std::f64::consts::PI) as f32;
                    }
                };
            for sun in lighting.suns {
                accumulate(
                    sun.direction,
                    f64::INFINITY,
                    sun.irradiance.map(f64::from),
                    sun.shadows,
                );
            }
            for (p, profile) in lighting.points.iter().zip(lighting.profiles) {
                if let Some((dir, r, irradiance)) = p.incident(profile, origin) {
                    accumulate(dir, r, irradiance, p.shadows);
                }
            }
            if bounce + 1 == self.diffuse_bounces {
                break;
            }
            let (u, v) = disk_sample(uniform(&mut seed) - 0.5, uniform(&mut seed) - 0.5);
            let (u, v) = (2. * u, 2. * v);
            direction = diffuse_direction(
                n.map(|v| v / len),
                u,
                v,
                (1. - u * u - v * v).max(0.).sqrt(),
            );
            let response = diffuse_response(f.albedo, f.layers, normal, view, direction);
            for k in 0..3 {
                weight[k] *= response[k];
            }
            previous = f.indices.as_ptr();
        }
        result
    }
}
impl ShadowFace<'_> {
    fn hit(&self, origin: [f64; 3], direction: [f64; 3], limit: f64) -> Option<f64> {
        let dot = self
            .normal
            .iter()
            .zip(direction)
            .map(|(n, d)| n * d)
            .sum::<f64>();
        if dot == 0. {
            return None;
        }
        let anchor = self.vertices[self.indices[0]];
        let t = (0..3)
            .map(|k| self.normal[k] * (anchor[k] - origin[k]))
            .sum::<f64>()
            / dot;
        if t <= 0. || t >= limit {
            return None;
        }
        let (u, v) = (self.u, self.v);
        let x = origin[u] + t * direction[u];
        let y = origin[v] + t * direction[v];
        let mut inside = false;
        for (&i, &j) in self.indices.iter().zip(self.indices.iter().cycle().skip(1)) {
            let a = self.vertices[i];
            let b = self.vertices[j];
            if (a[v] > y) != (b[v] > y) && x < a[u] + (y - a[v]) / (b[v] - a[v]) * (b[u] - a[u]) {
                inside = !inside;
            }
        }
        inside.then_some(t)
    }
}

pub(crate) fn face_normal(vertices: &[[f64; 3]], indices: &[usize]) -> [f64; 3] {
    let mut normal = [0.; 3];
    for (&i, &j) in indices.iter().zip(indices.iter().cycle().skip(1)) {
        let a = vertices[i];
        let b = vertices[j];
        for (k, n) in normal.iter_mut().enumerate() {
            let u = (k + 1) % 3;
            let v = (k + 2) % 3;
            *n += (a[u] - b[u]) * (a[v] + b[v]);
        }
    }
    normal
}

/// Planar rings can share a single depth plane. Warped faces need individual
/// loop triangles both for raster depth and secondary-ray intersections.
fn tessellate_warped_faces(mesh: &mut std::borrow::Cow<'_, crate::Mesh>) {
    let mut splits = Vec::new();
    for (index, face) in mesh.faces.iter().enumerate().filter(|(_, f)| f.len() >= 4) {
        let point = |i: usize| glam::DVec3::from_array(mesh.vertices[i]);
        let origin = point(face[0]);
        let normal = glam::DVec3::from_array(face_normal(&mesh.vertices, face));
        if !face.iter().any(|&v| {
            let delta = point(v) - origin;
            normal.dot(delta).abs() > 32. * f64::EPSILON * normal.length() * delta.length()
        }) {
            continue;
        }
        let triangles = if let &[a, b, c, d] = face.as_slice() {
            let ac = point(c) - origin;
            if (point(b) - origin)
                .cross(ac)
                .dot((point(d) - origin).cross(ac))
                > 0.
            {
                vec![[a, b, d], [b, c, d]]
            } else {
                vec![[a, b, c], [a, c, d]]
            }
        } else {
            crate::polygon::loop_triangles(&mesh.vertices, face, normal)
        };
        splits.push((index, triangles));
    }
    if !splits.is_empty() {
        let mesh = mesh.to_mut();
        for (index, triangles) in splits {
            mesh.faces[index] = triangles[0].to_vec();
            mesh.faces.extend(triangles[1..].iter().map(|t| t.to_vec()));
        }
    }
}

fn clip_near(polygon: &[[f64; 3]], near: f64) -> Vec<[f64; 3]> {
    let mut clipped = Vec::new();
    for (&a, &b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        let inside = a[2] <= -near;
        if inside {
            clipped.push(a);
        }
        if inside != (b[2] <= -near) {
            let t = (-near - a[2]) / (b[2] - a[2]);
            clipped.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), -near]);
        }
    }
    clipped
}

pub fn emission(scene: &Scene, trees: &mut Trees, camera: Camera) -> Result<Frame, String> {
    let Camera {
        studio,
        engine,
        width,
        height,
        mut position,
        mut rotation_euler,
        animation,
        mut shift_x,
        mut shift_y,
        pixel_aspect,
        clip_start,
        clip_end,
        mut span,
        horizontal_fov,
        mut lens,
        background,
        mut suns,
        mut point_lights,
        area_lights,
        world,
        film_transparent,
        samples_per_axis,
    } = camera;
    let frame = animation.as_ref().map_or(0., |a| a.frame);
    if let Some(mut animation) = animation {
        if !animation.focal_length_mm.is_empty() {
            let lens = lens
                .as_mut()
                .ok_or("focal length animation requires a physical lens")?;
            if animation.focal_length_mm.iter().any(|k| k.value <= 0.) {
                return Err("focal length keys must be positive".into());
            }
            lens.focal_length_mm =
                sample_scalar_keys(animation.focal_length_mm, frame, lens.focal_length_mm)?;
        }
        if !animation.span.is_empty() {
            let width = span
                .as_mut()
                .ok_or("span animation requires an orthographic camera")?;
            if animation.span.iter().any(|k| k.value <= 0.) {
                return Err("orthographic span keys must be positive".into());
            }
            *width = sample_scalar_keys(animation.span, frame, *width)?;
        }
        shift_x = sample_scalar_keys(animation.shift_x, frame, shift_x)?;
        shift_y = sample_scalar_keys(animation.shift_y, frame, shift_y)?;
        if let Some(parent) = &animation.parent_transform {
            position = parent.position;
            rotation_euler = parent.rotation;
        }
        prepare_keys(&mut animation.position)?;

        prepare_keys(&mut animation.rotation_euler)?;
        position = sample_keys(&animation.position, animation.frame, position)?;
        for (axis, keys) in animation.position_axes.into_iter().enumerate() {
            position[axis] = sample_scalar_keys(keys, frame, position[axis])?;
        }
        rotation_euler = sample_keys(&animation.rotation_euler, animation.frame, rotation_euler)?;
        if let Some((track, delta)) = animation.axis_angle {
            rotation_euler = crate::blend_mesh::xyz_angles(
                crate::axis_angle_quat(delta) * crate::axis_angle_quat(track.sample(frame)?),
            );
        }
        if let Some(pair) = animation.quaternions {
            rotation_euler = crate::blend_mesh::xyz_angles(sample_camera_quaternions(pair, frame)?);
        }
        if let Some(track) = animation.ordered_euler {
            rotation_euler = track.sample(frame)?;
        }
        if let Some(parent) = animation.parent_transform {
            let local = glam::DMat4::from_scale_rotation_translation(
                parent.scale.into(),
                crate::blend_mesh::ordered_rotation(1, rotation_euler),
                position.into(),
            );
            let mut world = glam::DMat4::from_cols_array(&parent.matrix) * local;
            for ancestor in parent.ancestors {
                world = ancestor.world_delta(frame)? * world;
            }
            [position, rotation_euler] = crate::blend_mesh::camera_world_pose(world)?;
            for track in parent.translations {
                let mut delta = [0.; 3];
                for (axis, keys) in track.axes.into_iter().enumerate() {
                    delta[axis] =
                        sample_scalar_keys(keys, frame, track.base[axis])? - track.base[axis];
                }
                position = (glam::DVec3::from_array(position)
                    + glam::DMat3::from_cols_array(&track.basis) * glam::DVec3::from_array(delta))
                .to_array();
            }
        }
    }
    let hemisphere = world
        .as_ref()
        .map(World::hemisphere)
        .transpose()?
        .unwrap_or_default();
    let background = world.as_ref().map_or(background, |w| w.radiance);
    let mut profiles = point_lights
        .iter()
        .map(|light| match &light.spot {
            Some(spot) => spot.prepare().map(AngularProfile::Spot),
            None => Ok(AngularProfile::Isotropic),
        })
        .collect::<Result<Vec<_>, _>>()?;
    for area in area_lights {
        area.sample_into(&mut point_lights, &mut profiles)?;
    }
    if point_lights
        .iter()
        .any(|light| light.power.iter().any(|p| *p < 0.))
    {
        return Err("point light power must be nonnegative".into());
    }
    for sun in &mut suns {
        let [x, y, z] = sun.direction;
        let norm = x.hypot(y).hypot(z);
        if norm == 0. || !norm.is_finite() || sun.irradiance.iter().any(|v| *v < 0.) {
            return Err("invalid directional light".into());
        }
        sun.direction = sun.direction.map(|v| v / norm);
    }
    if samples_per_axis == 0 {
        return Err("samples_per_axis must be positive".into());
    }
    let width = width
        .checked_mul(samples_per_axis)
        .ok_or("sample width overflow")?;
    let height = height
        .checked_mul(samples_per_axis)
        .ok_or("sample height overflow")?;
    let far = clip_end.unwrap_or(f64::INFINITY);
    if clip_start < 0. || far <= clip_start {
        return Err("expected 0 <= clip_start < clip_end".into());
    }
    let axes = euler_axes(rotation_euler);
    let limit = if studio.is_some() {
        16_777_216
    } else {
        8_294_400
    };
    let count = width
        .checked_mul(height)
        .filter(|n| (1..=limit).contains(n))
        .ok_or_else(|| format!("expected 1 to {limit} subpixel samples per frame"))?;
    if !pixel_aspect.iter().all(|v| v.is_finite() && *v > 0.) {
        return Err("pixel aspect components must be positive and finite".into());
    }
    let aspect = pixel_aspect[0] / pixel_aspect[1];
    let frame_height = height as f64 / aspect;
    let perspective = span.is_none();

    let (scale, fit_pixels) = match (span, horizontal_fov, lens) {
        (Some(s), None, None) if s > 0. => (width as f64 / s, width as f64),
        (None, Some(f), None) if f > 0. && f < std::f64::consts::PI => {
            (0.5 * width as f64 / (0.5 * f).tan(), width as f64)
        }
        (None, None, Some(lens)) => {
            if ![
                lens.focal_length_mm,
                lens.sensor_width_mm,
                lens.sensor_height_mm,
            ]
            .iter()
            .all(|v| v.is_finite() && *v > 0.)
            {
                return Err("lens and sensor dimensions must be positive and finite".into());
            }
            let (fit_pixels, sensor) = match lens.sensor_fit {
                SensorFit::Horizontal => (width as f64, lens.sensor_width_mm),
                SensorFit::Vertical => (frame_height, lens.sensor_height_mm),
                SensorFit::Auto => ((width as f64).max(frame_height), lens.sensor_width_mm),
            };
            (fit_pixels * (lens.focal_length_mm / sensor), fit_pixels)
        }
        _ => {
            return Err(
                "specify exactly one valid projection: span, horizontal_fov or lens".into(),
            );
        }
    };
    let scale_y = scale * aspect;
    if !scale.is_finite() || scale <= 0. || !scale_y.is_finite() || scale_y <= 0. {
        return Err("projection scale out of range".into());
    }
    let center_x = width as f64 * 0.5 - fit_pixels * shift_x;
    let center_y = height as f64 * 0.5 + fit_pixels * aspect * shift_y;
    if !center_x.is_finite() || !center_y.is_finite() {
        return Err("camera shift exceeds projection range".into());
    }
    let near = if perspective && clip_start == 0. {
        0.01
    } else {
        clip_start
    };
    if far <= near {
        return Err("far plane must exceed effective near plane".into());
    }
    if let Some(studio) = studio {
        return studio.render(
            scene,
            frame,
            crate::studio::View {
                width,
                height,
                samples: samples_per_axis,
                position,
                axes,
                scale: [scale, scale_y],
                center: [center_x, center_y],
                clip: [near, far],
                perspective,
                background,
                aspect: pixel_aspect,
                transparent: film_transparent,
            },
        );
    }
    let mut pixels = vec![
        if film_transparent {
            [0.; 3]
        } else {
            background
        };
        count
    ];
    if !film_transparent
        && let Some(world) = &world
        && world.environment.is_some()
    {
        if perspective {
            for (index, pixel) in pixels.iter_mut().enumerate() {
                let x = ((index % width) as f64 + 0.5 - center_x) / scale;
                let y = (center_y - (index / width) as f64 - 0.5) / scale_y;
                *pixel = world.sample(std::array::from_fn(|k| {
                    x * axes[0][k] + y * axes[1][k] - axes[2][k]
                }));
            }
        } else {
            pixels.fill(world.sample(axes[2].map(|v| -v)));
        }
    }
    let mut depth = vec![f64::NEG_INFINITY; count];
    // Current surface nodes have object-independent inputs. Scope sharing to this frame
    // so editing a graph takes effect on the next render.
    let mut shared = std::collections::BTreeMap::<_, ([f32; 3], [f32; 3], Vec<RoughLayer>)>::new();
    let mut materials = Vec::with_capacity(scene.len());
    let mut evaluated = scene
        .values()
        .map(|mesh| mesh.at_frame(frame, true))
        .collect::<Result<Vec<_>, _>>()?;
    for mesh in &mut evaluated {
        tessellate_warped_faces(mesh);
    }
    for mesh in evaluated.iter().map(|m| m.as_ref()) {
        let (emitted, albedo, layers) = if let Some(binding) = &mesh.material {
            let key = (binding.tree.as_str(), binding.node.as_str());
            match shared.entry(key) {
                std::collections::btree_map::Entry::Occupied(entry) => entry.get().clone(),
                std::collections::btree_map::Entry::Vacant(entry) => {
                    let closure = trees.execute(Command::Evaluate {
                        name: binding.tree.clone(),
                        node: binding.node.clone(),
                        output: Some(Output::Surface),
                    })?;
                    #[derive(serde::Deserialize)]
                    struct Surface {
                        radiance: [f32; 3],
                        #[serde(default)]
                        diffuse: [f32; 3],
                        #[serde(default)]
                        rough_layers: Vec<RoughLayer>,
                    }
                    let surface: Option<Surface> = serde_json::from_value(closure)
                        .map_err(|_| "unsupported surface closure")?;
                    entry
                        .insert(surface.map_or(([0.; 3], [0.; 3], Vec::new()), |s| {
                            let layers = match engine {
                                Engine::Cycles => s.rough_layers,
                                Engine::Eevee => Vec::new(),
                            };
                            (s.radiance, s.diffuse, layers)
                        }))
                        .clone()
                }
            }
        } else {
            ([0.; 3], [0.; 3], Vec::new())
        };
        materials.push((mesh, emitted, albedo, layers));
    }
    let mut blockers = Vec::new();
    if world.is_some() || suns.iter().any(|s| s.shadows) || point_lights.iter().any(|p| p.shadows) {
        for &(mesh, emitted, albedo, ref layers) in &materials {
            for face in &mesh.faces {
                let normal = face_normal(&mesh.vertices, face);
                let k = (0..3)
                    .max_by(|&a, &b| normal[a].abs().total_cmp(&normal[b].abs()))
                    .unwrap();
                if normal[k] != 0. {
                    blockers.push(ShadowFace {
                        layers,
                        albedo,
                        emitted,
                        indices: face,
                        vertices: &mesh.vertices,
                        normal,
                        u: (k + 1) % 3,
                        v: (k + 2) % 3,
                    });
                }
            }
        }
    }
    let lighting = Lighting {
        faces: &blockers,
        suns: &suns,
        points: &point_lights,
        profiles: &profiles,
    };
    for &(mesh, emitted, albedo, ref layers) in &materials {
        for face in &mesh.faces {
            let mut color = emitted;
            let mut shadow_lights = Vec::new();
            let mut diffuse_rays = Vec::new();
            let mut point_normal = None;
            if albedo != [0.; 3]
                && (world.is_some() || !suns.is_empty() || !point_lights.is_empty())
            {
                let mut n = face_normal(&mesh.vertices, face);
                let to_camera = if perspective {
                    std::array::from_fn(|k| position[k] - mesh.vertices[face[0]][k])
                } else {
                    axes[2]
                };
                if n.iter().zip(to_camera).map(|(a, b)| a * b).sum::<f64>() < 0. {
                    n = n.map(|v| -v);
                }
                let length = n[0].hypot(n[1]).hypot(n[2]);
                if length > 0. {
                    if world.is_some() {
                        let axis = n.map(|v| v / length);
                        for &[u, v, h] in &hemisphere {
                            let direction = diffuse_direction(axis, u, v, h);
                            diffuse_rays.push(direction);
                        }
                    }
                    if !point_lights.is_empty() || !layers.is_empty() {
                        point_normal = Some(n.map(|v| v / length));
                    }
                    for sun in suns.iter().filter(|_| layers.is_empty()) {
                        let cosine = (n.iter().zip(sun.direction).map(|(v, d)| v * d).sum::<f64>()
                            / length)
                            .clamp(0., 1.) as f32;
                        if cosine == 0. {
                            continue;
                        }
                        let contribution: [f32; 3] = std::array::from_fn(|k| {
                            albedo[k] * sun.irradiance[k] * cosine / std::f32::consts::PI
                        });
                        if sun.shadows {
                            shadow_lights.push((sun.direction, contribution));
                        } else {
                            for k in 0..3 {
                                color[k] += contribution[k];
                            }
                        }
                    }
                }
            }
            let mut polygon: Vec<_> = face
                .iter()
                .map(|&i| {
                    let delta: [f64; 3] =
                        std::array::from_fn(|k| mesh.vertices[i][k] - position[k]);
                    axes.map(|axis| axis.iter().zip(delta).map(|(a, d)| a * d).sum::<f64>())
                })
                .collect();
            if perspective {
                polygon = clip_near(&polygon, near);
            }
            for p in &mut polygon {
                let [x, y, z] = *p;
                let factor = if perspective { scale / (-z) } else { scale };
                *p = [
                    x * factor + center_x,
                    -y * factor * aspect + center_y,
                    if perspective { -1. / z } else { z },
                ];
            }
            if polygon.iter().flatten().any(|v| !v.is_finite()) {
                return Err("projected coordinate overflow".into());
            }
            let mut normal = [0.; 3];
            let mut lo = [f64::INFINITY; 2];
            let mut hi = [f64::NEG_INFINITY; 2];
            for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                for (k, component) in normal.iter_mut().enumerate() {
                    let j = (k + 1) % 3;
                    let l = (k + 2) % 3;
                    *component += (a[j] - b[j]) * (a[l] + b[l]);
                }
                for k in 0..2 {
                    lo[k] = lo[k].min(a[k]);
                    hi[k] = hi[k].max(a[k]);
                }
            }
            if normal[2] == 0. {
                continue;
            }
            let anchor = polygon[0];
            for row in lo[1].floor() as usize..(hi[1].ceil() as usize).min(height) {
                let y = row as f64 + 0.5;
                // Even-odd scan conversion also covers concave planar polygons.
                let mut crossings = Vec::new();
                for (a, b) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
                    if (a[1] > y) != (b[1] > y) {
                        crossings.push(a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]));
                    }
                }
                crossings.sort_by(f64::total_cmp);
                for pair in crossings.as_chunks::<2>().0 {
                    let first = (pair[0] - 0.5).ceil() as usize;
                    let end = ((pair[1] - 0.5).ceil() as usize).min(width);
                    for col in first..end {
                        let x = col as f64 + 0.5;
                        let z = anchor[2]
                            - ((x - anchor[0]) * normal[0] + (y - anchor[1]) * normal[1])
                                / normal[2];
                        let i = row * width + col;
                        let distance = if perspective { 1. / z } else { -z };
                        if distance >= clip_start && distance <= far && z > depth[i] {
                            depth[i] = z;
                            pixels[i] = color;
                            if !diffuse_rays.is_empty()
                                || !shadow_lights.is_empty()
                                || point_normal.is_some()
                            {
                                let factor = if perspective {
                                    distance / scale
                                } else {
                                    1. / scale
                                };
                                let local = [
                                    (x - center_x) * factor,
                                    (center_y - y) * factor / aspect,
                                    -distance,
                                ];
                                let origin = std::array::from_fn(|k| {
                                    position[k] + (0..3).map(|j| local[j] * axes[j][k]).sum::<f64>()
                                });
                                let view = if perspective {
                                    (glam::DVec3::from_array(position)
                                        - glam::DVec3::from_array(origin))
                                    .normalize_or_zero()
                                    .to_array()
                                } else {
                                    axes[2]
                                };
                                let response = |direction| {
                                    if layers.is_empty() {
                                        return albedo;
                                    }
                                    diffuse_response(
                                        albedo,
                                        layers,
                                        point_normal.unwrap(),
                                        view,
                                        direction,
                                    )
                                };
                                let blocked = |direction, limit| {
                                    blockers.iter().any(|b| {
                                        !std::ptr::eq(b.indices, face.as_slice())
                                            && b.hit(origin, direction, limit).is_some()
                                    })
                                };
                                if let Some(w) = &world {
                                    for (sample, &direction) in diffuse_rays.iter().enumerate() {
                                        let seed = ((i as u64) << 32) | sample as u64;
                                        let incoming =
                                            w.incoming(&lighting, face, origin, direction, seed);
                                        let reflectance = response(direction);
                                        for k in 0..3 {
                                            pixels[i][k] += reflectance[k] * incoming[k]
                                                / diffuse_rays.len() as f32;
                                        }
                                    }
                                }
                                for &(direction, light) in &shadow_lights {
                                    if !blocked(direction, f64::INFINITY) {
                                        for (v, l) in pixels[i].iter_mut().zip(light) {
                                            *v += l;
                                        }
                                    }
                                }
                                if let Some(n) = point_normal {
                                    for sun in suns.iter().filter(|_| !layers.is_empty()) {
                                        let cosine = n
                                            .iter()
                                            .zip(sun.direction)
                                            .map(|(a, b)| a * b)
                                            .sum::<f64>()
                                            .max(0.)
                                            as f32;
                                        if cosine > 0.
                                            && !(sun.shadows
                                                && blocked(sun.direction, f64::INFINITY))
                                        {
                                            let reflectance = response(sun.direction);
                                            for (k, r) in reflectance.into_iter().enumerate() {
                                                pixels[i][k] += r * sun.irradiance[k] * cosine
                                                    / std::f32::consts::PI;
                                            }
                                        }
                                    }
                                    for (light, profile) in point_lights.iter().zip(&profiles) {
                                        let Some((direction, r, irradiance)) =
                                            light.incident(profile, origin)
                                        else {
                                            continue;
                                        };
                                        let cosine = n
                                            .iter()
                                            .zip(direction)
                                            .map(|(v, d)| v * d)
                                            .sum::<f64>()
                                            .clamp(0., 1.);
                                        if cosine == 0. || (light.shadows && blocked(direction, r))
                                        {
                                            continue;
                                        }
                                        let weight = cosine / std::f64::consts::PI;
                                        let reflectance = response(direction);
                                        for k in 0..3 {
                                            pixels[i][k] += (f64::from(reflectance[k])
                                                * irradiance[k]
                                                * weight)
                                                as f32;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(Frame {
        width,
        height,
        pixels,
        alpha: film_transparent.then(|| {
            depth
                .into_iter()
                .map(|z| if z == f64::NEG_INFINITY { 0. } else { 1. })
                .collect()
        }),
        pixel_aspect,
        color_space: "scene_linear",
    }
    .resolve(samples_per_axis))
}

#[cfg(test)]
mod rough_bounce_tests {
    use super::*;

    #[test]
    fn secondary_surface_uses_rough_diffuse_for_sunlight() {
        let albedo = [0.25, 0.5, 0.75];
        let face = ShadowFace {
            layers: &[(albedo, 1., 1.)],
            albedo,
            emitted: [0.; 3],
            indices: &[0, 1, 2, 3],
            vertices: &[[-1., -1., 0.], [1., -1., 0.], [1., 1., 0.], [-1., 1., 0.]],
            normal: [0., 0., 1.],
            u: 0,
            v: 1,
        };
        let lighting = Lighting {
            faces: &[face],
            suns: &[Sun {
                direction: [0., 0., 1.],
                irradiance: [std::f32::consts::PI; 3],
                shadows: true,
            }],
            points: &[],
            profiles: &[],
        };
        let world = World {
            environment: None,
            diffuse_bounces: 1,
            radiance: [0.; 3],
            samples_per_axis: 1,
        };
        let rgb = world.incoming(&lighting, &[], [0., 0., 1.], [0., 0., -1.], 0);
        // Energy-compensated Oren-Nayar at normal incidence, with irradiance pi.
        for (actual, expected) in rgb.into_iter().zip([0.19818719, 0.4221946, 0.70239055]) {
            assert!((actual - expected).abs() < 1e-6);
        }
    }
}
