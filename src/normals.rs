use crate::Mesh;
use glam::DVec3;
use std::collections::{BTreeMap, BTreeSet};

fn outward_seed(mesh: &Mesh, group: &[usize]) -> (usize, bool) {
    let point = |i: usize| DVec3::from_array(mesh.vertices[i]);
    let normal = |f: &[usize]| DVec3::from_array(crate::render::face_normal(&mesh.vertices, f));
    let mut center = DVec3::ZERO;
    let mut area = 0.;
    for &i in group {
        let face = &mesh.faces[i];
        let mut weighted = DVec3::ZERO;
        let mut perimeter = 0.;
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            let length = point(a).distance(point(b));
            weighted += (point(a) + point(b)) * length;
            perimeter += length;
        }
        if perimeter > 0. {
            let weight = normal(face).length();
            center += weighted * (weight / (2. * perimeter));
            area += weight;
        }
    }
    if area > 0. {
        center /= area;
    }
    let mut best = (f32::EPSILON as f64, f64::NEG_INFINITY, f64::NEG_INFINITY);
    let mut seed = (group[0], false);
    for &i in group {
        let face = &mesh.faces[i];
        let face_normal = normal(face);
        for (j, &v) in face.iter().enumerate() {
            let p = point(v);
            let delta = p - center;
            let direction = delta.normalize_or_zero();
            let next = (point(face[(j + 1) % face.len()]) - p).normalize_or_zero();
            let prev = (point(face[(j + face.len() - 1) % face.len()]) - p).normalize_or_zero();
            let Some(mut corner) = next.cross(prev).try_normalize() else {
                continue;
            };
            if corner.dot(face_normal) < 0. {
                corner = -corner;
            }
            let alignment = corner.dot(direction);
            let score = (
                delta.length_squared(),
                direction.dot(next).max(direction.dot(prev)),
                alignment.abs(),
            );
            if score > best {
                best = score;
                seed = (i, alignment < 0.);
            }
        }
    }
    seed
}

pub(super) fn recalculate(
    mesh: &mut Mesh,
    selected: &BTreeSet<usize>,
    inside: bool,
) -> Result<usize, String> {
    if selected.last().is_some_and(|&i| i >= mesh.faces.len()) {
        return Err("unknown face".into());
    }
    if selected.is_empty() {
        return Ok(0);
    }
    let mut uses = BTreeMap::new();
    for (i, face) in mesh.faces.iter().enumerate() {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            uses.entry((a.min(b), a.max(b)))
                .or_insert_with(Vec::new)
                .push((i, a));
        }
    }
    let mut neighbors = vec![Vec::new(); mesh.faces.len()];
    for edge in uses.values() {
        if let [(i, a), (j, b)] = edge.as_slice() {
            neighbors[*i].push((*j, a == b));
            neighbors[*j].push((*i, a == b));
        }
    }
    let mut visited = vec![false; mesh.faces.len()];
    let mut relative = vec![false; mesh.faces.len()];
    let mut changed = 0;
    // Component orientation must be independent of which faces will be edited.
    for first in 0..mesh.faces.len() {
        if visited[first] {
            continue;
        }
        let mut group = vec![first];
        visited[first] = true;
        let mut cursor = 0;
        while cursor < group.len() {
            let i = group[cursor];
            for &(j, reverse) in &neighbors[i] {
                if !visited[j] {
                    visited[j] = true;
                    relative[j] = relative[i] ^ reverse;
                    group.push(j);
                }
            }
            cursor += 1;
        }
        if !group.iter().any(|i| selected.contains(i)) {
            continue;
        }
        let (seed, flip) = outward_seed(mesh, &group);
        let invert = relative[seed] ^ flip ^ inside;
        for i in group {
            if selected.contains(&i) && relative[i] ^ invert {
                mesh.faces[i][1..].reverse();
                changed += 1;
            }
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partially_selected_planar_patch_uses_component_orientation() {
        let mut mesh: Mesh = serde_json::from_value(serde_json::json!({
            "vertices":[[0,0,0],[2,0,0],[2,1,0],[0,1,0]],
            "faces":[[0,1,2],[0,3,2]]
        }))
        .unwrap();
        assert_eq!(
            recalculate(&mut mesh, &BTreeSet::from([1]), false).unwrap(),
            1
        );
        assert_eq!(mesh.faces, [vec![0, 1, 2], vec![0, 2, 3]]);
    }
}
