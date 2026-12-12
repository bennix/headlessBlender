use crate::Mesh;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn region(
    mesh: &mut Mesh,
    faces: Vec<usize>,
    offset: [f64; 3],
    keep_base: bool,
) -> Result<Value, String> {
    let selected: BTreeSet<_> = faces.iter().copied().collect();
    if selected.is_empty()
        || selected.len() != faces.len()
        || selected.last().unwrap() >= &mesh.faces.len()
    {
        return Err("select distinct, existing faces".into());
    }
    let mut edges = BTreeMap::<_, Vec<_>>::new();
    let mut moving = BTreeSet::new();
    let mut fixed: BTreeSet<_> = mesh.edges.iter().flatten().copied().collect();
    for (i, face) in mesh.faces.iter().enumerate() {
        if !selected.contains(&i) {
            fixed.extend(face.iter().copied());
            continue;
        }
        if face.iter().collect::<BTreeSet<_>>().len() != face.len() {
            return Err("selected polygon repeats a vertex".into());
        }
        moving.extend(face.iter().copied());
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            edges.entry((a.min(b), a.max(b))).or_default().push((a, b));
        }
    }
    let mut boundary = Vec::new();
    for uses in edges.values() {
        match *uses.as_slice() {
            [(a, b)] => {
                boundary.push((a, b));
                fixed.extend([a, b]);
            }
            [(a, b), (c, d)] if a == d && b == c => {}
            _ => return Err("selected region needs consistently wound manifold edges".into()),
        }
    }
    let mut vertices = mesh.vertices.clone();
    let mut top = BTreeMap::new();
    for v in moving {
        let p: [f64; 3] = std::array::from_fn(|k| mesh.vertices[v][k] + offset[k]);
        if !p.iter().all(|x| x.is_finite()) {
            return Err("extrusion coordinate overflow".into());
        }
        let index = if keep_base || fixed.contains(&v) {
            vertices.push(p);
            vertices.len() - 1
        } else {
            vertices[v] = p;
            v
        };
        top.insert(v, index);
    }
    let mut polygons = mesh.faces.clone();
    let mut caps = Vec::new();
    for i in selected {
        let cap = mesh.faces[i].iter().map(|v| top[v]).collect();
        if keep_base {
            polygons[i].reverse();
            caps.push(polygons.len());
            polygons.push(cap);
        } else {
            caps.push(i);
            polygons[i] = cap;
        }
    }
    let sides = boundary.len();
    for (a, b) in boundary {
        polygons.push(vec![a, b, top[&b], top[&a]]);
    }
    mesh.vertices = vertices;
    mesh.faces = polygons;
    Ok(json!({"cap_faces":caps,"side_count":sides}))
}

