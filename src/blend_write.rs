// Blender 5.1, little-endian BHead (32 bytes). All offsets in this module refer
// exclusively to scene51.blend.gz, never to files provided by a caller.
// Fixture: factory empty scene with one identity Object, one triangle and UVMap.
// Keep its screens, scene defaults and SDNA, replace the collection links,
// object IDs, mesh IDs, attribute descriptors, arrays and polygon offsets.
use crate::{Mesh, Scene};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Read,
};

const LINK: usize = 348568;
const OBJECT: usize = 348632;
const MESH: usize = 349952;
const ATTR: usize = 352020;
const DNA: usize = 353013;
fn word(b: &mut [u8], i: usize, v: u64) {
    b[i..i + 8].copy_from_slice(&v.to_le_bytes());
}
fn size(b: &mut [u8], i: usize, n: usize) -> Result<(), String> {
    b[i..i + 4].copy_from_slice(
        &i32::try_from(n)
            .map_err(|_| "mesh exceeds Blender index range")?
            .to_le_bytes(),
    );
    Ok(())
}
fn id(b: &mut [u8], address: u64, name: &str) {
    word(b, 8, address);
    b[74..74 + 256].fill(0);
    b[74..74 + name.len()].copy_from_slice(name.as_bytes());
}
fn floats(values: impl Iterator<Item = f64>) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    for x in values {
        let x = x as f32;
        if !x.is_finite() {
            return Err("coordinate exceeds Float32 range".into());
        }
        bytes.extend(x.to_le_bytes())
    }
    Ok(bytes)
}
fn indices(values: impl Iterator<Item = usize>) -> Vec<u8> {
    values.flat_map(|v| (v as u32).to_le_bytes()).collect()
}

fn string_block(out: &mut Vec<u8>, header: &[u8], name: &str, address: Option<u64>) {
    let mut block = header.to_vec();
    if let Some(id) = address {
        word(&mut block, 8, id)
    }
    word(&mut block, 16, (name.len() + 1) as u64);
    out.extend(block);
    out.extend_from_slice(name.as_bytes());
    out.push(0);
}

