use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Twist,
    Bend,
    Taper,
    Stretch,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

#[derive(Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SimpleDeform {
    pub method: Method,
    pub axis: Axis,
    /// Total angle in radians for twist and bend, deformation factor otherwise.
    pub factor: f32,
    #[serde(default = "full_range")]
    pub limits: [f32; 2],
    #[serde(default)]
    pub lock_axes: [bool; 3],
}
fn full_range() -> [f32; 2] {
    [0., 1.]
}

impl SimpleDeform {
    pub fn apply(&self, vertices: &mut [[f64; 3]]) -> Result<(), String> {
        let [lo, hi] = self.limits;
        if !(0. ..=1.).contains(&lo) || !(lo..=1.).contains(&hi) || !self.factor.is_finite() {
            return Err(
                "simple deform requires ordered limits within [0,1] and a finite factor".into(),
            );
        }
        if vertices.is_empty() || self.factor == 0. {
            return Ok(());
        }
        let axis = self.axis as usize;
        let bend = matches!(self.method, Method::Bend);
        let along = if bend {
            if axis == 2 { 0 } else { 2 }
        } else {
            axis
        };
        let (min, max) = vertices
            .iter()
            .map(|v| v[along] as f32)
            .fold((f32::MAX, f32::MIN), |(min, max), v| {
                (min.min(v), max.max(v))
            });
        let [lower, upper] = self.limits.map(|l| min + (max - min) * l);
        let factor = self.factor / (upper - lower).max(f32::EPSILON);
        if bend && factor.abs() < 1e-6 {
            return Ok(());
        }
        for vertex in vertices {
            let mut p = vertex.map(|x| x as f32);
            let mut offset = [0.; 3];
            for i in 0..3 {
                if self.lock_axes[i] && !bend && i != axis {
                    offset[i] = p[i];
                    p[i] = 0.;
                }
            }
            let h = p[along].clamp(lower, upper);
            offset[along] = p[along] - h;
            p[along] = h;
            let u = (axis + 1) % 3;
            let v = (axis + 2) % 3;
            match self.method {
                Method::Twist => {
                    let (s, c) = (h * factor).sin_cos();
                    (p[u], p[v]) = (p[u] * c - p[v] * s, p[u] * s + p[v] * c);
                }
                Method::Stretch | Method::Taper => {
                    let scale = if matches!(self.method, Method::Stretch) {
                        p[along] *= 1. + factor;
                        h * h * factor - factor + 1.
                    } else {
                        1. + h * factor
                    };
                    p[u] *= scale;
                    p[v] *= scale;
                }
                Method::Bend => {
                    let radial = if axis == 1 { 0 } else { 1 };
                    let (s, c) = (h * factor).sin_cos();
                    let r = p[radial];
                    let tail = offset[along];
                    p[along] = -(r - 1. / factor) * s + c * tail;
                    p[radial] = r * c + (1. - c) / factor + s * tail;
                    offset[along] = 0.;
                }
            }
            *vertex = std::array::from_fn(|i| f64::from(p[i] + offset[i]));
        }
        Ok(())
    }
}
