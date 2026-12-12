use crate::Mesh;
use std::collections::{BTreeMap, BTreeSet};

fn edge(a: usize, b: usize) -> [usize; 2] {
    [a.min(b), a.max(b)]
}

// A weld can pinch a polygon into several simple boundary cycles.
fn emit_cycle(face: &[usize], faces: &mut Vec<Vec<usize>>, seen: &mut BTreeSet<Vec<usize>>) {
    if face.len() < 3 {
        return;
    }
    let start = face.iter().enumerate().min_by_key(|(_, v)| *v).unwrap().0;
    let forward: Vec<_> = face
        .iter()
        .cycle()
        .skip(start)
        .take(face.len())
        .copied()
        .collect();
    let reverse: Vec<_> = forward[..1]
        .iter()
        .chain(forward[1..].iter().rev())
        .copied()
        .collect();
    if seen.insert(forward.min(reverse)) {
        faces.push(face.to_vec());
    }
}

pub fn merge(
    mesh: &mut Mesh,
    selected: &BTreeSet<usize>,
    target: Option<usize>,
) -> Result<usize, String> {
    let Some(&keep) = selected.first() else {
        return Err("empty vertex selection".into());
    };
    if selected.last().unwrap() >= &mesh.vertices.len() {
        return Err("unknown vertex".into());
    }
    let keep = target.unwrap_or(keep);
    if !selected.contains(&keep) {
        return Err("merge target must be selected".into());
    }
    if selected.len() == 1 {
        return Ok(keep);
    }
    let position = if target.is_some() {
        mesh.vertices[keep]
    } else {
        let mut center = [0.; 3];
        for &v in selected {
            for (sum, value) in center.iter_mut().zip(mesh.vertices[v]) {
                *sum += value / selected.len() as f64;
            }
        }
        if center.iter().any(|v| !v.is_finite()) {
            return Err("merge center overflow".into());
        }
        center
    };
    let survivor = keep - selected.range(..keep).count();
    let mut remap = Vec::with_capacity(mesh.vertices.len());
    let mut vertices = Vec::new();
    for (i, &p) in mesh.vertices.iter().enumerate() {
        if i != keep && selected.contains(&i) {
            remap.push(survivor);
        } else {
            remap.push(vertices.len());
            vertices.push(if i == keep { position } else { p });
        }
    }
    rebuild(mesh, vertices, &remap, None);
    Ok(survivor)
}

pub fn by_distance(
    mesh: &mut Mesh,
    distance: f32,
    edge_order: &[[usize; 2]],
    mask: Option<&[bool]>,
) -> Result<(), String> {
    if !distance.is_finite() || distance < 0. {
        return Err("invalid weld distance".into());
    }
    let points: Vec<_> = mesh
        .vertices
        .iter()
        .map(|p| glam::Vec3::from_array(p.map(|x| x as f32)))
        .collect();
    let mut sorted: Vec<_> = (0..points.len())
        .filter(|&i| mask.is_none_or(|m| m[i]))
        .collect();
    sorted.sort_unstable_by(|&a, &b| points[a].x.total_cmp(&points[b].x));
    let mut remap = vec![usize::MAX; points.len()];
    let mut vertices = Vec::new();
    for (i, &p) in points.iter().enumerate() {
        if remap[i] != usize::MAX {
            continue;
        }
        let index = vertices.len();
        remap[i] = index;
        if mask.is_some_and(|m| !m[i]) {
            vertices.push(mesh.vertices[i]);
            continue;
        }
        let mut sum = p;
        let mut count = 1;
        let start = sorted.partition_point(|&j| points[j].x < p.x - distance);
        for &j in &sorted[start..] {
            if points[j].x > p.x + distance {
                break;
            }
            if remap[j] == usize::MAX && points[j].distance_squared(p) <= distance * distance {
                remap[j] = index;
                sum += points[j];
                count += 1;
            }
        }
        vertices.push(if count == 1 {
            mesh.vertices[i]
        } else {
            (sum / count as f32).as_dvec3().to_array()
        });
    }
    if vertices.len() != points.len() {
        rebuild(mesh, vertices, &remap, Some(edge_order));
    }
    Ok(())
}

