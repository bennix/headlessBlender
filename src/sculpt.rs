use crate::Mesh;

#[derive(Default, Clone, Copy, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Falloff {
    #[default]
    Linear,
    Sharp,
    Smooth,
    Smoother,
    Root,
    Constant,
    Sphere,
    Pow4,
    InverseSquare,
}

impl Falloff {
    fn weight(self, p: f64) -> f64 {
        match self {
            Self::Linear => p,
            Self::Sharp => p * p,
            Self::Smooth => p * p * (3. - 2. * p),
            Self::Smoother => p.powi(3) * (p * (p * 6. - 15.) + 10.),
            Self::Root => p.sqrt(),
            Self::Constant => 1.,
            Self::Sphere => (p * (2. - p)).sqrt(),
            Self::Pow4 => p.powi(4),
            Self::InverseSquare => p * (2. - p),
        }
    }
}

pub enum Brush {
    Grab([f64; 3]),
    Pinch {
        normal: glam::DVec3,
        across: glam::DVec3,
        tube_view_normal: Option<glam::DVec3>,
        strength: f64,
    },
    Inflate(f64),
    Plane {
        normal: [f64; 3],
        strength: f64,
        height: f64,
        depth: f64,
    },
}

pub(crate) fn unit(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = v[0].hypot(v[1]).hypot(v[2]);
    (len > 0.).then(|| v.map(|x| x / len))
}

pub(crate) fn vertex_normals(mesh: &Mesh) -> Vec<[f64; 3]> {
    weighted_normals(mesh, &mesh.faces, f64::acos)
}

// Geometry Nodes uses Blender's single-precision acos approximation for corner weights.
pub(crate) fn point_normals(mesh: &Mesh) -> Vec<[f32; 3]> {
    let sums = weighted_normals(mesh, &mesh.faces, |x| {
        let f = (x as f32).abs();
        let m = 1. - (1. - f.min(1.));
        let a = (1. - m).sqrt()
            * (std::f32::consts::FRAC_PI_2
                + m * (-0.213_300_99 + m * (0.077_980_48 - m * 0.021_640_95)));
        f64::from(if x < 0. { std::f32::consts::PI - a } else { a })
    });
    let mut incident = vec![false; sums.len()];
    for &i in mesh.faces.iter().flatten() {
        incident[i] = true;
    }
    sums.into_iter()
        .enumerate()
        .map(|(i, n)| {
            unit(if incident[i] { n } else { mesh.vertices[i] })
                .unwrap_or([0.; 3])
                .map(|v| v as f32)
        })
        .collect()
}

pub(crate) fn selected_face_normals(
    mesh: &Mesh,
    faces: &std::collections::BTreeSet<usize>,
) -> Vec<[f32; 3]> {
    weighted_normals(
        mesh,
        faces.iter().filter_map(|&i| mesh.faces.get(i)),
        f64::acos,
    )
    .into_iter()
    .map(|n| unit(n).unwrap_or([0.; 3]).map(|v| v as f32))
    .collect()
}

fn weighted_normals<'a>(
    mesh: &Mesh,
    faces: impl IntoIterator<Item = &'a Vec<usize>>,
    angle_from_dot: impl Fn(f64) -> f64,
) -> Vec<[f64; 3]> {
    let mut sums = vec![[0.; 3]; mesh.vertices.len()];
    for face in faces {
        let Some(normal) = unit(crate::render::face_normal(&mesh.vertices, face)) else {
            continue;
        };
        for (i, &v) in face.iter().enumerate() {
            let direction = |other: usize| {
                unit(std::array::from_fn(|k| {
                    mesh.vertices[other][k] - mesh.vertices[v][k]
                }))
            };
            let Some(prev) = direction(face[(i + face.len() - 1) % face.len()]) else {
                continue;
            };
            let Some(next) = direction(face[(i + 1) % face.len()]) else {
                continue;
            };
            let dot = prev
                .iter()
                .zip(next)
                .map(|(a, b)| a * b)
                .sum::<f64>()
                .clamp(-1., 1.);
            let angle = angle_from_dot(dot);
            for (sum, n) in sums[v].iter_mut().zip(normal) {
                *sum += n * angle;
            }
        }
    }
    sums
}

