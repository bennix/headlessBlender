use crate::Mesh;
use std::collections::{BTreeMap, BTreeSet};

type Point = [f64; 3];

fn edge(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

fn mean(points: impl ExactSizeIterator<Item = Point>) -> Point {
    let n = points.len() as f64;
    points.fold([0.; 3], |sum, p| std::array::from_fn(|k| sum[k] + p[k] / n))
}

pub(super) fn subdivide(mesh: &Mesh, simple: bool) -> Result<Mesh, String> {
    if mesh.faces.iter().map(Vec::len).sum::<usize>() + mesh.edges.len() > 1_000_000 {
        return Err("subdivision exceeds mesh capacity".into());
    }
    let mut vertices = mesh.vertices.clone();
    let face_start = vertices.len();
    let mut incident = vec![Vec::new(); vertices.len()];
    let mut edge_faces = BTreeMap::new();

    for (f, face) in mesh.faces.iter().enumerate() {
        if face.iter().collect::<BTreeSet<_>>().len() != face.len() {
            return Err("face contains a repeated vertex".into());
        }
        vertices.push(mean(face.iter().map(|&i| mesh.vertices[i])));
        for (i, &v) in face.iter().enumerate() {
            incident[v].push(f);
            let w = face[(i + 1) % face.len()];
            edge_faces
                .entry(edge(v, w))
                .or_insert_with(Vec::new)
                .push(f);
        }
    }

    let mut neighbors = vec![Vec::new(); face_start];
    let mut boundary = vec![Vec::new(); face_start];
    let mut edge_indices = BTreeMap::new();
    let mut face_links = vec![Vec::new(); face_start];
    for (&(a, b), faces) in &edge_faces {
        neighbors[a].push(b);
        neighbors[b].push(a);
        let endpoints = [mesh.vertices[a], mesh.vertices[b]];
        let point = match faces.as_slice() {
            _ if simple => mean(endpoints.into_iter()),
            [_] => {
                boundary[a].push(b);
                boundary[b].push(a);
                mean(endpoints.into_iter())
            }
            &[f, g] => {
                for v in [a, b] {
                    face_links[v].push((f, g));
                }
                mean(
                    [
                        endpoints[0],
                        endpoints[1],
                        vertices[face_start + f],
                        vertices[face_start + g],
                    ]
                    .into_iter(),
                )
            }
            _ => return Err("subdivision requires manifold edges".into()),
        };
        edge_indices.insert((a, b), vertices.len());
        vertices.push(point);
    }

    for (v, &p) in mesh.vertices.iter().enumerate() {
        let faces = &incident[v];
        if simple || faces.is_empty() {
            continue;
        }
        // Check that all incident faces form one connected fan around the vertex.
        let mut links = BTreeMap::<usize, Vec<usize>>::new();
        for &(f, g) in &face_links[v] {
            links.entry(f).or_default().push(g);
            links.entry(g).or_default().push(f);
        }
        let mut stack = vec![faces[0]];
        let mut seen = BTreeSet::new();
        while let Some(f) = stack.pop() {
            if seen.insert(f)
                && let Some(adj) = links.get(&f)
            {
                stack.extend(adj);
            }
        }
        if seen.len() != faces.len() {
            return Err("disconnected vertex fan".into());
        }
        vertices[v] = match boundary[v].as_slice() {
            &[a, b] => std::array::from_fn(|k| {
                p[k] * 0.75 + mesh.vertices[a][k] * 0.125 + mesh.vertices[b][k] * 0.125
            }),
            [] => {
                let n = faces.len() as f64;
                let f = mean(faces.iter().map(|&i| vertices[face_start + i]));
                let q = mean(neighbors[v].iter().map(|&w| mesh.vertices[w]));
                std::array::from_fn(|k| f[k] / n + q[k] / n + p[k] * ((n - 2.) / n))
            }
            _ => return Err("non-manifold boundary vertex".into()),
        };
    }
    let mut faces = Vec::new();
    for (f, polygon) in mesh.faces.iter().enumerate() {
        let n = polygon.len();
        for (i, &v) in polygon.iter().enumerate() {
            faces.push(vec![
                v,
                edge_indices[&edge(v, polygon[(i + 1) % n])],
                face_start + f,
                edge_indices[&edge(v, polygon[(i + n - 1) % n])],
            ]);
        }
    }
    for &[a, b] in &mesh.edges {
        neighbors[a].push(b);
        neighbors[b].push(a);
    }
    let other_neighbor = |v: usize, opposite| match neighbors[v].as_slice() {
        &[a, b] => Some(if a == opposite { b } else { a }),
        _ => None,
    };
    let mut edges = Vec::new();
    for &[a, b] in &mesh.edges {
        if simple {
            let mid = vertices.len();
            vertices.push(mean([mesh.vertices[a], mesh.vertices[b]].into_iter()));
            edges.extend([[a, mid], [mid, b]]);
            continue;
        }
        let left = other_neighbor(a, b);
        let right = other_neighbor(b, a);
        for (v, other, next) in [(a, b, left), (b, a, right)] {
            vertices[v] = next.map_or(mesh.vertices[v], |prev| {
                std::array::from_fn(|k| {
                    mesh.vertices[v][k] * (4. / 6.)
                        + mesh.vertices[other][k] / 6.
                        + mesh.vertices[prev][k] / 6.
                })
            });
        }
        let mid = vertices.len();
        // Cubic B-spline weights at u=1/2 are [1,23,23,1]/48.
        // Extrapolate a missing outer control point linearly at a sharp endpoint.
        vertices.push(std::array::from_fn(|k| {
            let x = mesh.vertices[a][k];
            let y = mesh.vertices[b][k];
            let l = left.map_or(2. * (x / 48.) - y / 48., |i| mesh.vertices[i][k] / 48.);
            let r = right.map_or(2. * (y / 48.) - x / 48., |i| mesh.vertices[i][k] / 48.);
            l + x * (23. / 48.) + y * (23. / 48.) + r
        }));
        edges.extend([[a, mid], [mid, b]]);
    }
    if vertices.iter().flatten().any(|v| !v.is_finite()) {
        return Err("subdivision coordinate overflow".into());
    }
    Ok(Mesh {
        imported_uvs: None,
        material: mesh.material.clone(),
        modifiers: mesh.modifiers.clone(),
        location_curves: mesh.location_curves.clone(),
        translation_keys: mesh.translation_keys.clone(),
        parent_matrix: mesh.parent_matrix.clone(),
        rotation_scale: mesh.rotation_scale.clone(),
        vertices,
        faces,
        edges,
    })
}