fn mesh_blocks(
    seed: &[u8],
    out: &mut Vec<u8>,
    addr: u64,
    name: &str,
    m: &Mesh,
    slot: Option<&[u8]>,
    uv: Option<&BTreeMap<String, Vec<[f64; 2]>>>,
) -> Result<(), String> {
    let mut edges = Vec::new();
    let mut slots = BTreeMap::new();
    let mut edge = |a: usize, b: usize| {
        *slots.entry((a.min(b), a.max(b))).or_insert_with(|| {
            edges.push([a, b]);
            edges.len() - 1
        })
    };
    for &[a, b] in &m.edges {
        edge(a, b);
    }
    let mut corner_edges = vec![];
    let mut offsets = vec![0];
    for f in &m.faces {
        if f.len() < 3 || f.iter().copied().collect::<BTreeSet<_>>().len() != f.len() {
            return Err("invalid or repeated face vertex".into());
        }
        for (&a, &b) in f.iter().zip(f.iter().cycle().skip(1)) {
            corner_edges.push(edge(a, b));
        }
        offsets.push(corner_edges.len());
    }
    let corners = corner_edges.len();
    let mut maps = Vec::new();
    if let Some(layers) = &m.imported_uvs {
        for (name, coords) in &layers.layers {
            if let Some(values) = layers.reorder(&m.faces, coords) {
                maps.push((name.as_str(), values))
            }
        }
    }
    if let Some(overrides) = uv {
        for (name, coords) in overrides {
            let value = std::borrow::Cow::Borrowed(coords.as_slice());
            if let Some((_, prev)) = maps.iter_mut().find(|(k, _)| *k == name) {
                *prev = value;
            } else {
                maps.push((name.as_str(), value));
            }
        }
    }
    for (name, coords) in &maps {
        if name.is_empty()
            || name.starts_with('.')
            || name.len() > 255
            || name.contains('\0')
            || *name == "position"
        {
            return Err(format!("invalid UV layer name: {name}"));
        }
        if corners == 0 || coords.len() != corners {
            return Err(format!(
                "UV count differs from evaluated corner count for {name}"
            ));
        }
    }
    let mut record = seed[MESH..351944].to_vec();
    id(&mut record, addr, name);
    for (i, n) in [m.vertices.len(), edges.len(), m.faces.len(), corners]
        .into_iter()
        .enumerate()
    {
        size(&mut record, 464 + 4 * i, n)?;
    }
    if corners == 0 {
        word(&mut record, 480, 0);
    }
    if maps.is_empty() {
        word(&mut record, 1616, 0);
        word(&mut record, 1624, 0);
    }
    let mut attributes = Vec::new();
    let mut data = Vec::new();
    // Each tuple identifies the name, raw data and AttributeArray blocks.
    // Local DATA addresses are scoped to one mesh, so we reuse the fixture's
    // name and array pointers and preserve the original descriptor type tags.
    let layouts = [
        (352172, 352213, 352281),
        (352345, 352390, 352434),
        (352498, 352543, 352587),
        (352651, 352695, 352751),
    ];
    let counts = [m.vertices.len(), corners, corners, edges.len()];
    for (i, ((start, raw, descriptor), count)) in layouts.into_iter().zip(counts).enumerate() {
        if count == 0 {
            continue;
        }
        let field = ATTR + 32 + i * 24;
        attributes.extend_from_slice(&seed[field..field + 24]);
        let values = match i {
            0 => floats(m.vertices.iter().flatten().copied())?,
            1 => indices(m.faces.iter().flatten().copied()),
            2 => indices(corner_edges.iter().copied()),
            _ => indices(edges.iter().flatten().copied()),
        };
        let mut header = seed[start..raw + 32].to_vec();
        word(&mut header, raw - start + 16, values.len() as u64);
        data.extend(header);
        data.extend(values);
        let mut array = seed[descriptor..descriptor + 64].to_vec();
        word(&mut array, 48, count as u64);
        data.extend(array);
    }
    // Every extra Float2 layer needs distinct name, array, raw and sharing IDs.
    for (i, (layer, coords)) in maps.iter().enumerate() {
        let base = 0x4000_0000_0000_0000u64 + i as u64 * 64;
        let mut attr = seed[352148..352172].to_vec();
        word(&mut attr, 0, base);
        word(&mut attr, 16, base + 8);
        attributes.extend(attr);
        string_block(&mut data, &seed[352815..352847], layer, Some(base));
        let mut raw = seed[352853..352885].to_vec();
        word(&mut raw, 8, base + 16);
        word(&mut raw, 16, (corners * 8) as u64);
        data.extend(raw);
        data.extend(floats(coords.iter().flatten().copied())?);
        let mut descriptor = seed[352909..352973].to_vec();
        word(&mut descriptor, 8, base + 8);
        word(&mut descriptor, 32, base + 16);
        word(&mut descriptor, 40, base + 24);
        word(&mut descriptor, 48, corners as u64);
        data.extend(descriptor);
    }
    size(&mut record, 496, attributes.len() / 24)?;
    if attributes.is_empty() {
        word(&mut record, 488, 0);
    }
    if let Some(slot) = slot {
        record[456..464].copy_from_slice(&slot[8..16]);
        record[1650..1652].copy_from_slice(&1u16.to_le_bytes());
    }
    out.extend(record);
    if let Some(slot) = slot {
        out.extend_from_slice(slot);
    }
    if let Some((active, _)) = maps.first() {
        for start in [351944, 351982] {
            string_block(out, &seed[start..start + 32], active, None)
        }
    }
    if !attributes.is_empty() {
        let mut header = seed[ATTR..ATTR + 32].to_vec();
        word(&mut header, 16, attributes.len() as u64);
        word(&mut header, 24, (attributes.len() / 24) as u64);
        out.extend(header);
        out.extend(attributes);
        out.extend(data);
    }
    if corners > 0 {
        let mut header = seed[352973..352973 + 32].to_vec();
        word(&mut header, 16, (offsets.len() * 4) as u64);
        out.extend(header);
        out.extend(indices(offsets.into_iter()));
    }
    Ok(())
}