/// Draw uses a single direction for the dab. A caller can supply the sampled
/// sculpt normal, or derive it from surface normals within the brush sphere.
pub fn draw(
    mesh: &mut Mesh,
    center: [f64; 3],
    radius: f64,
    strength: f64,
    normal: Option<[f64; 3]>,
    falloff: Falloff,
) -> Result<usize, String> {
    if radius <= 0. {
        return Err("brush radius must be positive".into());
    }
    let direction = match normal {
        Some(n) => unit(n).ok_or("draw normal must be nonzero")?,
        None => {
            let mut sum = [0.; 3];
            for (p, n) in mesh.vertices.iter().zip(vertex_normals(mesh)) {
                let weight = 1. - distance(*p, center) / radius;
                if weight > 0.
                    && let Some(n) = unit(n)
                {
                    for k in 0..3 {
                        sum[k] += weight * n[k];
                    }
                }
            }
            let Some(direction) = unit(sum) else {
                return Ok(0);
            };
            direction
        }
    };
    stroke(
        mesh,
        center,
        radius,
        Brush::Grab(direction.map(|v| v * radius * strength)),
        falloff,
    )
}
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2])
}

pub fn stroke(
    mesh: &mut Mesh,
    center: [f64; 3],
    radius: f64,
    brush: Brush,
    falloff: Falloff,
) -> Result<usize, String> {
    if radius <= 0. {
        return Err("brush radius must be positive".into());
    }
    let normals = match brush {
        Brush::Inflate(_) => vertex_normals(mesh),
        Brush::Grab(_) | Brush::Pinch { .. } | Brush::Plane { .. } => Vec::new(),
    };
    let mut changes = Vec::new();
    for (i, p) in mesh.vertices.iter().enumerate() {
        let mut brush_distance = distance(*p, center);
        let delta = match brush {
            Brush::Grab(delta) => delta,
            Brush::Pinch {
                normal,
                across,
                tube_view_normal,
                strength,
            } => {
                let displacement = glam::DVec3::from_array(center) - glam::DVec3::from_array(*p);
                let mut translation =
                    normal * normal.dot(displacement) + across * across.dot(displacement);
                if let Some(view) = tube_view_normal {
                    let radial = displacement - view * displacement.dot(view);
                    brush_distance = distance(radial.to_array(), [0.; 3]);
                    translation -= view * translation.dot(view);
                }
                (translation * strength).to_array()
            }
            Brush::Plane {
                normal,
                strength,
                height,
                depth,
            } => {
                let offset: [f64; 3] = std::array::from_fn(|k| p[k] - center[k]);
                let z = offset.iter().zip(normal).map(|(v, n)| v * n).sum::<f64>();
                let extent = if z >= 0. { height } else { depth };
                if extent == 0. || (z == 0. && depth == 0.) {
                    continue;
                }
                if extent != 1. {
                    let tangent = std::array::from_fn(|k| offset[k] - z * normal[k]);
                    brush_distance = distance(tangent, [0.; 3]).hypot(z / extent);
                }
                normal.map(|n| -n * z * strength)
            }
            Brush::Inflate(strength) => {
                let Some(normal) = unit(normals[i]) else {
                    continue;
                };
                normal.map(|n| n * radius * strength)
            }
        };
        if brush_distance >= radius {
            continue;
        }
        let weight = falloff.weight(1. - brush_distance / radius);
        let next: [f64; 3] = std::array::from_fn(|k| p[k] + delta[k] * weight);
        if next.iter().any(|v| !v.is_finite()) {
            return Err("sculpt coordinate overflow".into());
        }
        changes.push((i, next));
    }
    let count = changes.len();
    for (i, p) in changes {
        mesh.vertices[i] = p;
    }
    Ok(count)
}