fn rebuild(
    mesh: &mut Mesh,
    vertices: Vec<[f64; 3]>,
    remap: &[usize],
    edge_order: Option<&[[usize; 2]]>,
) {
    let mut seen_edges = BTreeSet::new();
    let mut edges: Vec<_> = crate::modifiers::ordered_edges(mesh, edge_order.unwrap_or_default())
        .into_iter()
        .map(|[a, b]| [remap[a], remap[b]])
        .filter(|&[a, b]| a != b && seen_edges.insert(edge(a, b)))
        .collect();
    let mut faces = Vec::new();
    let mut seen = BTreeSet::new();
    let mut split_faces = Vec::new();
    for face in &mesh.faces {
        let first_output = faces.len();
        let mut path = Vec::new();
        let mut indices = BTreeMap::new();
        for &i in face.iter().chain(face.first()) {
            let v = remap[i];
            if let Some(&start) = indices.get(&v) {
                emit_cycle(&path[start..], &mut faces, &mut seen);
                for removed in path.drain(start + 1..) {
                    indices.remove(&removed);
                }
            } else {
                indices.insert(v, path.len());
                path.push(v);
            }
        }
        // The surviving polygon keeps its place. Weld appends the cut-off loops
        // after the original polygons so downstream face indices remain stable.
        if edge_order.is_some() && faces.len() > first_output + 1 {
            split_faces.extend(faces.drain(first_output..faces.len() - 1));
        }
    }
    faces.append(&mut split_faces);
    if edge_order.is_none() {
        for face in &faces {
            for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                seen_edges.remove(&edge(a, b));
            }
        }
        edges = seen_edges.into_iter().collect();
    }
    mesh.vertices = vertices;
    mesh.edges = edges;
    mesh.faces = faces;
}

pub(super) fn connected(
    mesh: &mut Mesh,
    distance: f32,
    loose_only: bool,
    edge_order: &[[usize; 2]],
    mask: Option<&[bool]>,
) -> Result<(), String> {
    if !distance.is_finite() || distance < 0. {
        return Err("invalid weld distance".into());
    }
    let mut parent: Vec<_> = (0..mesh.vertices.len()).collect();
    let mut centers: Vec<_> = mesh
        .vertices
        .iter()
        .map(|p| glam::Vec3::from_array(p.map(|x| x as f32)))
        .collect();
    let mut counts = vec![1usize; parent.len()];
    let face_edges = loose_only.then(|| mesh.face_edge_counts());
    let mut merged = false;
    for [mut a, mut b] in crate::modifiers::ordered_edges(mesh, edge_order) {
        if mask.is_some_and(|m| !m[a] || !m[b]) {
            continue;
        }
        if face_edges
            .as_ref()
            .is_some_and(|edges| edges.contains_key(&(a.min(b), a.max(b))))
        {
            continue;
        }
        while parent[a] != a {
            a = parent[a];
        }
        while parent[b] != b {
            b = parent[b];
        }
        if a == b {
            continue;
        }
        if a > b {
            std::mem::swap(&mut a, &mut b);
        }
        let delta = centers[b] - centers[a];
        if delta.length_squared() <= distance * distance {
            counts[a] += counts[b];
            centers[a] += delta * (counts[b] as f32 / counts[a] as f32);
            parent[b] = a;
            merged = true;
        }
    }
    if merged {
        let mut sums = Vec::new();
        let mut remap = vec![0; parent.len()];
        // Parents always precede their children.
        for (i, &root) in parent.iter().enumerate() {
            if i == root {
                remap[i] = sums.len();
                sums.push(glam::Vec3::ZERO);
            } else {
                remap[i] = remap[root];
            }
            sums[remap[i]] += glam::Vec3::from_array(mesh.vertices[i].map(|x| x as f32));
        }
        // Running centers decide which edges collapse. Final coordinates mix the
        // original position attribute in source vertex order.
        let vertices = parent
            .iter()
            .enumerate()
            .filter(|(i, root)| *i == **root)
            .map(|(i, _)| (sums[remap[i]] / counts[i] as f32).as_dvec3().to_array())
            .collect();
        rebuild(mesh, vertices, &remap, Some(edge_order));
    }
    Ok(())
}

