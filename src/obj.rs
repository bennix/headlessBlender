use crate::{Mesh, Scene, insert};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct UvLayer {
    faces: Vec<Vec<usize>>,
    pub(super) layers: Vec<(String, Vec<[f64; 2]>)>,
}
impl UvLayer {
    pub(super) fn new(faces: &[Vec<usize>], layers: Vec<(String, Vec<[f64; 2]>)>) -> Self {
        Self {
            faces: faces.to_vec(),
            layers,
        }
    }
    pub(super) fn for_faces(
        &self,
        faces: &[Vec<usize>],
    ) -> Option<std::borrow::Cow<'_, [[f64; 2]]>> {
        self.reorder(faces, &self.layers.first()?.1)
    }
    pub(super) fn reorder<'a>(
        &self,
        faces: &[Vec<usize>],
        coords: &'a [[f64; 2]],
    ) -> Option<std::borrow::Cow<'a, [[f64; 2]]>> {
        if self.faces == faces {
            return Some(std::borrow::Cow::Borrowed(coords));
        }
        if self.faces.len() != faces.len() {
            return None;
        }
        let mut reordered = Vec::with_capacity(coords.len());
        let mut offset = 0;
        for (before, after) in self.faces.iter().zip(faces) {
            if before == after {
                reordered.extend_from_slice(&coords[offset..offset + before.len()]);
            } else {
                if before.len() != after.len() {
                    return None;
                }
                let start = before.iter().position(|v| v == &after[0])?;
                let n = before.len();
                let forward = (0..n).all(|i| after[i] == before[(start + i) % n]);
                if !forward && !(0..n).all(|i| after[i] == before[(start + n - i) % n]) {
                    return None;
                }
                reordered.extend((0..n).map(|i| {
                    coords[offset
                        + if forward {
                            (start + i) % n
                        } else {
                            (start + n - i) % n
                        }]
                }));
            }
            offset += before.len();
        }
        Some(std::borrow::Cow::Owned(reordered))
    }
}
#[derive(Default)]
struct Object {
    corner_uvs: Vec<[f64; 2]>,
    has_uv: bool,
    declared: Vec<usize>,
    edges: Vec<[usize; 2]>,
    faces: Vec<Vec<usize>>,
}

fn obj_index(token: &str, count: usize, kind: &str) -> Result<usize, String> {
    let raw = token
        .parse::<isize>()
        .map_err(|_| format!("invalid {kind} index"))?;
    let index = if raw < 0 {
        count.checked_add_signed(raw)
    } else {
        (raw as usize).checked_sub(1)
    };
    index
        .filter(|&i| i < count)
        .ok_or_else(|| format!("{kind} index out of bounds"))
}

pub(super) fn import(scene: &mut Scene, text: &str) -> Result<Value, String> {
    read(scene, text.as_bytes())
}