#[derive(Clone, Copy)]
pub enum PlaneSide {
    Both,
    Below,
    Above,
}
#[derive(Clone, Copy, PartialEq, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PlaneDab {
    /// Positive-side falloff extent in brush radii. Zero disables this side.
    #[serde(default = "unit_extent")]
    height: f64,
    /// Negative-side falloff extent in brush radii.
    #[serde(default = "unit_extent")]
    depth: f64,
    /// Behavior of negative strength. Swap exchanges the active sides of the plane.
    #[serde(default)]
    invert_mode: PlaneInvertMode,
    center: [f64; 3],
    radius: f64,
    strength: f64,
    normal: [f64; 3],
}
#[derive(Default, Clone, Copy, PartialEq, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum PlaneInvertMode {
    #[default]
    InvertDisplacement,
    SwapHeightDepth,
}
fn unit_extent() -> f64 {
    1.
}
impl PlaneDab {
    fn apply(self, mesh: &mut Mesh, side: PlaneSide, falloff: Falloff) -> Result<usize, String> {
        if self.height < 0. || self.depth < 0. {
            return Err("plane height and depth must be nonnegative".into());
        }
        let mut height = if matches!(side, PlaneSide::Below) {
            0.
        } else {
            self.height
        };
        let mut depth = if matches!(side, PlaneSide::Above) {
            0.
        } else {
            self.depth
        };
        let mut strength = self.strength;
        if strength < 0. && matches!(self.invert_mode, PlaneInvertMode::SwapHeightDepth) {
            std::mem::swap(&mut height, &mut depth);
            strength = -strength;
        }
        stroke(
            mesh,
            self.center,
            self.radius,
            Brush::Plane {
                normal: unit(self.normal).ok_or("brush plane normal must be nonzero")?,
                strength,
                height,
                depth,
            },
            falloff,
        )
    }
}

#[derive(Clone, Copy, PartialEq, serde::Deserialize, schemars::JsonSchema)]
#[serde(tag = "brush", rename_all = "snake_case", deny_unknown_fields)]
pub enum Dab {
    /// Move toward the plane through center, with an explicit object-space normal.
    Flatten(PlaneDab),
    /// Raise vertices on the negative side of the oriented plane.
    Fill(PlaneDab),
    /// Lower vertices on the positive side of the oriented plane.
    Scrape(PlaneDab),
    /// Pinch toward the stroke line using a sampled surface normal and object-space stroke motion.
    Pinch {
        center: [f64; 3],
        radius: f64,
        strength: f64,
        normal: [f64; 3],
        stroke_delta: [f64; 3],
        /// Supply the object-space view normal to use cylindrical falloff and constrain motion to the view plane.
        tube_view_normal: Option<[f64; 3]>,
    },
    /// Rotate around an object-space axis through the dab center. Falloff scales the angle in radians.
    Rotate {
        center: [f64; 3],
        axis: [f64; 3],
        radius: f64,
        angle: f64,
    },
    Draw {
        center: [f64; 3],
        radius: f64,
        strength: f64,
        normal: Option<[f64; 3]>,
    },
    Inflate {
        center: [f64; 3],
        radius: f64,
        strength: f64,
    },
    Grab {
        center: [f64; 3],
        radius: f64,
        delta: [f64; 3],
    },
}

