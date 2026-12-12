use robust::{Coord, orient2d};

/// Test the open diagonal in the dominant-axis projection of a simple polygon.
pub fn diagonal_inside(vertices: &[[f64; 3]], polygon: &[usize], a: usize, b: usize) -> bool {
    let normal = crate::render::face_normal(vertices, polygon);
    if normal.iter().any(|n| !n.is_finite()) || normal == [0.; 3] {
        return false;
    }
    let axis = (0..3)
        .max_by(|&i, &j| normal[i].abs().total_cmp(&normal[j].abs()))
        .unwrap();
    let project = |i: usize| Coord {
        x: vertices[i][(axis + 1) % 3],
        y: vertices[i][(axis + 2) % 3],
    };
    let p = project(a);
    let q = project(b);
    if p == q {
        return false;
    }
    let mid = Coord {
        x: p.x * 0.5 + q.x * 0.5,
        y: p.y * 0.5 + q.y * 0.5,
    };
    let opposite = |u: f64, v: f64| (u < 0. && v > 0.) || (u > 0. && v < 0.);
    let mut inside = false;
    for (&i, &j) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
        let s = project(i);
        let t = project(j);
        let side = orient2d(p, q, s);
        if i != a
            && i != b
            && side == 0.
            && (p.x.min(q.x)..=p.x.max(q.x)).contains(&s.x)
            && (p.y.min(q.y)..=p.y.max(q.y)).contains(&s.y)
        {
            return false;
        }
        if opposite(side, orient2d(p, q, t)) && opposite(orient2d(s, t, p), orient2d(s, t, q)) {
            return false;
        }
        if (s.y > mid.y) != (t.y > mid.y) && ((orient2d(s, t, mid) > 0.) == (t.y > s.y)) {
            inside = !inside;
        }
    }
    inside
}

/// Improve internal diagonals in the plane orthogonal to the polygon normal.
pub fn beautify(vertices: &[[f64; 3]], face: &[usize], triangles: &mut [Vec<usize>]) {
    use glam::DVec3;
    use std::collections::BTreeMap;
    let Some(normal) =
        DVec3::from_array(crate::render::face_normal(vertices, face)).try_normalize()
    else {
        return;
    };
    let point = |index: usize| DVec3::from_array(vertices[index]);
    let quality = |a, b, c| {
        let ab = point(b) - point(a);
        let bc = point(c) - point(b);
        let ca = point(a) - point(c);
        let area = ab.cross(bc).dot(normal);
        let perimeter = [ab, bc, ca]
            .map(|v| v.cross(normal).length())
            .iter()
            .sum::<f64>();
        if area <= 1e-12 || perimeter == 0. {
            0.
        } else {
            area / perimeter
        }
    };
    // Blender emits each final triangle starting at its lowest original half-edge index.
    let mut half_edges: Vec<_> = (0..triangles.len())
        .map(|i| [3 * i, 3 * i + 1, 3 * i + 2])
        .collect();
    loop {
        let mut edges = BTreeMap::new();
        let mut best_gain = 0.;
        let mut best = None;
        for (i, t) in triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let Some((j, other_k, d)) = edges.insert((a.min(b), a.max(b)), (i, k, c)) else {
                    continue;
                };
                let left = quality(c, d, b);
                let right = quality(d, c, a);
                if left == 0. || right == 0. {
                    continue;
                }
                let current = quality(a, b, c) + quality(b, a, d);
                let gain = (left + right) - current;
                if gain > best_gain && gain > 1e-12 * (left + right) {
                    best_gain = gain;
                    best = Some((i, k, j, other_k, [c, d, b], [d, c, a]));
                }
            }
        }
        let Some((i, k, j, other_k, left, right)) = best else {
            break;
        };
        let edge = half_edges[i];
        let other = half_edges[j];
        half_edges[i] = [other[other_k], other[(other_k + 2) % 3], edge[(k + 1) % 3]];
        half_edges[j] = [edge[k], edge[(k + 2) % 3], other[(other_k + 1) % 3]];
        triangles[i].copy_from_slice(&left);
        triangles[j].copy_from_slice(&right);
    }
    let mut ordered: Vec<_> = triangles
        .iter_mut()
        .zip(half_edges)
        .map(|(triangle, edges)| {
            let first = (0..3).min_by_key(|&i| edges[i]).unwrap();
            triangle.rotate_left(first);
            (edges[first], std::mem::take(triangle))
        })
        .collect();
    ordered.sort_unstable_by_key(|(edge, _)| *edge);
    for (triangle, (_, reordered)) in triangles.iter_mut().zip(ordered) {
        *triangle = reordered;
    }
}

/// Clip ears in Blender's alternating sweep order, projecting onto the face plane.
pub fn loop_triangles(
    vertices: &[[f64; 3]],
    face: &[usize],
    normal: glam::DVec3,
) -> Vec<[usize; 3]> {
    let point = |i: usize| glam::DVec3::from_array(vertices[i]);
    let turn = |a, b, c| (point(b) - point(a)).cross(point(c) - point(a)).dot(normal);
    let mut ring = face.to_vec();
    let mut triangles = Vec::with_capacity(face.len() - 2);
    let mut cursor = 0;
    let mut reverse = false;
    while ring.len() > 3 {
        let n = ring.len();
        let corners = |i| [ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]];
        let ear = (0..n)
            .map(|step| {
                if reverse {
                    (cursor + n - step) % n
                } else {
                    (cursor + step) % n
                }
            })
            .find(|&i| {
                let [a, b, c] = corners(i);
                turn(a, b, c) > 0.
                    && !ring.iter().any(|&p| {
                        p != a
                            && p != b
                            && p != c
                            && turn(a, b, p) >= 0.
                            && turn(b, c, p) >= 0.
                            && turn(c, a, p) >= 0.
                    })
            })
            .unwrap_or_else(|| {
                (0..n)
                    .find(|&i| {
                        let [a, b, c] = corners(i);
                        turn(a, b, c) >= 0.
                    })
                    .unwrap_or(cursor)
            });
        triangles.push(corners(ear));
        ring.remove(ear);
        let remaining = ring.len();
        cursor = if reverse {
            (ear + remaining - 2) % remaining
        } else {
            (ear + 1) % remaining
        };
        if turn(
            ring[(cursor + remaining - 1) % remaining],
            ring[cursor],
            ring[(cursor + 1) % remaining],
        ) <= 0.
        {
            cursor = if reverse {
                (cursor + remaining - 1) % remaining
            } else {
                (cursor + 1) % remaining
            };
            reverse = !reverse;
        }
    }
    triangles.push([ring[0], ring[1], ring[2]]);
    triangles
}