// Blender visits candidate centers in the storage order of its balanced KD-tree.
// Equal coordinates in a partition can therefore affect which vertex survives.
fn balance(nodes: &mut [usize], points: &[glam::Vec3], axis: usize) {
    if nodes.len() < 2 {
        return;
    }
    let mid = nodes.len() / 2;
    let (mut left, mut right) = (0, nodes.len() - 1);
    while left < right {
        let pivot = points[nodes[right]][axis];
        let (mut i, mut j) = (left, right - 1);
        loop {
            while points[nodes[i]][axis] < pivot {
                i += 1;
            }
            while j > left && points[nodes[j]][axis] > pivot {
                j -= 1;
            }
            if i >= j {
                break;
            }
            nodes.swap(i, j);
            i += 1;
            j -= 1;
        }
        nodes.swap(i, right);
        if i == mid {
            break;
        }
        if i > mid {
            right = i - 1;
        } else {
            left = i + 1;
        }
    }
    balance(&mut nodes[..mid], points, (axis + 1) % 3);
    balance(&mut nodes[mid + 1..], points, (axis + 1) % 3);
}

// Split before remapping when a duplicate and its survivor are separate
// corners of one face. The two loops inherit their starting corners using
// BMesh's face-split convention.
fn split_edit_pinches(faces: &mut Vec<Vec<usize>>, targets: &[usize]) {
    let mut index = 0;
    while index < faces.len() {
        let face = &faces[index];
        let n = face.len();
        let split = face.iter().enumerate().find_map(|(a, &v)| {
            if targets[v] == v {
                return None;
            }
            let b = face.iter().position(|&w| w == targets[v])?;
            ((a + 1) % n != b && (b + 1) % n != a).then_some((a, b))
        });
        let Some((a, b)) = split else {
            index += 1;
            continue;
        };
        let arc = |from: usize, to: usize| {
            face.iter()
                .cycle()
                .skip(from)
                .take((to + n - from) % n + 1)
                .copied()
                .collect::<Vec<_>>()
        };
        let mut first = arc(a, b);
        let mut second = arc(b, a);
        let (original, other, from, to) = if a == 0 || (a > b && b != 0) {
            (&mut first, &mut second, a, b)
        } else {
            (&mut second, &mut first, b, a)
        };
        let other_start = if from == 0 {
            other.len() - 2
        } else if (to + n - 1).is_multiple_of(n) {
            0
        } else {
            other.len() - 1
        };
        other.rotate_left(other_start);
        original.rotate_left((n - from) % n);
        faces[index] = first;
        faces.push(second);
    }
}

fn neighbors(
    nodes: &[usize],
    points: &[glam::Vec3],
    seed: usize,
    distance: f32,
    mut visit: impl FnMut(usize),
) {
    let mut stack = vec![(nodes, 0)];
    while let Some((part, axis)) = stack.pop() {
        if part.is_empty() {
            continue;
        }
        let mid = part.len() / 2;
        let i = part[mid];
        let d = points[seed][axis];
        let split = points[i][axis];
        if points[i].distance_squared(points[seed]) <= distance * distance {
            visit(i);
        }
        if d - distance <= split {
            stack.push((&part[..mid], (axis + 1) % 3));
        }
        if d + distance >= split {
            stack.push((&part[mid + 1..], (axis + 1) % 3));
        }
    }
}