impl Dab {
    fn mirrored(self, mask: usize) -> Self {
        let reflect =
            |v: [f64; 3]| std::array::from_fn(|k| if mask & (1 << k) != 0 { -v[k] } else { v[k] });
        match self {
            Self::Flatten(mut p) | Self::Fill(mut p) | Self::Scrape(mut p) => {
                p.center = reflect(p.center);
                let n = reflect(p.normal);
                if p.height != p.depth
                    || !matches!(self, Self::Flatten(_))
                    || n != p.normal.map(|x| -x)
                {
                    p.normal = n;
                }
                match self {
                    Self::Fill(_) => Self::Fill(p),
                    Self::Scrape(_) => Self::Scrape(p),
                    _ => Self::Flatten(p),
                }
            }
            Self::Pinch {
                center,
                radius,
                strength,
                normal,
                stroke_delta,
                tube_view_normal,
            } => Self::Pinch {
                center: reflect(center),
                radius,
                strength,
                normal: reflect(normal),
                stroke_delta: reflect(stroke_delta),
                tube_view_normal: tube_view_normal.map(reflect),
            },
            Self::Rotate {
                center,
                axis,
                radius,
                angle,
            } => {
                // Under reflection the rotation axis is an axial vector.
                let axis = reflect(axis);
                let axis = if mask.count_ones() % 2 == 1 {
                    axis.map(|v| -v)
                } else {
                    axis
                };
                Self::Rotate {
                    center: reflect(center),
                    axis,
                    radius,
                    angle,
                }
            }
            Self::Grab {
                center,
                radius,
                delta,
            } => Self::Grab {
                center: reflect(center),
                radius,
                delta: reflect(delta),
            },
            Self::Draw {
                center,
                radius,
                strength,
                normal,
            } => Self::Draw {
                center: reflect(center),
                radius,
                strength,
                normal: normal.map(reflect),
            },
            Self::Inflate {
                center,
                radius,
                strength,
            } => Self::Inflate {
                center: reflect(center),
                radius,
                strength,
            },
        }
    }
    fn apply(self, mesh: &mut Mesh, falloff: Falloff) -> Result<usize, String> {
        match self {
            Dab::Flatten(p) => p.apply(mesh, PlaneSide::Both, falloff),
            Dab::Fill(p) => p.apply(mesh, PlaneSide::Below, falloff),
            Dab::Scrape(p) => p.apply(mesh, PlaneSide::Above, falloff),
            Dab::Pinch {
                center,
                radius,
                strength,
                normal,
                stroke_delta,
                tube_view_normal,
            } => {
                if radius <= 0. {
                    return Err("brush radius must be positive".into());
                }
                let normal =
                    glam::DVec3::from_array(unit(normal).ok_or("pinch normal must be nonzero")?);
                let tube_view_normal = tube_view_normal
                    .map(|v| {
                        unit(v)
                            .map(glam::DVec3::from_array)
                            .ok_or("tube view normal must be nonzero")
                    })
                    .transpose()?;
                let Some(direction) = unit(stroke_delta) else {
                    return Ok(0);
                };
                let across = normal.cross(direction.into()).normalize_or_zero();
                stroke(
                    mesh,
                    center,
                    radius,
                    Brush::Pinch {
                        normal,
                        across,
                        tube_view_normal,
                        strength,
                    },
                    falloff,
                )
            }
            Dab::Rotate {
                center,
                axis,
                radius,
                angle,
            } => {
                if radius <= 0. {
                    return Err("brush radius must be positive".into());
                }
                let axis =
                    glam::DVec3::from_array(unit(axis).ok_or("rotation axis must be nonzero")?);
                let origin = glam::DVec3::from_array(center);
                let mut count = 0;
                for point in &mut mesh.vertices {
                    let d = distance(*point, center);
                    if d >= radius {
                        continue;
                    }
                    let angle = angle * falloff.weight(1. - d / radius);
                    let offset = glam::DVec3::from_array(*point) - origin;
                    let next = origin + glam::DQuat::from_axis_angle(axis, angle) * offset;
                    if !next.is_finite() {
                        return Err("sculpt coordinate overflow".into());
                    }
                    *point = next.to_array();
                    count += 1;
                }
                Ok(count)
            }
            Dab::Draw {
                center,
                radius,
                strength,
                normal,
            } => draw(mesh, center, radius, strength, normal, falloff),
            Dab::Inflate {
                center,
                radius,
                strength,
            } => stroke(mesh, center, radius, Brush::Inflate(strength), falloff),
            Dab::Grab {
                center,
                radius,
                delta,
            } => stroke(mesh, center, radius, Brush::Grab(delta), falloff),
        }
    }
    fn apply_symmetric(
        self,
        mesh: &mut Mesh,
        axes: usize,
        falloff: Falloff,
    ) -> Result<usize, String> {
        let mut copies = vec![self];
        for mask in 1..=axes {
            if mask & axes == mask {
                let mirror = self.mirrored(mask);
                if !copies.contains(&mirror) {
                    copies.push(mirror);
                }
            }
        }
        if copies.len() == 1 {
            return self.apply(mesh, falloff);
        }
        let base = mesh.vertices.clone();
        let mut combined = base.clone();
        for dab in copies {
            mesh.vertices.clone_from(&base);
            dab.apply(mesh, falloff)?;
            for ((out, p), original) in combined.iter_mut().zip(&mesh.vertices).zip(&base) {
                for k in 0..3 {
                    out[k] += p[k] - original[k];
                }
            }
        }
        if combined.iter().flatten().any(|x| !x.is_finite()) {
            return Err("mirrored stroke overflow".into());
        }
        let count = combined.iter().zip(&base).filter(|(a, b)| a != b).count();
        mesh.vertices = combined;
        Ok(count)
    }
}
pub fn stroke_path(
    mesh: &mut Mesh,
    samples: Vec<Dab>,
    mirror_axes: [bool; 3],
    falloff: Falloff,
) -> Result<Vec<usize>, String> {
    let axes = mirror_axes
        .iter()
        .enumerate()
        .fold(0, |mask, (k, &on)| mask | ((on as usize) << k));
    let original = mesh.vertices.clone();
    let mut counts = Vec::with_capacity(samples.len());
    for (i, sample) in samples.into_iter().enumerate() {
        let result = sample.apply_symmetric(mesh, axes, falloff);

        match result {
            Ok(count) => counts.push(count),
            Err(message) => {
                mesh.vertices = original;
                return Err(format!("sample {i}: {message}"));
            }
        }
    }
    Ok(counts)
}