pub(super) fn read(scene: &mut Scene, reader: impl std::io::BufRead) -> Result<Value, String> {
    let mut points = Vec::new();
    let mut texcoords = Vec::new();
    let mut objects = BTreeMap::<String, Object>::new();
    let mut name = String::from("Object");
    let mut preamble = true;
    let mut preamble_points = Vec::new();
    let mut lines = reader.lines().enumerate();
    while let Some((i, first)) = lines.next() {
        let mut record = String::new();
        let mut physical = first.map_err(|e| format!("OBJ line {}: {e}", i + 1))?;
        loop {
            let content = physical.split('#').next().unwrap_or("").trim_end();
            if let Some(prefix) = content.strip_suffix('\\') {
                record.push_str(prefix);
                record.push(' ');
                let (next, line) = lines
                    .next()
                    .ok_or_else(|| format!("OBJ line {}: unfinished continuation", i + 1))?;
                physical = line.map_err(|e| format!("OBJ line {}: {e}", next + 1))?;
            } else {
                record.push_str(content);
                break;
            }
        }
        let line = record.trim();
        let mut fields = line.split_whitespace();
        let Some(kind) = fields.next() else { continue };
        let location = |msg: String| format!("OBJ line {}: {msg}", i + 1);
        match kind {
            "o" => {
                name = line[1..].trim().to_owned();
                if name.is_empty() {
                    return Err(location("missing object name".into()));
                }
                objects.entry(name.clone()).or_default();
                preamble = false;
            }
            "v" => {
                let mut point = [0.; 3];
                for axis in &mut point {
                    *axis = fields
                        .next()
                        .and_then(|s| s.parse::<f64>().ok())
                        .filter(|x| x.is_finite())
                        .ok_or_else(|| location("invalid position".into()))?;
                }
                // Blender uses XYZ directly for mesh vertices with an optional OBJ weight.
                if let Some(weight) = fields.next() {
                    if fields.next().is_some() {
                        return Err(location("unsupported extra vertex attributes".into()));
                    }
                    weight
                        .parse::<f64>()
                        .ok()
                        .filter(|w| w.is_finite())
                        .ok_or_else(|| location("invalid vertex weight".into()))?;
                }
                if preamble {
                    preamble_points.push(points.len());
                } else {
                    objects
                        .entry(name.clone())
                        .or_default()
                        .declared
                        .push(points.len());
                }
                points.push(point);
            }
            "vt" => {
                let mut uv = [0.; 2];
                let mut values = fields.map(|s| {
                    s.parse::<f64>()
                        .ok()
                        .filter(|v| v.is_finite())
                        .ok_or_else(|| location("invalid texture coordinate".into()))
                });
                uv[0] = values
                    .next()
                    .ok_or_else(|| location("missing texture coordinate".into()))??;
                if let Some(v) = values.next() {
                    uv[1] = v?;
                }
                if let Some(w) = values.next() {
                    w?;
                }
                if values.next().is_some() {
                    return Err(location("too many texture coordinate components".into()));
                }
                texcoords.push(uv);
            }
            "p" | "f" | "l" => {
                if kind == "f" {
                    let obj = objects.entry(name.clone()).or_default();
                    for corner in fields.clone() {
                        let uv = match corner.split('/').nth(1).filter(|s| !s.is_empty()) {
                            Some(token) => {
                                obj.has_uv = true;
                                texcoords[obj_index(token, texcoords.len(), "texture")
                                    .map_err(location)?]
                            }
                            None => [0.; 2],
                        };
                        obj.corner_uvs.push(uv);
                    }
                }
                let indices = fields
                    .map(|t| obj_index(t.split('/').next().unwrap_or(""), points.len(), "position"))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(location)?;
                if kind == "p" {
                    if indices.is_empty() {
                        return Err(location("point record needs a vertex".into()));
                    }
                    objects
                        .entry(name.clone())
                        .or_default()
                        .declared
                        .extend(indices);
                    continue;
                }
                if kind == "l" {
                    if indices.len() < 2 {
                        return Err(location("polyline needs two vertices".into()));
                    }
                    objects
                        .entry(name.clone())
                        .or_default()
                        .edges
                        .extend(indices.windows(2).map(|w| [w[0], w[1]]));
                    continue;
                }
                if indices.len() < 3 {
                    return Err(location("face needs at least three corners".into()));
                }
                objects.entry(name.clone()).or_default().faces.push(indices);
            }
            "g" | "vn" | "s" | "mtllib" | "usemtl" => {}
            other => return Err(location(format!("unsupported OBJ record {other}"))),
        }
    }
    // Vertices preceding any object declaration can be shared by several objects.
    let used: BTreeSet<_> = objects
        .values()
        .flat_map(|o| {
            o.faces
                .iter()
                .flatten()
                .chain(o.edges.iter().flatten())
                .chain(o.declared.iter())
                .copied()
        })
        .collect();
    for i in preamble_points {
        if !used.contains(&i) {
            objects.entry("Object".into()).or_default().declared.push(i);
        }
    }
    if objects.is_empty() {
        return Err("OBJ contains no geometry or objects".into());
    }
    let mut imported = Scene::new();
    let mut corner_uvs = BTreeMap::new();
    for (name, object) in objects {
        if scene.contains_key(&name) {
            return Err(format!("object already exists: {name}"));
        }

        let indices: BTreeSet<_> = object
            .declared
            .into_iter()
            .chain(object.edges.iter().flatten().copied())
            .chain(object.faces.iter().flatten().copied())
            .collect();
        let vertices = indices.iter().map(|&i| points[i]).collect();
        let local: BTreeMap<_, _> = indices
            .into_iter()
            .enumerate()
            .map(|(i, global)| (global, i))
            .collect();
        let faces: Vec<Vec<usize>> = object
            .faces
            .into_iter()
            .map(|face| face.into_iter().map(|i| local[&i]).collect())
            .collect();
        let edges = object
            .edges
            .into_iter()
            .map(|[a, b]| [local[&a], local[&b]])
            .collect();
        let imported_uvs = object.has_uv.then(|| {
            corner_uvs.insert(name.clone(), object.corner_uvs.clone());
            std::sync::Arc::new(UvLayer {
                faces: faces.clone(),
                layers: vec![("UVMap".into(), object.corner_uvs)],
            })
        });
        insert(
            &mut imported,
            name,
            Mesh {
                imported_uvs,
                material: None,
                modifiers: vec![],
                location_curves: None,
                translation_keys: vec![],
                parent_matrix: None,
                rotation_scale: None,
                vertices,
                faces,
                edges,
            },
        )?;
    }
    let mut names = json!({"objects":imported.keys().collect::<Vec<_>>()});
    if !corner_uvs.is_empty() {
        names["corner_uvs"] = json!(corner_uvs);
    }
    scene.append(&mut imported);
    Ok(names)
}