pub fn remove_doubles(
    mesh: &mut Mesh,
    selected: &BTreeSet<usize>,
    distance: f32,
    use_unselected: bool,
    use_centroid: bool,
) -> Result<usize, String> {
    if !distance.is_finite() || distance < 0. {
        return Err("invalid merge distance".into());
    }
    if selected.last().is_some_and(|&i| i >= mesh.vertices.len()) {
        return Err("unknown vertex".into());
    }
    let points: Vec<_> = mesh
        .vertices
        .iter()
        .map(|p| glam::Vec3::from_array(p.map(|x| x as f32)))
        .collect();
    let mut nodes: Vec<_> = if use_unselected {
        (0..points.len()).collect()
    } else {
        selected.iter().copied().collect()
    };
    balance(&mut nodes, &points, 0);
    let mut targets: Vec<_> = (0..points.len()).collect();
    let mut assigned = BTreeSet::new();
    let mut removed = 0;
    if use_unselected {
        for &keep in nodes.iter().filter(|i| !selected.contains(i)) {
            assigned.insert(keep);
            neighbors(&nodes, &points, keep, distance, |i| {
                if !selected.contains(&i) {
                    return;
                }
                let previous = targets[i];
                let d = points[i].distance_squared(points[keep]);
                let best = points[i].distance_squared(points[previous]);
                if previous == i || d < best || (d == best && keep < previous) {
                    if assigned.insert(i) {
                        removed += 1;
                    }
                    targets[i] = keep;
                }
            });
        }
    }
    for &seed in &nodes {
        if assigned.contains(&seed) {
            continue;
        }
        let mut cluster = Vec::new();
        neighbors(&nodes, &points, seed, distance, |i| {
            if !assigned.contains(&i) {
                cluster.push(i);
            }
        });
        if cluster.len() <= 1 {
            assigned.insert(seed);
            continue;
        }
        let center = (cluster.iter().map(|&i| points[i]).sum::<glam::Vec3>() + points[seed])
            / (cluster.len() + 1) as f32;
        let target = *cluster
            .iter()
            .min_by(|&&a, &&b| {
                points[a]
                    .distance_squared(center)
                    .total_cmp(&points[b].distance_squared(center))
                    .then(a.cmp(&b))
            })
            .unwrap();
        removed += cluster.len() - 1;
        for i in cluster {
            targets[i] = target;
            assigned.insert(i);
        }
    }
    if removed > 0 {
        let mut vertices = Vec::with_capacity(points.len() - removed);
        let mut indices = vec![0; points.len()];
        for (i, &target) in targets.iter().enumerate() {
            if i == target {
                indices[i] = vertices.len();
                vertices.push(mesh.vertices[i]);
            }
        }
        if use_centroid {
            let mut sums = BTreeMap::new();
            for (i, &target) in targets.iter().enumerate() {
                if i != target {
                    let (sum, count) = sums.entry(target).or_insert((points[target], 1usize));
                    *sum += points[i];
                    *count += 1;
                }
            }
            for (target, (sum, count)) in sums {
                let center = sum * (1.0 / count as f32);
                if !center.is_finite() {
                    return Err("merge centroid exceeds float range".into());
                }
                vertices[indices[target]] = center.as_dvec3().to_array();
            }
        }
        let remap = targets
            .iter()
            .map(|&target| indices[target])
            .collect::<Vec<_>>();
        split_edit_pinches(&mut mesh.faces, &targets);
        rebuild(mesh, vertices, &remap, None);
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_pinches_keep_the_remaining_quad_and_order_the_split_triangles() {
        let mut mesh: Mesh = serde_json::from_value(serde_json::json!({
            "vertices":[[0,0,0],[1,0,0],[0,1,0],[0,0,0],[2,0,0],
                        [3,0,0],[3,1,0],[2,0,0],[2,2,0],[0,2,0]],
            "faces":[[4,5,6,7,8,9,0,1,2,3]]
        }))
        .unwrap();
        let removed =
            remove_doubles(&mut mesh, &BTreeSet::from([0, 3, 4, 7]), 0.05, false, false).unwrap();
        assert_eq!(removed, 2);
        assert_eq!(mesh.faces, [vec![0, 3, 6, 7], vec![3, 4, 5], vec![2, 0, 1]]);
    }

    #[test]
    fn pinch_face_keeps_bmesh_loop_order() {
        let mut mesh: Mesh = serde_json::from_value(serde_json::json!({
            "vertices":[[0,0,0],[1,0,0],[0,1,0],[0,0,0],[-1,0,0],[0,-1,0]],
            "faces":[[0,1,2,3,4,5]]
        }))
        .unwrap();
        remove_doubles(&mut mesh, &BTreeSet::from([0, 3]), 0.05, false, false).unwrap();
        assert_eq!(mesh.faces, [vec![4, 0, 3], vec![0, 1, 2]]);
    }

    #[test]
    fn remove_doubles_preserves_incident_faces_and_wire_edges() {
        let mut mesh: Mesh = serde_json::from_value(serde_json::json!({
            "vertices": [[0,0,0],[1,0,0],[0,1,0],[0,0,0],[3,1,0]],
            "faces": [[0,1,2]], "edges": [[3,4]]
        }))
        .unwrap();
        assert_eq!(
            remove_doubles(&mut mesh, &BTreeSet::from([0, 3]), 0.05, false, false).unwrap(),
            1
        );
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.faces, [vec![0, 1, 2]]);
        assert_eq!(mesh.edges, [[0, 3]]);
    }
}