pub(super) fn edges(
    mesh: &mut Mesh,
    selected: Vec<[usize; 2]>,
    offset: [f64; 3],
) -> Result<Value, String> {
    let key = |[a, b]: [usize; 2]| [a.min(b), a.max(b)];
    let mut directions = BTreeMap::new();
    for &edge in &mesh.edges {
        directions.insert(key(edge), edge);
    }
    let mut face_edges = BTreeSet::new();
    for face in &mesh.faces {
        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
            // An adjacent polygon must traverse the common edge in the opposite direction.
            face_edges.insert(key([a, b]));
            directions.insert(key([a, b]), [b, a]);
        }
    }
    let mut bases = BTreeSet::new();
    let mut incident = BTreeMap::<usize, Vec<[usize; 2]>>::new();
    for &edge in &selected {
        let pair = key(edge);
        if !directions.contains_key(&pair) {
            return Err("unknown edge".into());
        }
        if pair[0] == pair[1] || !bases.insert(pair) {
            return Err("select distinct existing edges".into());
        }
        for v in pair {
            incident.entry(v).or_default().push(pair);
        }
    }
    // Propagate across degree-two joints. Face boundaries anchor the direction;
    // each disconnected wire chain or cycle gets one deterministic seed.
    let mut oriented: BTreeSet<_> = bases.intersection(&face_edges).copied().collect();
    let mut queue: std::collections::VecDeque<_> = oriented.iter().copied().collect();
    for seed in std::iter::once(None).chain(bases.iter().copied().map(Some)) {
        if let Some(seed) = seed {
            if !oriented.insert(seed) {
                continue;
            }
            queue.push_back(seed);
        }
        while let Some(edge) = queue.pop_front() {
            let [a, b] = directions[&edge];
            for joint in [a, b] {
                let [one, two] = incident[&joint].as_slice() else {
                    continue;
                };
                let next = if *one == edge { *two } else { *one };
                if oriented.insert(next) {
                    let other = if next[0] == joint { next[1] } else { next[0] };
                    directions.insert(
                        next,
                        if joint == b {
                            [joint, other]
                        } else {
                            [other, joint]
                        },
                    );
                    queue.push_back(next);
                }
            }
        }
    }
    let mut top = BTreeMap::new();
    let mut points = Vec::new();
    let mut sides = Vec::new();
    for edge in selected {
        let endpoints = key(edge);
        let [a, b] = directions[&endpoints];
        for v in [a, b] {
            if let std::collections::btree_map::Entry::Vacant(slot) = top.entry(v) {
                let p: [f64; 3] = std::array::from_fn(|k| mesh.vertices[v][k] + offset[k]);
                if p.iter().any(|x| !x.is_finite()) {
                    return Err("extrusion coordinate overflow".into());
                }
                slot.insert(mesh.vertices.len() + points.len());
                points.push(p);
            }
        }
        sides.push(vec![a, b, top[&b], top[&a]]);
    }
    let face_ids: Vec<_> = (mesh.faces.len()..mesh.faces.len() + sides.len()).collect();
    mesh.edges.retain(|edge| !bases.contains(&key(*edge)));
    mesh.vertices.extend(points);
    mesh.faces.extend(sides);
    Ok(json!({"vertices":top,"side_faces":face_ids}))
}

pub(super) fn vertices(
    mesh: &mut Mesh,
    selected: BTreeSet<usize>,
    offset: [f64; 3],
) -> Result<Value, String> {
    let mut copies = Vec::with_capacity(selected.len());
    let mut mapping = BTreeMap::new();
    for index in selected {
        let vertex = mesh.vertices.get(index).ok_or("unknown vertex")?;
        let point: [f64; 3] = std::array::from_fn(|k| vertex[k] + offset[k]);
        if point.iter().any(|v| !v.is_finite()) {
            return Err("extrusion coordinate overflow".into());
        }
        mapping.insert(index, mesh.vertices.len() + copies.len());
        copies.push(point);
    }
    mesh.vertices.extend(copies);
    mesh.edges.extend(mapping.iter().map(|(&a, &b)| [a, b]));
    Ok(json!({"vertices":mapping}))
}

pub(super) fn individual_faces(
    mesh: &mut Mesh,
    faces: BTreeSet<usize>,
    distance: f64,
) -> Result<Value, String> {
    let mut points = Vec::new();
    let mut caps = Vec::new();
    let mut sides = Vec::new();
    for &index in &faces {
        let face = mesh.faces.get(index).ok_or("unknown face")?;
        if face.iter().collect::<BTreeSet<_>>().len() != face.len() {
            return Err("selected polygon repeats a vertex".into());
        }
        let normal = crate::render::face_normal(&mesh.vertices, face);
        let length = normal[0].hypot(normal[1]).hypot(normal[2]);
        if length == 0. || !length.is_finite() {
            return Err("face has no finite normal".into());
        }
        let offset = normal.map(|n| (n / length) * distance);
        let first = mesh.vertices.len() + points.len();
        let cap: Vec<_> = (first..first + face.len()).collect();
        for (i, &v) in face.iter().enumerate() {
            let next = (i + 1) % face.len();
            let p: [f64; 3] = std::array::from_fn(|k| mesh.vertices[v][k] + offset[k]);
            if p.iter().any(|x| !x.is_finite()) {
                return Err("extrusion coordinate overflow".into());
            }
            points.push(p);
            sides.push(vec![v, face[next], cap[next], cap[i]]);
        }
        caps.push((index, cap));
    }
    let side_count = sides.len();
    mesh.vertices.extend(points);
    for (index, cap) in caps {
        mesh.faces[index] = cap;
    }
    mesh.faces.extend(sides);
    Ok(json!({"cap_faces":faces,"side_count":side_count}))
}