/// Blender's even offset averages the reciprocal normal projection, weighted by corner angle.
pub(crate) fn shell_factors(
    mesh: &Mesh,
    normals: &[[f32; 3]],
    selected: &std::collections::BTreeSet<usize>,
    face_selection: Option<&std::collections::BTreeSet<usize>>,
) -> Vec<f64> {
    use glam::DVec3;
    let mut all = vec![[0.; 2]; mesh.vertices.len()];
    let mut selected_faces = all.clone();
    for (index, face) in mesh.faces.iter().enumerate() {
        let Some(normal) = unit(crate::render::face_normal(&mesh.vertices, face)) else {
            continue;
        };
        let normal = DVec3::from_array(normal);
        let active = face_selection.map_or_else(
            || face.iter().all(|v| selected.contains(v)),
            |indices| indices.contains(&index),
        );
        for (i, &v) in face.iter().enumerate() {
            if !selected.contains(&v) {
                continue;
            }
            let direction = |index: usize| {
                (DVec3::from_array(mesh.vertices[face[index]])
                    - DVec3::from_array(mesh.vertices[v]))
                .normalize_or_zero()
            };
            let angle = direction((i + face.len() - 1) % face.len())
                .dot(direction((i + 1) % face.len()))
                .clamp(-1., 1.)
                .acos();
            let cosine = normal
                .dot(glam::Vec3::from_array(normals[v]).as_dvec3())
                .abs();
            let weighted = if cosine < 1e-8 { angle } else { angle / cosine };
            all[v][0] += weighted;
            all[v][1] += angle;
            if active {
                selected_faces[v][0] += weighted;
                selected_faces[v][1] += angle;
            }
        }
    }
    all.into_iter()
        .zip(selected_faces)
        .map(|(all, active)| {
            let [weighted, angle] = if active[1] > 0. { active } else { all };
            if angle > 0. { weighted / angle } else { 1. }
        })
        .collect()
}
