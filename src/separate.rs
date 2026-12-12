use crate::{Scene, modifiers::Modifier};
use serde_json::{Value, json};

pub(super) fn loose(scene: &mut Scene, name: String) -> Result<Value, String> {
    let source = scene.get(&name).ok_or("unknown object")?;
    let mut neighbors = vec![Vec::new(); source.vertices.len()];
    for (a, b) in source.unique_edges() {
        neighbors[a].push(b);
        neighbors[b].push(a);
    }
    let mut groups = vec![usize::MAX; neighbors.len()];
    let mut count = 0;
    for first in 0..groups.len() {
        if groups[first] != usize::MAX {
            continue;
        }
        groups[first] = count;
        let mut pending = vec![first];
        while let Some(i) = pending.pop() {
            for &j in &neighbors[i] {
                if groups[j] == usize::MAX {
                    groups[j] = count;
                    pending.push(j);
                }
            }
        }
        count += 1;
    }
    if count <= 1 {
        return Ok(json!({"objects":[name]}));
    }
    let mut source = scene.remove(&name).unwrap();
    let vertices = std::mem::take(&mut source.vertices);
    let edges = std::mem::take(&mut source.edges);
    let faces = std::mem::take(&mut source.faces);
    let mut parts = vec![source; count];
    let mut local = vec![0; groups.len()];
    for (i, p) in vertices.into_iter().enumerate() {
        let part = &mut parts[groups[i]];
        local[i] = part.vertices.len();
        part.vertices.push(p);
    }
    for [a, b] in edges {
        parts[groups[a]].edges.push([local[a], local[b]]);
    }
    for mut face in faces {
        let group = groups[face[0]];
        for v in &mut face {
            *v = local[*v];
        }
        parts[group].faces.push(face);
    }
    let base = name
        .rsplit_once('.')
        .filter(|(_, suffix)| suffix.len() >= 3 && suffix.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name.as_str(), |(base, _)| base);
    let mut suffix = 1;
    let mut names = Vec::with_capacity(count);
    for (group, mut part) in parts.into_iter().enumerate() {
        for modifier in &mut part.modifiers {
            if let Modifier::Build { edge_order, .. } | Modifier::Weld { edge_order, .. } = modifier
            {
                edge_order.retain_mut(|edge| {
                    if edge.iter().all(|&v| groups.get(v) == Some(&group)) {
                        *edge = edge.map(|v| local[v]);
                        true
                    } else {
                        false
                    }
                });
            }
        }
        let key = if group == 0 {
            name.clone()
        } else {
            loop {
                let candidate = format!("{base}.{suffix:03}");
                suffix += 1;
                if !scene.contains_key(&candidate) {
                    break candidate;
                }
            }
        };
        scene.insert(key.clone(), part);
        names.push(key);
    }
    Ok(json!({"objects":names}))
}