pub(super) fn write_scene(
    scene: &Scene,
    frame: f64,
    corner_uvs: &BTreeMap<String, Vec<[f64; 2]>>,
    out: &mut impl std::io::Write,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(name) = corner_uvs.keys().find(|name| !scene.contains_key(*name)) {
        return Err(format!("unknown UV object {name}").into());
    }
    let mut offset = 1;
    let mut uv_index = 1;
    for (name, mesh) in scene {
        let mesh = mesh.at_frame(frame, false)?;
        writeln!(out, "o {name}")?;
        for [x, y, z] in &mesh.vertices {
            writeln!(out, "v {x} {y} {z}")?;
        }
        let uvs = corner_uvs
            .get(name)
            .map(|v| std::borrow::Cow::Borrowed(v.as_slice()))
            .or_else(|| mesh.imported_uvs.as_ref()?.for_faces(&mesh.faces));
        if let Some(uvs) = uvs.as_deref() {
            if uvs.len() != mesh.faces.iter().map(Vec::len).sum::<usize>() {
                return Err(
                    format!("UV count differs from evaluated corner count for {name}").into(),
                );
            }
            for [u, v] in uvs {
                if !u.is_finite() || !v.is_finite() {
                    return Err("invalid UV coordinate".into());
                }
                writeln!(out, "vt {u} {v}")?;
            }
        }
        if !mesh.edges.is_empty() {
            let face_edges = mesh.face_edge_counts();
            for &[a, b] in &mesh.edges {
                if !face_edges.contains_key(&(a.min(b), a.max(b))) {
                    writeln!(out, "l {} {}", a + offset, b + offset)?;
                }
            }
        }
        for face in &mesh.faces {
            write!(out, "f")?;
            for index in face {
                if uvs.is_some() {
                    write!(out, " {}/{}", index + offset, uv_index)?;
                    uv_index += 1;
                } else {
                    write!(out, " {}", index + offset)?;
                }
            }
            writeln!(out)?;
        }
        offset += mesh.vertices.len();
    }
    Ok(())
}

pub(super) fn export_file(
    scene: &Scene,
    path: &std::path::Path,
    frame: f64,
    corner_uvs: &BTreeMap<String, Vec<[f64; 2]>>,
) -> Result<Value, String> {
    use std::io::Write;
    let dest = std::path::absolute(path).map_err(|e| e.to_string())?;
    let mut temp =
        tempfile::NamedTempFile::new_in(dest.parent().ok_or("missing output directory")?)
            .map_err(|e| e.to_string())?;
    {
        let mut writer = std::io::BufWriter::new(temp.as_file_mut());
        write_scene(scene, frame, corner_uvs, &mut writer).map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;
    }
    temp.persist_noclobber(&dest).map_err(|e| e.to_string())?;
    Ok(json!({"path":dest,"objects":scene.len(),"frame":frame}))
}