pub fn export(
    scene: &Scene,
    path: &str,
    frame: f64,
    uv_maps: &BTreeMap<String, BTreeMap<String, Vec<[f64; 2]>>>,
    compress: bool,
    materials: &BTreeMap<String, crate::studio::Finish>,
) -> Result<serde_json::Value, String> {
    if scene.is_empty() {
        return Err("no objects to export".into());
    }
    if uv_maps.keys().any(|k| !scene.contains_key(k)) {
        return Err("unknown UV object".into());
    }
    for (name, m) in materials {
        if !scene.contains_key(name) {
            return Err(format!("unknown material object {name}"));
        }
        m.validate(name)?;
    }
    let mut prototype = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!("material51.gz")[..])
        .read_to_end(&mut prototype)
        .map_err(|e| e.to_string())?;
    let material_id = |i: usize| 0x6000_0000_0000_0000u64 + i as u64 * 1024;
    let mut seed = Vec::new();
    flate2::read::GzDecoder::new(&include_bytes!("scene51.blend.gz")[..])
        .read_to_end(&mut seed)
        .map_err(|e| e.to_string())?;
    let mut out = seed[..LINK].to_vec();
    // Blender resolves saved pointers by equality. Allocate disjoint ranges
    // for collection links, objects and mesh IDs, including the view layer base.
    let link = |i: usize| 0x1000_0000_0000_0000u64 + i as u64 * 64;
    let object = |i: usize| 0x2000_0000_0000_0000u64 + i as u64 * 2048;
    let mesh = |i: usize| 0x3000_0000_0000_0000u64 + i as u64 * 2048;
    word(&mut out, 346672, object(0));
    word(&mut out, 348464, link(0));
    word(&mut out, 348472, link(scene.len() - 1));
    for i in 0..scene.len() {
        let mut entry = seed[LINK..OBJECT].to_vec();
        word(&mut entry, 8, link(i));
        if i + 1 < scene.len() {
            word(&mut entry, 32, link(i + 1))
        }
        if i > 0 {
            word(&mut entry, 40, link(i - 1))
        }
        word(&mut entry, 48, object(i));
        out.extend(entry);
    }
    for (i, name) in scene.keys().enumerate() {
        if name.len() > 255 {
            return Err(format!("object name exceeds 255 UTF-8 bytes: {name}"));
        }
        let mut ob = seed[OBJECT..MESH].to_vec();
        id(&mut ob, object(i), name);
        word(&mut ob, 584, mesh(i));
        if materials.contains_key(name) {
            // Object material overrides and per-slot assignment flags.
            ob[744..752].copy_from_slice(&prototype[8..16]);
            ob[752..760].copy_from_slice(&prototype[48..56]);
            word(&mut ob, 760, 0x100000001);
            ob.extend_from_slice(&prototype[..73]);
        }
        out.extend(ob);
    }
    for (i, (name, m)) in scene.iter().enumerate() {
        let evaluated = m.at_frame(frame, false)?;
        let slot = materials.contains_key(name).then(|| {
            let mut block = prototype[73..113].to_vec();
            word(&mut block, 8, 0x5000_0000_0000_0000);
            word(&mut block, 32, material_id(i));
            block
        });
        mesh_blocks(
            &seed,
            &mut out,
            mesh(i),
            name,
            &evaluated,
            slot.as_deref(),
            uv_maps.get(name),
        )
        .map_err(|e| format!("{name}: {e}"))?;
    }
    // material51.gz contains two object DATA blocks, one mesh slot and the
    // Blender 5.1 default Principled BSDF / Material Output tree, in that order.
    for (i, name) in scene.keys().enumerate() {
        if let Some(m) = materials.get(name) {
            let mut ma = prototype[113..].to_vec();
            id(&mut ma, material_id(i), name);
            let mut set = |at: usize, x: f32| ma[at..at + 4].copy_from_slice(&x.to_le_bytes());
            for (j, &x) in m.color.iter().enumerate() {
                for off in [452, 2328, 17080] {
                    set(off + j * 4, x);
                }
            }
            let roughness = (1. - m.gloss).max(0.035);
            set(496, roughness);
            set(500, m.metal);
            set(2876, m.metal);
            set(3420, roughness);
            set(12172, m.transmission);
            set(12716, m.gloss * (1. - m.metal));
            set(17628, m.emission);
            out.extend(ma);
        }
    }
    out.extend_from_slice(&seed[DNA..]);
    let bytes = if compress {
        zstd::stream::encode_all(out.as_slice(), 3).map_err(|e| e.to_string())?
    } else {
        out
    };
    crate::blend_mesh::save(path, &bytes)?;
    Ok(
        serde_json::json!({"path":path,"objects":scene.len(),"frame":frame,"compressed":compress,"mode":"evaluated_meshes"}),
    )
}
