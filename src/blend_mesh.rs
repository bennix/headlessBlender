use crate::Mesh;
use blend::{Blend, Instance};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read};

fn open_reader(path: &str) -> Result<Box<dyn Read>, String> {
    let input = std::fs::File::open(path).map_err(|e| format!("cannot open blend file: {e}"))?;
    let mut input = BufReader::new(input);
    let header = input.fill_buf().map_err(|e| e.to_string())?;
    let reader: Box<dyn Read> = match header {
        [0x1f, 0x8b, ..] => Box::new(flate2::read::MultiGzDecoder::new(input)),
        [0x28, 0xb5, 0x2f, 0xfd, ..] | [0x50..=0x5f, 0x2a, 0x4d, 0x18, ..] => {
            Box::new(zstd::stream::Decoder::with_buffer(input).map_err(|e| e.to_string())?)
        }
        _ => Box::new(input),
    };
    Ok(reader)
}

fn with_file<T>(
    path: &str,
    operation: impl FnOnce(Blend) -> Result<T, String> + std::panic::UnwindSafe,
) -> Result<T, String> {
    // The dynamic DNA accessors can panic on an incompatible field type.
    std::panic::catch_unwind(|| {
        let reader = open_reader(path)?;
        let file = Blend::new(reader).map_err(|e| format!("cannot open blend file: {e:?}"))?;
        operation(file)
    })
    .map_err(|_| "invalid or unsupported blend mesh layout".to_string())?
}

fn id_name(mesh: &Instance<'_>, prefix: &[u8; 2]) -> Result<String, String> {
    let raw = mesh.get("id").get_u8_vec("name");
    let bytes = raw.split(|&b| b == 0).next().unwrap_or_default();
    let name = bytes.strip_prefix(prefix).ok_or("invalid mesh ID")?;
    String::from_utf8(name.to_vec()).map_err(|_| "invalid UTF-8 mesh name".into())
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TreeOwner {
    NodeGroup,
    Material,
}

fn list_items<'a>(owner: &Instance<'a>, field: &str) -> Result<Vec<Instance<'a>>, String> {
    if !has_pointer(&owner.get(field), "first") {
        return Ok(Vec::new());
    }
    let mut seen = BTreeSet::new();
    let mut items = Vec::new();
    for item in owner.get_iter(field) {
        if !seen.insert(item.memory_address()) {
            return Err(format!("cycle in {field} list"));
        }
        items.push(item);
    }
    Ok(items)
}

fn action_curves<'a>(
    action: &Instance<'a>,
    animation: &Instance<'a>,
) -> Result<Vec<Instance<'a>>, String> {
    if !has_pointer(action, "layer_array") {
        return if action.fields.contains_key("curves") {
            list_items(action, "curves")
        } else {
            Ok(Vec::new())
        };
    }
    if action.get_i32("layer_array_num") != 1 {
        return Err("multiple action layers unsupported".into());
    }
    let layer = action
        .get_iter("layer_array")
        .next()
        .ok_or("missing action layer")?;
    if layer.get_i32("strip_array_num") == 0 {
        return Ok(Vec::new());
    }
    if layer.get_i32("strip_array_num") != 1 || layer.get_f32("influence") != 1. {
        return Err("unsupported strip count or layer influence".into());
    }
    let strip = layer
        .get_iter("strip_array")
        .next()
        .ok_or("missing action strip")?;
    if strip.get_u8("strip_type") != 0
        || strip.get_f32("frame_offset") != 0.
        || strip.get_f32("frame_start") != f32::NEG_INFINITY
        || strip.get_f32("frame_end") != f32::INFINITY
    {
        return Err("unsupported strip type or timing".into());
    }
    let index = usize::try_from(strip.get_i32("data_index")).map_err(|_| "invalid strip index")?;
    let data = action
        .get_iter("strip_keyframe_data_array")
        .nth(index)
        .ok_or("missing strip data")?;
    if has_pointer(&data, "channelbag_array") {
        for bag in data.get_iter("channelbag_array") {
            if bag.get_i32("slot_handle") == animation.get_i32("slot_handle")
                && has_pointer(&bag, "fcurve_array")
            {
                return Ok(bag.get_iter("fcurve_array").collect());
            }
        }
    }
    Ok(Vec::new())
}

fn socket_default(socket: &Instance<'_>) -> Result<Option<serde_json::Value>, String> {
    use serde_json::json;
    if !has_pointer(socket, "default_value") {
        return Ok(None);
    }
    let data = socket.get("default_value");
    let value = match data.type_name.as_str() {
        "bNodeSocketValueFloat" => json!(data.get_f32("value")),
        "bNodeSocketValueInt" | "bNodeSocketValueMenu" => json!(data.get_i32("value")),
        "bNodeSocketValueBoolean" => json!(data.get_u8("value") != 0),
        "bNodeSocketValueRGBA" => json!(data.get_f32_vec("value")),
        "bNodeSocketValueRotation" => json!(data.get_f32_vec("value_euler")),
        "bNodeSocketValueVector" => {
            let mut coords = data.get_f32_vec("value");
            if data.fields.contains_key("dimensions") {
                let count = data.get_i32("dimensions");
                if !(2..=4).contains(&count) || count as usize > coords.len() {
                    return Err("invalid vector socket dimensions".into());
                }
                coords.truncate(count as usize);
            }
            json!(coords)
        }
        "bNodeSocketValueString" => json!(data.get_string("value")),
        ty => {
            let code = match ty {
                "bNodeSocketValueObject" => b"OB",
                "bNodeSocketValueImage" => b"IM",
                "bNodeSocketValueCollection" => b"GR",
                "bNodeSocketValueTexture" => b"TE",
                "bNodeSocketValueMaterial" => b"MA",
                "bNodeSocketValueFont" => b"VF",
                "bNodeSocketValueScene" => b"SC",
                "bNodeSocketValueText" => b"TX",
                "bNodeSocketValueMask" => b"MS",
                "bNodeSocketValueSound" => b"SO",
                _ => return Ok(None),
            };
            if has_pointer(&data, "value") {
                json!(id_name(&data.get("value"), code)?)
            } else {
                serde_json::Value::Null
            }
        }
    };
    Ok(Some(value))
}

pub fn read_node_tree(
    path: &str,
    name: &str,
    owner: TreeOwner,
) -> Result<serde_json::Value, String> {
    with_file(path, |file| {
        let code = match owner {
            TreeOwner::NodeGroup => b"NT",
            TreeOwner::Material => b"MA",
        };
        for block in file.instances_with_code(*code) {
            if id_name(&block, code)? != name {
                continue;
            }
            let tree = match owner {
                TreeOwner::NodeGroup => block,
                TreeOwner::Material if has_pointer(&block, "nodetree") => block.get("nodetree"),
                TreeOwner::Material => return Err("material has no node tree".into()),
            };
            return decode_tree(tree, name);
        }
        Err(format!("unknown node tree owner {name}"))
    })
}

fn decode_tree(tree: Instance<'_>, name: &str) -> Result<serde_json::Value, String> {
    use serde_json::json;
    let mut nodes = Vec::new();
    let mut endpoints = BTreeMap::new();
    for node in list_items(&tree, "nodes")? {
        let node_name = node.get_string("name");
        let mut sockets = |field| -> Result<Vec<_>, String> {
            let mut entries = Vec::new();
            for socket in list_items(&node, field)? {
                let identifier = socket.get_string("identifier");
                endpoints.insert(
                    socket.memory_address(),
                    json!({"node":node_name,"socket":identifier,"index":entries.len()}),
                );
                let mut info = json!({"identifier":identifier,"name":socket.get_string("name"),"type":socket.get_string("idname")});
                if let Some(value) = socket_default(&socket)? {
                    info["default_value"] = value;
                }
                entries.push(info);
            }
            Ok(entries)
        };
        let ty = node.get_string("idname");
        let mut entry = json!({"name":node_name,"type":ty,"inputs":sockets("inputs")?,"outputs":sockets("outputs")?,"mute":node.get_i32("flag") & (1<<9)!=0});
        if ty == "FunctionNodeInputBool" && has_pointer(&node, "storage") {
            entry["boolean"] = json!(node.get("storage").get_u8("boolean") != 0);
        }
        if ty == "FunctionNodeInputInt" && has_pointer(&node, "storage") {
            entry["integer"] = json!(node.get("storage").get_i32("integer"));
        }
        if ty == "FunctionNodeInputColor" && has_pointer(&node, "storage") {
            entry["color"] = json!(node.get("storage").get_f32_vec("color"));
        }
        if ty == "FunctionNodeInputVector" && has_pointer(&node, "storage") {
            entry["vector"] = json!(node.get("storage").get_f32_vec("vector"));
        }
        if ty == "GeometryNodeTriangulate" {
            entry["legacy_quad_method"] = json!(node.get_i16("custom1"));
            entry["legacy_ngon_method"] = json!(node.get_i16("custom2"));
        }
        if ty == "GeometryNodeMergeByDistance" && has_pointer(&node, "storage") {
            entry["legacy_merge_mode"] = json!(node.get("storage").get_u8("mode"));
        }
        if ty == "GeometryNodeTransform" {
            entry["legacy_mode_id"] = json!(node.get_i16("custom1"));
        }
        if matches!(
            ty.as_str(),
            "ShaderNodeCombineColor" | "FunctionNodeCombineColor"
        ) && has_pointer(&node, "storage")
        {
            entry["color_mode_id"] = json!(node.get("storage").get_u8("mode"));
        }
        if ty == "ShaderNodeMapRange" && has_pointer(&node, "storage") {
            let settings = node.get("storage");
            entry["data_type_id"] = json!(settings.get_u8("data_type"));
            entry["interpolation_id"] = json!(settings.get_u8("interpolation_type"));
            entry["clamp"] = json!(settings.get_u8("clamp") != 0);
        }
        if ty == "ShaderNodeClamp" {
            entry["clamp_type_id"] = json!(node.get_i16("custom1"));
        }
        if ty == "ShaderNodeMath" {
            entry["operation_id"] = json!(node.get_i16("custom1"));
            entry["use_clamp"] = json!(node.get_i16("custom2") & 1 != 0);
        }
        if matches!(
            ty.as_str(),
            "GeometryNodeMeshCircle" | "GeometryNodeMeshLine"
        ) && has_pointer(&node, "storage")
        {
            let settings = node.get("storage");
            if ty == "GeometryNodeMeshCircle" {
                entry["fill_type_id"] = json!(settings.get_u8("fill_type"));
            } else {
                entry["mode_id"] = json!(settings.get_u8("mode"));
                entry["count_mode_id"] = json!(settings.get_u8("count_mode"));
            }
        }
        nodes.push(entry);
    }
    let mut links = Vec::new();
    for link in list_items(&tree, "links")? {
        let endpoint = |field| {
            endpoints
                .get(&link.get(field).memory_address())
                .ok_or("unknown link endpoint")
        };
        links.push(json!({"from":endpoint("fromsock")?,"to":endpoint("tosock")?,"mute":link.get_i32("flag") & (1<<4)!=0}));
    }
    Ok(json!({"name":name,"tree_type":tree.get_string("idname"),"nodes":nodes,"links":links}))
}

pub fn inspect(path: &str) -> Result<serde_json::Value, String> {
    use serde_json::json;
    with_file(path, |file| {
        let mut scenes = Vec::new();
        for scene in file.instances_with_code(*b"SC") {
            let camera = if has_pointer(&scene, "camera") {
                Some(id_name(&scene.get("camera"), b"OB")?)
            } else {
                None
            };
            scenes.push(json!({"name":id_name(&scene,b"SC")?,"camera":camera}));
        }
        let mut objects = Vec::new();
        for object in file.instances_with_code(*b"OB") {
            let type_id = object.get_i16("type");
            let (kind, code) = match type_id {
                0 => ("empty", None),
                1 => ("mesh", Some(b"ME")),
                2 => ("curve", Some(b"CU")),
                3 => ("surface", Some(b"CU")),
                4 => ("text", Some(b"CU")),
                5 => ("metaball", Some(b"MB")),
                10 => ("light", Some(b"LA")),
                11 => ("camera", Some(b"CA")),
                22 => ("lattice", Some(b"LT")),
                25 => ("armature", Some(b"AR")),
                12 => ("speaker", Some(b"SK")),
                13 => ("light_probe", Some(b"LP")),
                27 => ("curves", Some(b"CV")),
                28 => ("point_cloud", Some(b"PT")),
                29 => ("volume", Some(b"VO")),
                30 => ("grease_pencil", Some(b"GP")),
                _ => ("other", None),
            };
            let data = match code {
                Some(code) if has_pointer(&object, "data") => {
                    Some(id_name(&object.get("data"), code)?)
                }
                _ => None,
            };
            let parent = if has_pointer(&object, "parent") {
                Some(id_name(&object.get("parent"), b"OB")?)
            } else {
                None
            };
            objects.push(json!({"name":id_name(&object,b"OB")?,"type":kind,"type_id":type_id,"data":data,"parent":parent}));
        }
        let mut datablocks = BTreeMap::new();
        for (kind, code) in [
            ("meshes", b"ME"),
            ("lights", b"LA"),
            ("cameras", b"CA"),
            ("materials", b"MA"),
            ("node_groups", b"NT"),
            ("actions", b"AC"),
            ("armatures", b"AR"),
            ("collections", b"GR"),
            ("curves", b"CU"),
            ("hair_curves", b"CV"),
            ("images", b"IM"),
            ("textures", b"TE"),
            ("worlds", b"WO"),
            ("shape_keys", b"KE"),
            ("libraries", b"LI"),
            ("volumes", b"VO"),
            ("point_clouds", b"PT"),
            ("lattices", b"LT"),
            ("texts", b"TX"),
            ("sounds", b"SO"),
            ("speakers", b"SK"),
            ("metaballs", b"MB"),
            ("grease_pencils", b"GP"),
            ("light_probes", b"LP"),
            ("movie_clips", b"MC"),
            ("masks", b"MS"),
            ("fonts", b"VF"),
        ] {
            let mut names = file
                .instances_with_code(*code)
                .map(|data| id_name(&data, code))
                .collect::<Result<Vec<_>, _>>()?;
            names.sort();
            datablocks.insert(kind, names);
        }
        Ok(json!({"scenes":scenes,"objects":objects,"datablocks":datablocks}))
    })
}

fn mesh_block_groups(file: &mut Blend) -> Vec<Vec<blend::parsers::blend::Block>> {
    // Temporary DATA addresses can repeat under separate IDs in modern files.
    use blend::parsers::blend::Block;
    let blocks = std::mem::take(&mut file.blend.blocks);
    let mut groups = Vec::new();
    if file.blend.header.format == blend::parsers::blend::FileFormat::New {
        let mut active = false;
        for block in blocks {
            if !matches!(block, Block::Subsidiary { .. }) {
                active = matches!(&block,Block::Principal { code, .. } if code == b"ME");
                if active {
                    groups.push(Vec::new());
                }
            }
            if active {
                groups.last_mut().unwrap().push(block);
            }
        }
    } else {
        groups.push(blocks);
    }
    groups
}

fn with_mesh<T>(
    path: &str,
    datablock: &str,
    read: impl FnOnce(Instance<'_>) -> Result<T, String> + std::panic::UnwindSafe,
) -> Result<T, String> {
    with_file(path, |mut file| {
        for group in mesh_block_groups(&mut file) {
            file.blend.blocks = group;
            for mesh in file.instances_with_code(*b"ME") {
                if id_name(&mesh, b"ME")? == datablock {
                    return read(mesh);
                }
            }
        }
        Err(format!("unknown mesh datablock {datablock}"))
    })
}

pub fn read(path: &str, datablock: &str, preserve_edge_indices: bool) -> Result<Mesh, String> {
    with_mesh(path, datablock, |mesh| {
        decode_mesh_datablock(mesh, preserve_edge_indices)
    })
}

fn uv_layer<'a>(mesh: &Instance<'a>, name: &str) -> Result<Instance<'a>, String> {
    let layer = if mesh.fields.contains_key("attribute_storage") {
        let storage = mesh.get("attribute_storage");
        if !has_pointer(&storage, "dna_attributes") {
            return Err(format!("missing UV map {name}"));
        }
        let attr = storage
            .get_iter("dna_attributes")
            .find(|a| {
                let bytes = a.get_u8_vec("name");
                bytes.split(|&b| b == 0).next() == Some(name.as_bytes())
            })
            .ok_or_else(|| format!("missing UV map {name}"))?;
        if attr.get_i16("data_type") != 6 || attr.get_u8("domain") != 3 {
            return Err("expected corner Float2 attribute".into());
        }
        if attr.get_u8("storage_type") != 0 {
            return Err("unsupported UV storage".into());
        }
        attr.get("data")
    } else {
        let layer = attribute_layer(mesh, "ldata", name)?;
        if layer.get_i32("type") != 49 {
            return Err("expected corner Float2 layer".into());
        }
        layer
    };

    Ok(layer)
}
pub fn read_uv(path: &str, datablock: &str, name: &str) -> Result<serde_json::Value, String> {
    with_mesh(path, datablock, |mesh| {
        let count = usize::try_from(mesh.get_i32("totloop")).map_err(|_| "invalid corner count")?;
        let layer = uv_layer(&mesh, name)?;
        let coords = if count == 0 {
            vec![]
        } else {
            layer.get_f32_vec("data")
        };
        if coords.len() != 2 * count {
            return Err("UV coordinate count differs from corner count".into());
        }
        Ok(serde_json::json!({"domain":"CORNER","values":coords.as_chunks::<2>().0}))
    })
}

pub fn read_object(
    path: &str,
    name: &str,
    scene: Option<&str>,
    preserve_edge_indices: bool,
) -> Result<Mesh, String> {
    import_objects(path, Some(name), scene, preserve_edge_indices)?
        .remove(name)
        .ok_or_else(|| format!("unknown object {name}"))
}

fn local_transform(object: &Instance<'_>) -> Result<[[f64; 3]; 3], String> {
    let vector = |field: &str| -> Result<[f64; 3], String> {
        let p: [f32; 3] = object
            .get_f32_vec(field)
            .try_into()
            .map_err(|_| format!("invalid {field}"))?;
        if !p.iter().all(|v| v.is_finite()) {
            return Err(format!("nonfinite {field}"));
        }
        Ok(p.map(f64::from))
    };
    use glam::{DQuat, DVec3};
    let location =
        (DVec3::from_array(vector("loc")?) + DVec3::from_array(vector("dloc")?)).to_array();
    let rotation_part = |delta: bool| -> Result<DQuat, String> {
        match object.get_i16("rotmode") {
            mode @ 1..=6 => Ok(ordered_rotation(
                mode,
                vector(if delta { "drot" } else { "rot" })?,
            )),
            0 => {
                let [w, x, y, z]: [f32; 4] = object
                    .get_f32_vec(if delta { "dquat" } else { "quat" })
                    .try_into()
                    .map_err(|_| "invalid quaternion")?;
                let quat = DQuat::from_xyzw(x.into(), y.into(), z.into(), w.into());
                if !quat.is_finite() {
                    return Err("nonfinite quaternion".into());
                }
                Ok(if quat.length_squared() == 0. {
                    DQuat::IDENTITY
                } else {
                    quat.normalize()
                })
            }
            -1 => {
                let axis = DVec3::from_array(vector(if delta { "drotAxis" } else { "rotAxis" })?);
                let angle = f64::from(object.get_f32(if delta { "drotAngle" } else { "rotAngle" }));
                if !angle.is_finite() {
                    return Err("nonfinite axis angle".into());
                }
                Ok(axis
                    .try_normalize()
                    .map_or(DQuat::IDENTITY, |unit| DQuat::from_axis_angle(unit, angle)))
            }
            mode => Err(format!("unknown object rotation mode {mode}")),
        }
    };
    let rotation = xyz_angles(rotation_part(true)? * rotation_part(false)?);
    let base_scale = vector(if object.fields.contains_key("size") {
        "size"
    } else {
        "scale"
    })?;
    let scale = (DVec3::from_array(base_scale) * DVec3::from_array(vector("dscale")?)).to_array();
    Ok([location, rotation, scale])
}

pub fn read_camera(
    path: &str,
    name: &str,
    width: usize,
    height: usize,
) -> Result<serde_json::Value, String> {
    if width == 0 || height == 0 {
        return Err("camera output dimensions must be positive".into());
    }
    with_file(path, |mut file| {
        let parents = named_vertex_parents(&mut file, name, false)?;
        for object in file.instances_with_code(*b"OB") {
            if id_name(&object, b"OB")? != name {
                continue;
            }
            return camera_settings(object, width, height, [1., 1.], &parents);
        }
        Err(format!("unknown camera object {name}"))
    })
}

fn local_matrix(object: &Instance<'_>) -> Result<glam::DMat4, String> {
    let [location, rotation, scale] = local_transform(object)?;
    Ok(glam::DMat4::from_scale_rotation_translation(
        scale.into(),
        ordered_rotation(1, rotation),
        location.into(),
    ))
}

// Transform from the child's local transform space into world coordinates.
type ParentVertices = BTreeMap<std::num::NonZeroU64, Vec<[f64; 3]>>;
type ParentIds = BTreeSet<std::num::NonZeroU64>;
fn collect_vertex_parents(
    mut current: Instance<'_>,
    parent_ids: &mut ParentIds,
) -> Result<(), String> {
    let mut visited = BTreeSet::new();
    while has_pointer(&current, "parent") {
        if !visited.insert(current.memory_address()) {
            return Err("cycle in object parent chain".into());
        }
        let kind = current.get_i16("partype") & 15;
        current = current.get("parent");
        if matches!(kind, 5 | 6) && current.get_i16("type") == 1 {
            parent_ids.insert(current.get("data").memory_address());
        }
    }
    Ok(())
}

fn load_vertex_parents(file: &mut Blend, parent_ids: ParentIds) -> Result<ParentVertices, String> {
    let mut parents = ParentVertices::new();
    for id in parent_ids {
        parents.insert(
            id,
            with_id(file, *b"ME", id, |data| Ok(decode(data)?.vertices))?,
        );
    }
    Ok(parents)
}

fn named_vertex_parents(
    file: &mut Blend,
    name: &str,
    scene: bool,
) -> Result<ParentVertices, String> {
    let code = if scene { *b"SC" } else { *b"OB" };
    let mut ids = ParentIds::new();
    for item in file.instances_with_code(code) {
        if id_name(&item, &code)? == name {
            if !scene {
                collect_vertex_parents(item, &mut ids)?;
            } else if has_pointer(&item, "camera") {
                collect_vertex_parents(item.get("camera"), &mut ids)?;
            }
            break;
        }
    }
    load_vertex_parents(file, ids)
}

fn static_cast_world(
    object: &Instance<'_>,
    parents: &ParentVertices,
) -> Result<glam::DMat4, String> {
    let local = local_matrix(object)?;
    let world = mesh_parent_space(object.clone(), parents)? * local;
    let mut current = object.clone();
    loop {
        if has_pointer(&current.get("constraints"), "first") {
            return Err("constrained Cast transform is unsupported".into());
        }
        if has_pointer(&current, "adt") {
            let animation = current.get("adt");
            if has_pointer(&animation, "action")
                || ["drivers", "nla_tracks"].iter().any(|field| {
                    animation.fields.contains_key(*field)
                        && has_pointer(&animation.get(field), "first")
                })
            {
                return Err("animated Cast control relationship is unsupported".into());
            }
        }
        if !has_pointer(&current, "parent") {
            break;
        }
        current = current.get("parent");
    }
    Ok(world)
}

fn mesh_parent_space(
    mut object: Instance<'_>,
    parents: &ParentVertices,
) -> Result<glam::DMat4, String> {
    use glam::DMat4;
    let mut chain = Vec::new();
    let mut seen = BTreeSet::new();
    while has_pointer(&object, "parent") {
        if !seen.insert(object.memory_address()) {
            return Err("cycle in object parent chain".into());
        }
        let kind = object.get_i16("partype") & 15;
        if !matches!(kind, 0 | 5 | 6) {
            return Err("unsupported parent type".into());
        }
        let inverse: [f32; 16] = object
            .get_f32_vec("parentinv")
            .try_into()
            .map_err(|_| "invalid parent inverse matrix")?;
        let indices = ["par1", "par2", "par3"].map(|field| object.get_i32(field));
        object = object.get("parent");
        if object.get_i16("type") == 2 {
            return Err("curve path parenting is unsupported".into());
        }
        if has_pointer(&object.get("constraints"), "first") {
            return Err("constrained parent is unsupported".into());
        }
        let mut local_anchor = DMat4::IDENTITY;
        let anchor = if matches!(kind, 5 | 6) {
            if object.get_i16("type") != 1
                || has_pointer(&object.get("modifiers"), "first")
                || has_pointer(&object.get("data"), "key")
            {
                return Err("vertex parenting requires an undeformed mesh parent".into());
            }
            let mesh = object.get("data");
            let point = |index: i32| {
                parents
                    .get(&mesh.memory_address())
                    .and_then(|v| v.get(index as usize))
                    .copied()
                    .map(glam::DVec3::from_array)
                    .ok_or("unavailable parent vertex")
            };
            let a = point(indices[0])?;
            if kind == 5 {
                Some(a)
            } else {
                let b = point(indices[1])?;
                let c = point(indices[2])?;
                let normal = (b - a).cross(c - a).normalize_or_zero();
                // Align Z to the face normal, then X to its first edge.
                let axis = glam::DVec3::new(normal.y, -normal.x, 0.)
                    .try_normalize()
                    .unwrap_or(glam::DVec3::X);
                let tilt = glam::DQuat::from_axis_angle(axis, -normal.z.clamp(-1., 1.).acos());
                let edge = tilt.conjugate() * (b - a);
                let spin = glam::DQuat::from_rotation_z(edge.y.atan2(edge.x));
                local_anchor = DMat4::from_rotation_translation(tilt * spin, (a + b + c) / 3.);
                None
            }
        } else {
            None
        };
        chain.push((
            local_matrix(&object)? * local_anchor,
            anchor,
            DMat4::from_cols_array(&inverse.map(f64::from)),
        ));
    }
    let mut matrix = DMat4::IDENTITY;
    for (local, anchor, inverse) in chain.into_iter().rev() {
        let world = matrix * local;
        // Single-vertex parenting inherits only the vertex's world position.
        matrix = anchor.map_or(world, |p| {
            DMat4::from_translation(world.transform_point3(p))
        }) * inverse;
    }
    if !matrix.is_finite() {
        return Err("nonfinite parent transform".into());
    }
    Ok(matrix)
}

pub fn read_light(path: &str, name: &str) -> Result<serde_json::Value, String> {
    use serde_json::json;
    with_file(path, |mut file| {
        let parents = named_vertex_parents(&mut file, name, false)?;
        for object in file.instances_with_code(*b"OB") {
            if id_name(&object, b"OB")? != name {
                continue;
            }
            if object.get_i16("type") != 10 {
                return Err("not a light object".into());
            }
            if has_pointer(&object.get("constraints"), "first") {
                return Err("constrained light is unsupported".into());
            }
            let data = object.get("data");
            let local = local_matrix(&object)?;
            let world = mesh_parent_space(object, &parents)? * local;
            let mode = data.get_i32("mode");
            if mode & ((1 << 24) | (1 << 25) | (1 << 20)) != 0 {
                return Err(
                    "light import requires normalized power, RGB color and default attenuation"
                        .into(),
                );
            }
            let field = |s| f64::from(data.get_f32(s));
            let exposure = if data.fields.contains_key("exposure") {
                field("exposure")
            } else {
                0.
            };
            let energy_field = if data.fields.contains_key("energy_new") {
                "energy_new"
            } else {
                "energy"
            };
            let energy = field(energy_field) * exposure.exp2();
            let power = ["r", "g", "b"].map(|k| field(k) * energy);
            if !power
                .iter()
                .all(|p| p.is_finite() && *p >= 0. && *p <= f64::from(f32::MAX))
            {
                return Err("invalid light power".into());
            }
            let position = world.w_axis.truncate().to_array();
            let direction = || {
                world
                    .z_axis
                    .truncate()
                    .try_normalize()
                    .ok_or("singular light direction")
            };
            let shadows = mode & 1 != 0;
            let kind = data.get_i16("type");
            return match kind {
                0 | 2 => {
                    let mut light = json!({"position":position,"power":power,"shadows":shadows});
                    if kind == 2 {
                        light["spot"] = json!({"direction":(-direction()?).to_array(),"angle":field("spotsize").min(std::f64::consts::PI),"blend":field("spotblend")});
                    }
                    Ok(json!({"point_lights":[light]}))
                }
                1 => Ok(
                    json!({"suns":[{"direction":direction()?.to_array(),"irradiance":power,"shadows":shadows}]}),
                ),
                4 => {
                    let shape = data.get_i16("area_shape");
                    let width = field("area_size");
                    let height = if matches!(shape, 1 | 5) {
                        field("area_sizey")
                    } else {
                        width
                    };
                    let u = (world.x_axis.truncate() * width).to_array();
                    let v = (-world.y_axis.truncate() * height).to_array();
                    let shape = match shape {
                        0 | 1 => "RECTANGLE",
                        4 | 5 => "ELLIPSE",
                        _ => return Err("unknown area shape".into()),
                    };
                    let spread = if data.fields.contains_key("area_spread") {
                        field("area_spread").min(std::f64::consts::PI)
                    } else {
                        std::f64::consts::PI
                    };
                    if spread <= 0. {
                        return Err("parallel area light is unsupported".into());
                    }
                    Ok(
                        json!({"area_lights":[{"position":position,"shape":shape,"edge_u":u,"edge_v":v,"spread":spread,"power":power,"shadows":shadows,"samples_per_axis":4}]}),
                    )
                }
                _ => Err("unsupported light type".into()),
            };
        }
        Err(format!("unknown light object {name}"))
    })
}

fn camera_pose(object: Instance<'_>, parents: &ParentVertices) -> Result<[[f64; 3]; 2], String> {
    if !has_pointer(&object, "parent") {
        let [position, rotation, _] = local_transform(&object)?;
        return Ok([position, rotation]);
    }
    if has_pointer(&object.get("constraints"), "first") {
        return Err("constrained camera hierarchy is unsupported".into());
    }
    let local = local_matrix(&object)?;
    let world = mesh_parent_space(object, parents)? * local;
    camera_world_pose(world)
}

pub(crate) fn camera_world_pose(world: glam::DMat4) -> Result<[[f64; 3]; 2], String> {
    use glam::DQuat;
    let [x, y, z] =
        [world.x_axis, world.y_axis, world.z_axis].map(|v| v.truncate().try_normalize());
    let (Some(x), Some(y), Some(z)) = (x, y, z) else {
        return Err("singular camera pose".into());
    };
    if !world.is_finite() || (x.cross(y) - z).length() > 1e-5 || x.dot(y).abs() > 1e-5 {
        return Err("sheared or reflected camera pose is unsupported".into());
    }
    let rotation = DQuat::from_mat3(&glam::DMat3::from_cols(x, y, z)).normalize();
    Ok([world.w_axis.truncate().to_array(), xyz_angles(rotation)])
}

fn camera_curve_keys(
    curve: &Instance<'_>,
    name: &str,
    factor: f64,
    offset: f32,
) -> Result<Vec<crate::render::ScalarKey>, String> {
    if !has_pointer(curve, "bezt")
        || !list_items(curve, "modifiers")?.is_empty()
        || curve.get_i16("extend") != 0
    {
        return Err(format!(
            "unsupported sampled, modified or extrapolated camera curve {name}"
        ));
    }
    let mut keys = Vec::new();
    for point in curve.get_iter("bezt") {
        let mut coords = point.get_f32_vec("vec");
        for value in coords.iter_mut().skip(1).step_by(3) {
            *value += offset;
        }
        let key = crate::render::TransformKey::from_blend_point(&coords, point.get_u8("ipo"))?;
        keys.push(key.scalar_component(factor));
    }
    Ok(keys)
}

fn camera_axis_track(
    object: &Instance<'_>,
    angle_axes: [Vec<crate::render::ScalarKey>; 4],
) -> Result<Option<serde_json::Value>, String> {
    use serde_json::json;
    Ok(if angle_axes.iter().any(|v| !v.is_empty()) {
        let components = |axis, angle| -> Result<[f32; 4], String> {
            let [x, y, z]: [f32; 3] = object
                .get_f32_vec(axis)
                .try_into()
                .map_err(|_| "invalid camera rotation axis")?;
            Ok([object.get_f32(angle), x, y, z])
        };
        Some(
            json!([{"base":components("rotAxis","rotAngle")?,"axes":angle_axes},components("drotAxis","drotAngle")?]),
        )
    } else {
        None
    })
}

fn camera_settings(
    object: Instance<'_>,
    width: usize,
    height: usize,
    pixel_aspect: [f64; 2],
    parents: &ParentVertices,
) -> Result<serde_json::Value, String> {
    use serde_json::json;
    if object.get_i16("type") != 11 {
        return Err("not a camera object".into());
    }
    let camera = object.get("data");
    let mut angle_axes: [_; 4] = Default::default();
    let mut quat_axes: [_; 4] = Default::default();
    let mut delta_quat_axes: [_; 4] = Default::default();
    let mut position_axes = [Vec::new(), Vec::new(), Vec::new()];
    let mut rotation_axes = [Vec::new(), Vec::new(), Vec::new()];
    let mut delta_axes = [Vec::new(), Vec::new(), Vec::new()];
    let order = object.get_i16("rotmode");
    if object.is_valid("adt") {
        let adt = object.get("adt");
        if adt.is_valid("action") {
            for curve in action_curves(&adt.get("action"), &adt)? {
                if !has_pointer(&curve, "rna_path") || curve.get_i16("flag") & 16 != 0 {
                    continue;
                }
                let path = curve.get_u8_vec("rna_path");
                let (tracks, field): (&mut [Vec<crate::render::ScalarKey>], &str) =
                    match path.split(|b| *b == 0).next() {
                        Some(b"rotation_axis_angle") if order == -1 => {
                            (&mut angle_axes, "rotation_axis_angle")
                        }
                        Some(b"rotation_quaternion") if order == 0 => {
                            (&mut quat_axes, "rotation_quaternion")
                        }
                        Some(b"delta_rotation_quaternion") if order == 0 => {
                            (&mut delta_quat_axes, "delta_rotation_quaternion")
                        }
                        Some(b"location") => (&mut position_axes, "location"),
                        Some(b"rotation_euler") if (1..=6).contains(&order) => {
                            (&mut rotation_axes, "rotation_euler")
                        }
                        Some(b"delta_rotation_euler") if (1..=6).contains(&order) => {
                            (&mut delta_axes, "delta_rotation_euler")
                        }
                        _ => continue,
                    };
                let axis = usize::try_from(curve.get_i32("array_index"))
                    .map_err(|_| "invalid camera transform axis")?;
                let keys = tracks
                    .get_mut(axis)
                    .ok_or("invalid camera transform axis")?;
                let offset = if field == "location" {
                    object.get_f32_vec("dloc")[axis]
                } else {
                    0.
                };
                *keys = camera_curve_keys(&curve, field, 1., offset)?;
            }
        }
    }
    let euler_track = rotation_axes
        .iter()
        .chain(&delta_axes)
        .any(|keys| !keys.is_empty())
        .then(|| {
            json!({
                "order":order,"base":object.get_f32_vec("rot"),"delta":object.get_f32_vec("drot"),
                "axes":rotation_axes,"delta_axes":delta_axes
            })
        });
    let quaternion_tracks = quat_axes
        .iter()
        .chain(&delta_quat_axes)
        .any(|v| !v.is_empty())
        .then(|| {
            json!([
                {"base":object.get_f32_vec("quat"),"axes":quat_axes},
                {"base":object.get_f32_vec("dquat"),"axes":delta_quat_axes}
            ])
        });
    let axis_angle = camera_axis_track(&object, angle_axes)?;
    let has_transform_curves = euler_track.is_some()
        || quaternion_tracks.is_some()
        || axis_angle.is_some()
        || position_axes.iter().any(|v| !v.is_empty());
    let mut ancestors = Vec::new();
    let mut ancestor = has_pointer(&object, "parent").then(|| object.get("parent"));
    let mut seen = BTreeSet::new();
    while let Some(current) = ancestor {
        if !seen.insert(current.memory_address()) {
            return Err("cycle in camera hierarchy".into());
        }
        ancestor = has_pointer(&current, "parent").then(|| current.get("parent"));
        if !current.is_valid("adt") {
            continue;
        }
        let adt = current.get("adt");
        if !adt.is_valid("action") {
            continue;
        }
        let mut axes: [Vec<crate::render::ScalarKey>; 3] = Default::default();
        let mut rotations: [Vec<crate::render::ScalarKey>; 3] = Default::default();
        let mut delta_rotations: [Vec<crate::render::ScalarKey>; 3] = Default::default();
        let mut scales: [Vec<crate::render::ScalarKey>; 3] = Default::default();
        let mut angle_axes: [_; 4] = Default::default();
        let mut quat: [_; 4] = Default::default();
        let mut delta_quat: [_; 4] = Default::default();
        let mode = current.get_i16("rotmode");
        for curve in action_curves(&adt.get("action"), &adt)? {
            if !has_pointer(&curve, "rna_path") || curve.get_i16("flag") & 16 != 0 {
                continue;
            }
            let path = curve.get_u8_vec("rna_path");
            let (channels, name): (&mut [Vec<crate::render::ScalarKey>], &str) =
                match path.split(|b| *b == 0).next() {
                    Some(b"rotation_axis_angle") if mode == -1 => {
                        (&mut angle_axes, "rotation_axis_angle")
                    }
                    Some(b"rotation_quaternion") if mode == 0 => (&mut quat, "rotation_quaternion"),
                    Some(b"delta_rotation_quaternion") if mode == 0 => {
                        (&mut delta_quat, "delta_rotation_quaternion")
                    }
                    Some(b"location") => (&mut axes, "location"),
                    Some(b"scale") => (&mut scales, "scale"),
                    Some(b"rotation_euler") if (1..=6).contains(&mode) => {
                        (&mut rotations, "rotation_euler")
                    }
                    Some(b"delta_rotation_euler") if (1..=6).contains(&mode) => {
                        (&mut delta_rotations, "delta_rotation_euler")
                    }
                    _ => continue,
                };
            let axis = usize::try_from(curve.get_i32("array_index"))
                .map_err(|_| "invalid parent translation axis")?;
            let keys = channels
                .get_mut(axis)
                .ok_or("invalid parent transform axis")?;
            let factor = if name == "scale" {
                current.get_f32_vec("dscale")[axis].into()
            } else {
                1.
            };
            let offset = if name == "location" {
                current.get_f32_vec("dloc")[axis]
            } else {
                0.
            };
            *keys = camera_curve_keys(&curve, name, factor, offset)?;
        }
        if axes
            .iter()
            .chain(&rotations)
            .chain(&delta_rotations)
            .chain(&scales)
            .chain(&angle_axes)
            .chain(&quat)
            .chain(&delta_quat)
            .any(|v| !v.is_empty())
        {
            let local = local_transform(&current)?;
            let matrix = local_matrix(&current)?;
            let rotation = rotations
                .iter()
                .chain(&delta_rotations)
                .any(|keys| !keys.is_empty())
                .then(|| {
                    json!({
                        "base": current.get_f32_vec("rot"),
                        "delta": current.get_f32_vec("drot"),
                        "axes": rotations,
                        "delta_axes": delta_rotations,
                        "order": mode
                    })
                });
            let quaternions = quat
                .iter()
                .chain(&delta_quat)
                .any(|c| !c.is_empty())
                .then(|| {
                    json!([
                        {"base":current.get_f32_vec("quat"),"axes":quat},
                        {"base":current.get_f32_vec("dquat"),"axes":delta_quat}
                    ])
                });
            let axis_angle = camera_axis_track(&current, angle_axes)?;
            let space = mesh_parent_space(current, parents)?;
            let inverse = (space * matrix).inverse();
            if !inverse.is_finite() {
                return Err("singular animated camera ancestor".into());
            }
            ancestors.push(json!({"space":space.to_cols_array(),"inverse":inverse.to_cols_array(),"local":local,"axes":axes,"scales":scales,"rotation":rotation,"quaternions":quaternions,"axis_angle":axis_angle}));
        }
    }
    let (parent_transform, [position, rotation]) = if (has_transform_curves
        || !ancestors.is_empty())
        && has_pointer(&object, "parent")
    {
        if has_pointer(&object.get("constraints"), "first") {
            return Err("constrained camera hierarchy is unsupported".into());
        }
        let local = local_transform(&object)?;
        let matrix = local_matrix(&object)?;
        let parent = mesh_parent_space(object, parents)?;
        (
            Some(
                json!({"ancestors":ancestors,"matrix":parent.to_cols_array(),"position":local[0],"rotation":local[1],"scale":local[2]}),
            ),
            camera_world_pose(parent * matrix)?,
        )
    } else {
        (None, camera_pose(object, parents)?)
    };

    let field = |name| f64::from(camera.get_f32(name));
    let mut settings = json!({"position":position,"rotation_euler":rotation,"width":width,"height":height,
                "shift_x":field("shiftx"),"shift_y":field("shifty"),"clip_start":field("clipsta"),"clip_end":field("clipend")});
    if let Some(parent) = parent_transform {
        settings["animation"]["parent_transform"] = parent;
    }
    if let Some(track) = axis_angle {
        settings["animation"]["axis_angle"] = track;
    }
    if position_axes.iter().any(|keys| !keys.is_empty()) {
        settings["animation"]["position_axes"] = json!(position_axes);
    }
    if let Some(tracks) = quaternion_tracks {
        settings["animation"]["quaternions"] = tracks;
    }
    if let Some(track) = euler_track {
        settings["animation"]["ordered_euler"] = track;
    }
    let fit = match camera.get_u8("sensor_fit") {
        0 => "auto",
        1 => "horizontal",
        2 => "vertical",
        _ => return Err("unknown sensor fit".into()),
    };
    let mut span_factor = 1.;
    match camera.get_u8("type") {
        0 => {
            settings["lens"] = json!({"focal_length_mm":field("lens"),"sensor_width_mm":field("sensor_x"),"sensor_height_mm":field("sensor_y"),"sensor_fit":fit})
        }
        1 => {
            let display_height = height as f64 * pixel_aspect[1] / pixel_aspect[0];
            let fitted = match fit {
                "horizontal" => width as f64,
                "vertical" => display_height,
                _ => (width as f64).max(display_height),
            };
            span_factor = width as f64 / fitted;
            settings["span"] = json!(field("ortho_scale") * span_factor);
            settings["shift_x"] = json!(field("shiftx") * fitted / width as f64);
            settings["shift_y"] = json!(field("shifty") * fitted / width as f64);
        }
        _ => return Err("unsupported camera projection".into()),
    }
    if camera.is_valid("adt") {
        let adt = camera.get("adt");
        if adt.is_valid("action") {
            for curve in action_curves(&adt.get("action"), &adt)? {
                if !has_pointer(&curve, "rna_path") || curve.get_i16("flag") & 16 != 0 {
                    continue;
                }
                let path = curve.get_u8_vec("rna_path");
                let (name, factor) = match path.split(|b| *b == 0).next() {
                    Some(b"lens") if settings.get("lens").is_some() => ("focal_length_mm", 1.),
                    Some(b"ortho_scale") if settings.get("span").is_some() => ("span", span_factor),
                    Some(b"shift_x") => ("shift_x", 1. / span_factor),
                    Some(b"shift_y") => ("shift_y", 1. / span_factor),
                    _ => continue,
                };
                let keys = camera_curve_keys(&curve, name, factor, 0.)?;
                settings["animation"][name] = json!(keys);
            }
        }
    }
    if pixel_aspect != [1., 1.] {
        settings["pixel_aspect"] = json!(pixel_aspect);
    }
    Ok(settings)
}

pub fn read_scene_settings(
    path: &str,
    name: &str,
    animation: bool,
) -> Result<serde_json::Value, String> {
    with_file(path, |mut file| {
        let parents = named_vertex_parents(&mut file, name, true)?;
        for scene in file.instances_with_code(*b"SC") {
            if id_name(&scene, b"SC")? != name {
                continue;
            }
            if !has_pointer(&scene, "camera") {
                return Err("scene has no active camera".into());
            }
            let render = scene.get("r");
            let percent = i64::from(render.get_i16("size"));
            let dimension = |field| {
                let pixels = i64::from(render.get_i32(field));
                if pixels <= 0 || percent <= 0 {
                    return Err("invalid scene render dimensions");
                }
                usize::try_from((pixels * percent / 100).max(1))
                    .map_err(|_| "render dimension overflow")
            };
            let aspect = [render.get_f32("xasp"), render.get_f32("yasp")].map(f64::from);
            if !aspect.iter().all(|v| v.is_finite() && *v > 0.) {
                return Err("invalid scene pixel aspect".into());
            }
            let mut camera = camera_settings(
                scene.get("camera"),
                dimension("xsch")?,
                dimension("ysch")?,
                aspect,
                &parents,
            )?;
            if render.fields.contains_key("engine") {
                match render.get_string("engine").as_str() {
                    "CYCLES" => camera["engine"] = serde_json::json!("CYCLES"),
                    "BLENDER_EEVEE" | "BLENDER_EEVEE_NEXT" => {
                        camera["engine"] = serde_json::json!("BLENDER_EEVEE")
                    }
                    _ => {}
                }
            }
            if !animation {
                return Ok(camera);
            }
            let start = render.get_i32("sfra");
            let end = render.get_i32("efra");
            let step = render.get_i32("frame_step");
            let rate = i32::from(render.get_i16("frs_sec"));
            let base = render.get_f32("frs_sec_base");
            if end < start || step <= 0 || rate <= 0 || !base.is_finite() || base <= 0. {
                return Err("invalid scene animation settings".into());
            }
            let fps = if base == 1.001_f32 {
                serde_json::json!({"numerator":rate * 1000,"denominator":1001})
            } else {
                serde_json::json!(f64::from(rate) / f64::from(base))
            };
            return Ok(
                serde_json::json!({"camera":camera,"start":start,"end":end,"step":step,"fps":fps}),
            );
        }
        Err(format!("unknown scene {name}"))
    })
}

fn decode_object(
    object: Instance<'_>,
    mut mesh: Mesh,
    edge_order: &[[usize; 2]],
    parents: &ParentVertices,
    fps: f64,
) -> Result<Mesh, String> {
    let [location, rotation, scale] = local_transform(&object)?;

    if object.get("modifiers").is_valid("first") {
        let mut visited = BTreeSet::new();
        for modifier in object.get_iter("modifiers") {
            if !visited.insert(modifier.memory_address()) {
                return Err("cycle in object modifier list".into());
            }
            if !matches!(
                modifier.type_name.as_str(),
                "SmoothModifierData"
                    | "WeldModifierData"
                    | "BuildModifierData"
                    | "DisplaceModifierData"
                    | "MirrorModifierData"
                    | "ArrayModifierData"
                    | "CastModifierData"
                    | "SimpleDeformModifierData"
                    | "SubsurfModifierData"
                    | "NodesModifierData"
                    | "TriangulateModifierData"
            ) {
                continue;
            }
            let settings = modifier.get("modifier");
            let mode = settings.get_i32("mode");
            if !matches!(
                modifier.type_name.as_str(),
                "BuildModifierData" | "CastModifierData" | "WeldModifierData"
            ) && mode & 1 == 0
                && !(matches!(
                    modifier.type_name.as_str(),
                    "SubsurfModifierData" | "NodesModifierData"
                ) && mode & 2 != 0)
            {
                continue;
            }
            if modifier.type_name == "WeldModifierData" {
                if !modifier.get_string("defgrp_name").is_empty() {
                    return Err("Weld vertex groups are unsupported".into());
                }
                mesh.modifiers.push(crate::modifiers::Modifier::Weld {
                    connected: modifier.get_u8("mode") == 1,
                    loose_edges: modifier.get_u8("flag") & 2 != 0,
                    edge_order: edge_order.to_vec(),
                    distance: modifier.get_f32("merge_dist"),
                    viewport: mode & 1 != 0,
                    render: mode & 2 != 0,
                });
                continue;
            }
            if modifier.type_name == "BuildModifierData" {
                let flags = modifier.get_i16("flag");
                mesh.modifiers.push(crate::modifiers::Modifier::Build {
                    start: modifier.get_f32("start") as f64,
                    duration: modifier.get_f32("length") as f64,
                    reverse: flags & 2 != 0,
                    random_seed: (flags & 1 != 0).then(|| modifier.get_i32("seed") as u32),
                    viewport: mode & 1 != 0,
                    render: mode & 2 != 0,
                    edge_order: edge_order.to_vec(),
                });
                continue;
            }
            if modifier.type_name == "NodesModifierData" {
                if !has_pointer(&modifier, "node_group") {
                    continue;
                }
                let group = modifier.get("node_group");
                let name = id_name(&group, b"NT")?;
                let graph = decode_tree(group, &name)?;
                let outputs: Vec<_> = graph["nodes"]
                    .as_array()
                    .ok_or("missing nodes")?
                    .iter()
                    .filter(|n| n["type"] == "NodeGroupOutput")
                    .collect();
                let [output] = outputs.as_slice() else {
                    return Err(format!("expected one geometry group output in {name}"));
                };
                let output = output["name"]
                    .as_str()
                    .ok_or("missing output name")?
                    .to_owned();
                let tree = crate::nodes::Tree::from_blend_graph(&graph)?;
                mesh.modifiers
                    .push(crate::modifiers::Modifier::GeometryNodes {
                        fps,
                        tree,
                        output,
                        viewport: mode & 1 != 0,
                        render: mode & 2 != 0,
                    });
                continue;
            }
            if modifier.type_name == "TriangulateModifierData" {
                use crate::modifiers::{Modifier, QuadMethod};
                let quad_method = match modifier.get_i32("quad_method") {
                    0 => QuadMethod::Beauty,
                    1 => QuadMethod::Fixed,
                    2 => QuadMethod::FixedAlternate,
                    3 => QuadMethod::ShortestDiagonal,
                    4 => QuadMethod::LongestDiagonal,
                    _ => return Err("unsupported triangulation quad method".into()),
                };
                let ngon_method = match modifier.get_i32("ngon_method") {
                    0 => crate::modifiers::NgonMethod::Beauty,
                    1 => crate::modifiers::NgonMethod::Clip,
                    _ => return Err("unsupported triangulation n-gon method".into()),
                };
                let minimum = modifier.get_i32("min_vertices");
                if minimum < 4 {
                    return Err("invalid triangulation vertex minimum".into());
                }
                mesh.modifiers.push(Modifier::Triangulate {
                    min_vertices: minimum as usize,
                    quad_method,
                    ngon_method,
                });
                continue;
            }
            if modifier.type_name == "SubsurfModifierData" {
                let levels = u16::try_from(modifier.get_i16("levels"))
                    .map_err(|_| "invalid subdivision level")?;
                let render_levels = u16::try_from(modifier.get_i16("renderLevels"))
                    .map_err(|_| "invalid render subdivision level")?;
                let levels = if mode & 1 != 0 { levels } else { 0 };
                let render_levels = Some(if mode & 2 != 0 { render_levels } else { 0 });
                let simple = match modifier.get_i16("subdivType") {
                    0 => false,
                    1 => true,
                    _ => return Err("unknown subdivision method".into()),
                };
                mesh.modifiers
                    .push(crate::modifiers::Modifier::SubdivisionSurface {
                        levels,
                        render_levels,
                        simple,
                    });
                continue;
            }
            if modifier.type_name == "ArrayModifierData" {
                mesh.modifiers.push(decode_array(&modifier)?);
                continue;
            }
            if modifier.type_name == "MirrorModifierData" {
                let flags = modifier.get_u16("flag");
                if modifier.is_valid("mirror_ob") || flags & (7 << 8) != 0 {
                    return Err("mirror import requires local axes without bisect".into());
                }
                let distance = f64::from(modifier.get_f32("tolerance"));
                if !distance.is_finite() || distance < 0. {
                    return Err("invalid mirror merge distance".into());
                }
                mesh.modifiers.push(crate::modifiers::Modifier::Mirror {
                    axes: [8, 16, 32].map(|mask| flags & mask != 0),
                    merge_distance: if flags & (1 << 7) == 0 { distance } else { 0. },
                });
                continue;
            }
            if modifier.type_name == "SimpleDeformModifierData" {
                use crate::simple_deform::{Axis, Method, SimpleDeform};
                if has_pointer(&modifier, "origin")
                    || !modifier.get_string("vgroup_name").is_empty()
                {
                    return Err(
                        "simple deform import requires local origin and no vertex group".into(),
                    );
                }
                if modifier.get_u8("flag") & 1 != 0 {
                    continue;
                }
                let method = match modifier.get_u8("mode") {
                    1 => Method::Twist,
                    2 => Method::Bend,
                    3 => Method::Taper,
                    4 => Method::Stretch,
                    _ => return Err("unknown simple deform method".into()),
                };
                let axis = match modifier.get_u8("deform_axis") {
                    0 => Axis::X,
                    1 => Axis::Y,
                    2 => Axis::Z,
                    _ => return Err("unknown deformation axis".into()),
                };
                let limits = modifier
                    .get_f32_vec("limit")
                    .try_into()
                    .map_err(|_| "invalid deformation limits")?;
                let locks = modifier.get_u8("axis");
                mesh.modifiers
                    .push(crate::modifiers::Modifier::SimpleDeform(SimpleDeform {
                        method,
                        axis,
                        limits,
                        factor: modifier.get_f32("factor"),
                        lock_axes: [1, 2, 4].map(|m| locks & m != 0),
                    }));
                continue;
            }
            if !modifier.get_string("defgrp_name").is_empty() {
                return Err(format!(
                    "vertex groups are unsupported for {}",
                    modifier.type_name
                ));
            }
            if modifier.type_name == "CastModifierData" {
                use crate::modifiers::{Cast, CastShape, Modifier};
                let flags = modifier.get_u16("flag");
                let (center, control_basis) = if modifier.is_valid("object") {
                    let inverse = static_cast_world(&object, parents)?.inverse();
                    let control = static_cast_world(&modifier.get("object"), parents)?;
                    let origin = inverse.transform_point3(control.w_axis.truncate());
                    if !origin.is_finite() {
                        return Err("singular Cast object transform".into());
                    }
                    let basis = (flags & 16 != 0)
                        .then(|| glam::DMat3::from_mat4(inverse * control).to_cols_array_2d());
                    (Some(origin.to_array()), basis)
                } else {
                    (None, None)
                };
                let shape = match modifier.get_i16("type") {
                    0 => CastShape::Sphere,
                    1 => CastShape::Cylinder,
                    2 => CastShape::Cuboid,
                    _ => return Err("unknown cast shape".into()),
                };
                let [factor, radius, size] =
                    ["fac", "radius", "size"].map(|field| f64::from(modifier.get_f32(field)));
                if ![factor, radius, size].iter().all(|v| v.is_finite()) || radius < 0. || size < 0.
                {
                    return Err("invalid cast settings".into());
                }
                mesh.modifiers.push(Modifier::Cast(Cast {
                    viewport: mode & 1 != 0,
                    render: mode & 2 != 0,
                    center_keys: Vec::new(),
                    control_basis,
                    center,
                    shape,
                    factor,
                    radius,
                    size,
                    size_from_radius: flags & 32 != 0,
                    axes: [2, 4, 8].map(|mask| flags & mask != 0),
                }));
                continue;
            }
            if modifier.type_name == "DisplaceModifierData" {
                use crate::modifiers::{DisplaceDirection, Modifier};
                if modifier.is_valid("texture") || modifier.get_i32("space") != 0 {
                    return Err("displacement import requires local space and no texture".into());
                }
                let direction = match modifier.get_i32("direction") {
                    0 => DisplaceDirection::X,
                    1 => DisplaceDirection::Y,
                    2 => DisplaceDirection::Z,
                    3 => DisplaceDirection::Normal,
                    _ => return Err("unsupported displacement direction".into()),
                };
                let strength = f64::from(modifier.get_f32("strength"));
                let midlevel = f64::from(modifier.get_f32("midlevel"));
                if !strength.is_finite() || !midlevel.is_finite() {
                    return Err("nonfinite displacement settings".into());
                }
                mesh.modifiers.push(Modifier::Displace {
                    direction,
                    strength,
                    midlevel,
                });
                continue;
            }
            let factor = f64::from(modifier.get_f32("fac"));
            if !factor.is_finite() {
                return Err("invalid smooth factor".into());
            }
            let flags = modifier.get_i16("flag");
            mesh.modifiers.push(crate::modifiers::Modifier::Smooth {
                factor,
                repeat: u16::try_from(modifier.get_i16("repeat"))
                    .map_err(|_| "invalid smooth repeat")?,
                axes: [2, 4, 8].map(|mask| flags & mask != 0),
            });
        }
    }

    use crate::render::TransformKey;
    let mut axis_curves: [Vec<TransformKey>; 4] = Default::default();
    let mut quat: [Vec<TransformKey>; 4] = Default::default();
    let mut dquat: [Vec<TransformKey>; 4] = Default::default();
    let mut rotations: crate::AxisCurves = Default::default();
    let mut delta_rotations: crate::AxisCurves = Default::default();
    let mut scales: crate::AxisCurves = Default::default();
    if has_pointer(&object, "adt") {
        let animation = object.get("adt");
        if animation.is_valid("action") {
            let action = animation.get("action");
            {
                let mut curves: [Vec<TransformKey>; 3] = Default::default();
                for curve in action_curves(&action, &animation)? {
                    if !has_pointer(&curve, "rna_path") || curve.get_i16("flag") & 16 != 0 {
                        continue;
                    }
                    let axis = usize::try_from(curve.get_i32("array_index"))
                        .map_err(|_| "invalid location axis")?;
                    let path = curve.get_u8_vec("rna_path");
                    let (channels, factor, offset): (&mut [Vec<TransformKey>], f32, Vec<f32>) =
                        match path.split(|b| *b == 0).next() {
                            Some(b"rotation_axis_angle") if object.get_i16("rotmode") == -1 => {
                                (&mut axis_curves, 1., vec![0.; 4])
                            }
                            Some(b"rotation_quaternion") if object.get_i16("rotmode") == 0 => {
                                (&mut quat, 1., vec![0.; 4])
                            }
                            Some(b"delta_rotation_quaternion")
                                if object.get_i16("rotmode") == 0 =>
                            {
                                (&mut dquat, 1., vec![0.; 4])
                            }
                            Some(b"location") => (&mut curves, 1., object.get_f32_vec("dloc")),
                            Some(b"scale") => (
                                &mut scales,
                                *object
                                    .get_f32_vec("dscale")
                                    .get(axis)
                                    .ok_or("invalid scale axis")?,
                                vec![0.; 3],
                            ),
                            Some(b"rotation_euler")
                                if (1..=6).contains(&object.get_i16("rotmode")) =>
                            {
                                (&mut rotations, 1., vec![0.; 3])
                            }
                            Some(b"delta_rotation_euler")
                                if (1..=6).contains(&object.get_i16("rotmode")) =>
                            {
                                (&mut delta_rotations, 1., vec![0.; 3])
                            }
                            _ => continue,
                        };
                    let keys = channels.get_mut(axis).ok_or("invalid transform axis")?;
                    if !has_pointer(&curve, "bezt")
                        || !list_items(&curve, "modifiers")?.is_empty()
                        || curve.get_i16("extend") != 0
                    {
                        return Err(
                            "unsupported sampled, modified or extrapolated transform curve".into(),
                        );
                    }
                    for point in curve.get_iter("bezt") {
                        let mut coords = point.get_f32_vec("vec");
                        for coordinate in coords.iter_mut().skip(1).step_by(3) {
                            *coordinate = *coordinate * factor + offset[axis];
                        }
                        keys.push(TransformKey::from_blend_point(
                            &coords,
                            point.get_u8("ipo"),
                        )?);
                    }
                    crate::render::prepare_keys(keys)?;
                }
                if curves.iter().any(|curve| !curve.is_empty()) {
                    mesh.location_curves = Some(Box::new(curves));
                }
            }
        }
    }
    if location != [0.; 3] {
        mesh.translation_keys.push(TransformKey::constant(location));
    }
    let rotation_curves = rotations
        .iter()
        .any(|v| !v.is_empty())
        .then(|| Box::new(rotations));
    let scale_curves = scales
        .iter()
        .any(|v| !v.is_empty())
        .then(|| Box::new(scales));
    let delta_rotation_curves = delta_rotations
        .iter()
        .any(|v| !v.is_empty())
        .then(|| Box::new(delta_rotations));
    let animated_euler = rotation_curves.is_some() || delta_rotation_curves.is_some();
    let rotation = if animated_euler {
        object
            .get_f32_vec("rot")
            .try_into()
            .map(|v: [f32; 3]| v.map(f64::from))
            .map_err(|_| "invalid rotation")?
    } else {
        rotation
    };
    let quaternions = if quat.iter().chain(&dquat).any(|c| !c.is_empty()) {
        let track = |field, curves| -> Result<crate::RotationComponents, String> {
            let base: [f32; 4] = object
                .get_f32_vec(field)
                .try_into()
                .map_err(|_| "invalid quaternion")?;
            Ok(crate::RotationComponents {
                base: base.map(f64::from),
                curves,
            })
        };
        Some(Box::new([track("quat", quat)?, track("dquat", dquat)?]))
    } else {
        None
    };
    let axis_angle = if axis_curves.iter().any(|c| !c.is_empty()) {
        let components = |axis, angle| -> Result<[f64; 4], String> {
            let [x, y, z]: [f32; 3] = object
                .get_f32_vec(axis)
                .try_into()
                .map_err(|_| "invalid rotation axis")?;
            Ok([object.get_f32(angle), x, y, z].map(f64::from))
        };
        Some(Box::new((
            crate::RotationComponents {
                base: components("rotAxis", "rotAngle")?,
                curves: axis_curves,
            },
            components("drotAxis", "drotAngle")?,
        )))
    } else {
        None
    };
    if axis_angle.is_some()
        || quaternions.is_some()
        || animated_euler
        || scale_curves.is_some()
        || rotation != [0.; 3]
        || scale != [1.; 3]
    {
        let blend_euler = if animated_euler {
            let delta: [f32; 3] = object
                .get_f32_vec("drot")
                .try_into()
                .map_err(|_| "invalid delta rotation")?;
            Some((object.get_i16("rotmode"), delta.map(f64::from)))
        } else {
            None
        };
        mesh.rotation_scale = Some(crate::RotationScale {
            quaternions,
            axis_angle,
            blend_euler,
            delta_rotation_curves,
            rotation_curves,
            scale_curves,
            pivot: [0.; 3],
            rotation_euler: vec![TransformKey::constant(rotation)],
            scale: vec![TransformKey::constant(scale)],
        });
    }
    if has_pointer(&object, "parent") {
        mesh.parent_matrix = Some(Box::new(
            mesh_parent_space(object, parents)?.to_cols_array(),
        ));
    }
    Ok(mesh)
}

pub fn read_objects(
    path: &str,
    scene: Option<&str>,
    preserve_edge_indices: bool,
) -> Result<crate::Scene, String> {
    import_objects(path, None, scene, preserve_edge_indices)
}

fn stored_edge_order(data: &Instance<'_>) -> Vec<[usize; 2]> {
    if has_pointer(data, "medge") {
        data.get_iter("medge")
            .map(|e| [e.get_u32("v1") as usize, e.get_u32("v2") as usize])
            .collect()
    } else if let Ok(layer) = attribute_layer(data, "edata", ".edge_verts") {
        layer
            .get_u32_vec("data")
            .as_chunks::<2>()
            .0
            .iter()
            .map(|e| [e[0] as usize, e[1] as usize])
            .collect()
    } else {
        Vec::new()
    }
}

/// Prefer this ID's DATA blocks during pointer lookup while preserving external ID references.
fn with_id<T>(
    file: &mut Blend,
    code: [u8; 2],
    address: std::num::NonZeroU64,
    read: impl FnOnce(Instance<'_>) -> Result<T, String>,
) -> Result<T, String> {
    use blend::parsers::blend::Block;
    let start = file
        .blend
        .blocks
        .iter()
        .position(|b| matches!(b,Block::Principal{memory_address,..} if *memory_address==address))
        .ok_or("missing ID")?;
    let end = start
        + 1
        + file.blend.blocks[start + 1..]
            .iter()
            .take_while(|b| matches!(b, Block::Subsidiary { .. }))
            .count();
    file.blend.blocks[..end].rotate_left(start);
    let result = file
        .instances_with_code(code)
        .next()
        .ok_or_else(|| "missing ID".to_string())
        .and_then(read);
    file.blend.blocks[..end].rotate_right(start);
    result
}

fn import_frame_rate(file: &mut Blend, name: Option<&str>) -> Result<f64, String> {
    use blend::parsers::blend::Block;
    let rate = |scene: Instance<'_>| {
        let render = scene.get("r");
        let fps = render.get_i16("frs_sec");
        let base = render.get_f32("frs_sec_base");
        if fps <= 0 || !base.is_finite() || base <= 0. {
            return Err("invalid scene frame rate".into());
        }
        Ok(f64::from(fps) / f64::from(base))
    };
    if let Some(name) = name {
        for scene in file.instances_with_code(*b"SC") {
            if id_name(&scene, b"SC")? == name {
                return rate(scene);
            }
        }
        return Err(format!("unknown scene {name}"));
    }
    // Expose FileGlobal to the DNA accessor, which only enumerates principal IDs.
    if let Some(i) = file
        .blend
        .blocks
        .iter()
        .position(|b| matches!(b, Block::Global { .. }))
    {
        let block = std::mem::replace(&mut file.blend.blocks[i], Block::Rend);
        if let Block::Global {
            memory_address,
            dna_index,
            data,
        } = block
        {
            file.blend.blocks[i] = Block::Principal {
                code: *b"@G",
                memory_address,
                dna_index,
                data,
            };
            let global = file.instances_with_code(*b"@G").next().unwrap();
            if has_pointer(&global, "curscene") {
                return rate(global.get("curscene"));
            }
        }
    }
    file.instances_with_code(*b"SC")
        .next()
        .map_or(Ok(24.), rate)
}

fn import_objects(
    path: &str,
    selected: Option<&str>,
    scene: Option<&str>,
    preserve_edge_indices: bool,
) -> Result<crate::Scene, String> {
    with_file(path, |mut file| {
        let fps = import_frame_rate(&mut file, scene)?;
        let mut objects = Vec::new();
        let mut parent_ids = BTreeSet::new();
        for object in file.instances_with_code(*b"OB") {
            let name = id_name(&object, b"OB")?;
            if selected.is_some_and(|s| s != name) {
                continue;
            }
            if object.get_i16("type") != 1 {
                if selected.is_some() {
                    return Err(format!("{name} is not a mesh object"));
                }
                continue;
            }
            objects.push((
                name,
                object.memory_address(),
                object.get("data").memory_address(),
            ));
            if has_pointer(&object.get("modifiers"), "first") {
                for modifier in list_items(&object, "modifiers")? {
                    if modifier.type_name == "CastModifierData" && modifier.is_valid("object") {
                        collect_vertex_parents(modifier.get("object"), &mut parent_ids)?;
                    }
                }
            }
            collect_vertex_parents(object, &mut parent_ids)?;
        }
        let parents = load_vertex_parents(&mut file, parent_ids)?;
        let mut scene = crate::Scene::new();
        for (name, object, data) in objects {
            let mesh = with_id(&mut file, *b"ME", data, |block| {
                let edges = stored_edge_order(&block);
                Ok((decode_mesh_datablock(block, false)?, edges))
            })
            .and_then(|(mesh, edges)| {
                with_id(&mut file, *b"OB", object, |ob| {
                    let mut mesh = decode_object(ob, mesh, &edges, &parents, fps)?;
                    if preserve_edge_indices {
                        mesh.edges = edges;
                    }
                    Ok(mesh)
                })
            })
            .map_err(|e| format!("{name}: {e}"))?;
            crate::insert(&mut scene, name, mesh)?;
        }
        Ok(scene)
    })
}

fn decode_array(modifier: &Instance<'_>) -> Result<crate::modifiers::Modifier, String> {
    let offsets = modifier.get_i32("offset_type");
    if modifier.is_valid("start_cap")
        || modifier.is_valid("end_cap")
        || offsets & 4 != 0
        || modifier.get_i32("flags") & 1 != 0
    {
        return Err("array import does not support caps, object offsets or merging".into());
    }
    let offset = |flag, field| -> Result<[f64; 3], String> {
        if offsets & flag == 0 {
            return Ok([0.; 3]);
        }
        let values: [f32; 3] = modifier
            .get_f32_vec(field)
            .try_into()
            .map_err(|_| "invalid array offset")?;
        if !values.iter().all(|v| v.is_finite()) {
            return Err("nonfinite array offset".into());
        }
        Ok(values.map(f64::from))
    };
    let fit_length = match modifier.get_i32("fit_type") {
        0 => None,
        1 => {
            let length = modifier.get_f32("length");
            if !length.is_finite() || length < 0. {
                return Err("invalid array fit length".into());
            }
            Some(length)
        }
        _ => return Err("unsupported array fit type".into()),
    };
    let count = modifier.get_i32("count");
    if fit_length.is_none() && count < 1 {
        return Err("invalid array count".into());
    }
    Ok(crate::modifiers::Modifier::Array {
        count: count.max(1) as usize,
        fit_length,
        relative_offset: offset(2, "scale")?,
        constant_offset: offset(1, "offset")?,
    })
}

pub(crate) fn ordered_rotation(mode: i16, [x, y, z]: [f64; 3]) -> glam::DQuat {
    use glam::DQuat;
    let x = DQuat::from_rotation_x(x);
    let y = DQuat::from_rotation_y(y);
    let z = DQuat::from_rotation_z(z);
    match mode {
        1 => z * y * x, // XYZ
        2 => y * z * x, // XZY
        3 => z * x * y, // YXZ
        4 => x * z * y, // YZX
        5 => y * x * z, // ZXY
        6 => x * y * z, // ZYX
        _ => unreachable!(),
    }
}

pub(crate) fn xyz_angles(q: glam::DQuat) -> [f64; 3] {
    let (z, y, x) = q.to_euler(glam::EulerRot::ZYX);
    [x, y, z]
}

fn decode_mesh_datablock(mesh: Instance<'_>, preserve_edge_indices: bool) -> Result<Mesh, String> {
    let mut geometry = decode(mesh.clone())?;
    if !geometry.faces.is_empty() {
        let mut maps = Vec::new();
        let mut push = |name: String, data: Instance<'_>| {
            if name.starts_with('.') || name.is_empty() || !has_pointer(&data, "data") {
                return;
            }
            let values = data.get_f32_vec("data");
            if values.len() == 2 * mesh.get_i32("totloop") as usize {
                maps.push((
                    name,
                    values
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|v| v.map(f64::from))
                        .collect(),
                ));
            }
        };
        if mesh.fields.contains_key("attribute_storage") {
            let storage = mesh.get("attribute_storage");
            if has_pointer(&storage, "dna_attributes") {
                for a in storage.get_iter("dna_attributes") {
                    if a.get_i16("data_type") == 6
                        && a.get_u8("domain") == 3
                        && a.get_u8("storage_type") == 0
                    {
                        let bytes = a.get_u8_vec("name");
                        if let Ok(name) =
                            std::str::from_utf8(bytes.split(|&c| c == 0).next().unwrap_or_default())
                        {
                            push(name.into(), a.get("data"))
                        }
                    }
                }
            }
            if has_pointer(&mesh, "active_uv_map_attribute") {
                let bytes = mesh.get_u8_vec("active_uv_map_attribute");
                let active = bytes.split(|&c| c == 0).next().unwrap_or_default();
                maps.sort_by_key(|(n, _)| n.as_bytes() != active);
            }
        } else if mesh.fields.contains_key("ldata") {
            let layers = mesh.get("ldata");
            if has_pointer(&layers, "layers") {
                for layer in layers.get_iter("layers") {
                    if layer.get_i32("type") == 49 {
                        push(layer.get_string("name"), layer)
                    }
                }
            }
        }
        if !maps.is_empty() {
            geometry.imported_uvs = Some(std::sync::Arc::new(crate::obj::UvLayer::new(
                &geometry.faces,
                maps,
            )));
        }
    }
    if preserve_edge_indices && mesh.get_i32("totedge") > 0 {
        geometry.edges = stored_edge_order(&mesh);
    }
    Ok(geometry)
}

pub fn read_all(path: &str, preserve_edge_indices: bool) -> Result<crate::Scene, String> {
    with_file(path, |mut file| {
        let mut meshes = crate::Scene::new();
        for group in mesh_block_groups(&mut file) {
            file.blend.blocks = group;
            for block in file.instances_with_code(*b"ME") {
                let name = id_name(&block, b"ME")?;
                let mesh = decode_mesh_datablock(block, preserve_edge_indices)
                    .map_err(|e| format!("{name}: {e}"))?;
                crate::insert(&mut meshes, name, mesh)?;
            }
        }
        Ok(meshes)
    })
}

// Inspect the serialized pointer width; blend 0.9's is_valid assumes eight bytes.
fn has_pointer(block: &Instance<'_>, name: &str) -> bool {
    block.fields.get(name).is_some_and(|f| {
        block
            .data
            .get(f.data_start, f.data_len)
            .iter()
            .any(|&byte| byte != 0)
    })
}

fn decode(mesh: Instance<'_>) -> Result<Mesh, String> {
    if mesh.fields.contains_key("poly_offset_indices") && !has_pointer(&mesh, "mvert") {
        return decode_attributes(&mesh);
    }
    let blocks = |field: &str, count: &str| -> Result<Vec<Instance<'_>>, String> {
        let n = usize::try_from(mesh.get_i32(count)).map_err(|_| "invalid mesh count")?;
        if n == 0 {
            return Ok(vec![]);
        }
        if !has_pointer(&mesh, field) {
            return Err(format!("missing mesh array {field}"));
        }
        let items: Vec<_> = mesh.get_iter(field).collect();
        if items.len() != n {
            return Err(format!("incorrect mesh array length for {field}"));
        }
        Ok(items)
    };
    let mut vertices = Vec::new();
    for v in blocks("mvert", "totvert")? {
        let p: [f32; 3] = v
            .get_f32_vec("co")
            .try_into()
            .map_err(|_| "invalid vertex")?;
        vertices.push(p.map(f64::from));
    }
    let loops: Vec<_> = blocks("mloop", "totloop")?
        .iter()
        .map(|l| l.get_u32("v") as usize)
        .collect();
    let mut faces = Vec::new();
    let mut boundaries = BTreeSet::new();
    let edge_key = |a: usize, b: usize| [a.min(b), a.max(b)];
    for poly in blocks("mpoly", "totpoly")? {
        let start = poly.get_u32("loopstart") as usize;
        let end = start
            .checked_add(poly.get_u32("totloop") as usize)
            .ok_or("invalid loop count")?;
        let face = loops.get(start..end).ok_or("invalid polygon loop range")?;
        boundaries.extend(
            face.iter()
                .zip(face.iter().cycle().skip(1))
                .map(|(&a, &b)| edge_key(a, b)),
        );
        faces.push(face.to_vec());
    }
    let edges = blocks("medge", "totedge")?
        .iter()
        .map(|e| [e.get_u32("v1") as usize, e.get_u32("v2") as usize])
        .filter(|&[a, b]| !boundaries.contains(&edge_key(a, b)))
        .collect();
    Ok(geometry(vertices, edges, faces))
}

fn geometry(vertices: Vec<[f64; 3]>, edges: Vec<[usize; 2]>, faces: Vec<Vec<usize>>) -> Mesh {
    Mesh {
        vertices,
        edges,
        faces,
        parent_matrix: None,
        rotation_scale: None,
        location_curves: None,
        translation_keys: vec![],
        modifiers: vec![],
        imported_uvs: None,
        material: None,
    }
}

fn attribute_layer<'a>(
    mesh: &Instance<'a>,
    domain: &str,
    name: &str,
) -> Result<Instance<'a>, String> {
    if mesh.fields.contains_key("attribute_storage") {
        let storage = mesh.get("attribute_storage");
        if storage.is_valid("dna_attributes") {
            for attribute in storage.get_iter("dna_attributes") {
                let bytes = attribute.get_u8_vec("name");
                let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
                if &bytes[..end] == str::as_bytes(name) {
                    return Ok(attribute.get("data"));
                }
            }
        }
        return Err(format!("missing mesh attribute {name}"));
    }
    let data = mesh.get(domain);

    data.get_iter("layers")
        .find(|l| l.get_string("name") == name)
        .ok_or_else(|| format!("missing mesh attribute {name}"))
}

fn decode_attributes(mesh: &Instance<'_>) -> Result<Mesh, String> {
    let count = |field| usize::try_from(mesh.get_i32(field)).map_err(|_| "negative mesh count");
    let nv = count("totvert")?;
    let ne = count("totedge")?;
    let nf = count("totpoly")?;
    let nc = count("totloop")?;
    let mut vertices = Vec::new();
    if nv > 0 {
        let coords = attribute_layer(mesh, "vdata", "position")?.get_f32_vec("data");
        if coords.len() != nv * 3 {
            return Err(format!(
                "expected {} position components, found {}",
                nv * 3,
                coords.len()
            ));
        }
        vertices.extend(
            coords
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]),
        );
    }
    let mut faces = Vec::new();
    let mut boundaries = BTreeSet::new();
    if nf > 0 {
        let corners = attribute_layer(mesh, "ldata", ".corner_vert")?.get_u32_vec("data");
        let offsets = mesh.get_u32_vec("poly_offset_indices");
        if corners.len() != nc
            || offsets.len() != nf + 1
            || offsets[0] != 0
            || offsets[nf] as usize != nc
        {
            return Err("invalid face offset array".into());
        }
        for pair in offsets.windows(2) {
            let face: Vec<usize> = corners
                .get(pair[0] as usize..pair[1] as usize)
                .ok_or("invalid polygon range")?
                .iter()
                .map(|&v| v as usize)
                .collect();
            boundaries.extend(
                face.iter()
                    .zip(face.iter().cycle().skip(1))
                    .map(|(&a, &b)| [a.min(b), a.max(b)]),
            );
            faces.push(face);
        }
    }
    let mut edges = Vec::new();
    if ne > 0 {
        let ends = attribute_layer(mesh, "edata", ".edge_verts")?.get_u32_vec("data");
        if ends.len() != ne * 2 {
            return Err("invalid edge array".into());
        }
        for pair in ends.as_chunks::<2>().0 {
            let (a, b) = (pair[0] as usize, pair[1] as usize);
            if !boundaries.contains(&[a.min(b), a.max(b)]) {
                edges.push([a, b]);
            }
        }
    }
    Ok(geometry(vertices, edges, faces))
}

// Blender 5 stores each attribute in a separate DATA block scoped to the mesh ID.
// Keep serialized addresses stable and update both the DNA size and block byte length.
#[derive(Default)]
struct MeshResize {
    lengths: BTreeMap<(u64, u64), usize>,
    records: BTreeMap<(u64, u64), Vec<u8>>,
}

impl MeshResize {
    fn plan(&mut self, block: &Instance<'_>, counts: [usize; 4]) -> Result<(), String> {
        if !block.fields.contains_key("attribute_storage")
            || has_pointer(block, "key")
            || has_pointer(block, "dvert")
            || has_pointer(block, "mselect")
        {
            return Err("resizing requires Blender 5 attribute arrays without shape keys, deform weights or selection history".into());
        }
        let owner = block.memory_address().get();
        let mut record = block.data.data().to_vec();
        let mut old = [0; 4];
        for (i, field) in ["totvert", "totedge", "totpoly", "totloop"]
            .iter()
            .enumerate()
        {
            old[i] = usize::try_from(block.get_i32(field)).map_err(|_| "invalid domain size")?;
            if old[i] == counts[i] {
                continue;
            }
            if old[i] == 0 || counts[i] == 0 {
                return Err("cannot create or remove a mesh domain yet".into());
            }
            let size = i32::try_from(counts[i]).map_err(|_| "mesh domain too large")?;
            let start = block.fields[*field].data_start;
            record[start..start + 4].copy_from_slice(&size.to_le_bytes());
        }
        self.records.insert((owner, owner), record);
        let pointer = |obj: &Instance<'_>, field: &str| {
            u64::from_le_bytes(
                obj.data
                    .get(obj.fields[field].data_start, 8)
                    .try_into()
                    .unwrap(),
            )
        };
        if counts[2] != old[2] {
            self.lengths.insert(
                (owner, pointer(block, "poly_offset_indices")),
                (counts[2] + 1) * 4,
            );
        }
        for attr in block.get("attribute_storage").get_iter("dna_attributes") {
            let domain = attr.get_u8("domain") as usize;
            if domain >= 4 {
                return Err("unsupported mesh attribute domain".into());
            }
            if counts[domain] == old[domain] {
                continue;
            }
            let stride = match attr.get_i16("data_type") {
                0 | 1 => 1,
                2 | 3 | 5 | 9 => 4,
                4 | 6 => 8,
                7 => 12,
                8 => 64,
                10 | 11 => 16,
                _ => return Err("unsupported attribute type for resize".into()),
            };
            if attr.get_u8("storage_type") == 1 && attr.get("data").type_name == "AttributeSingle" {
                continue;
            }
            if attr.get_u8("storage_type") != 0 {
                return Err("unsupported attribute storage for resize".into());
            }
            let array = attr.get("data");
            if array.fields.contains_key("is_single") && array.get_u8("is_single") != 0 {
                return Err("single-value attribute cannot be resized".into());
            }
            let mut descriptor = array.data.data().to_vec();
            let start = array.fields["size"].data_start;
            descriptor[start..start + 8].copy_from_slice(&(counts[domain] as i64).to_le_bytes());
            let addr = pointer(&array, "data");
            if addr == 0
                || self
                    .lengths
                    .insert((owner, addr), stride * counts[domain])
                    .is_some()
            {
                return Err("invalid or shared mesh array".into());
            }
            self.records
                .insert((owner, pointer(&attr, "data")), descriptor);
        }
        Ok(())
    }

    fn apply(mut self, bytes: &mut Vec<u8>) -> Result<(), String> {
        if self.records.is_empty() {
            return Ok(());
        }
        let mut output = bytes[..17].to_vec();
        let mut cursor = 17;
        let mut owner = 0;
        while !self.records.is_empty() || !self.lengths.is_empty() {
            let header = bytes
                .get(cursor..cursor + 32)
                .ok_or("missing mesh resize block")?;
            let addr = u64::from_le_bytes(header[8..16].try_into().unwrap());
            let length = u64::from_le_bytes(header[16..24].try_into().unwrap()) as usize;
            if &header[..4] != b"DATA" {
                owner = addr;
            }
            cursor += 32;
            let data = bytes
                .get(cursor..cursor.checked_add(length).ok_or("block overflow")?)
                .ok_or("truncated mesh block")?;
            let key = (owner, addr);
            let new_length = self.lengths.remove(&key).unwrap_or(length);
            if new_length != length && header[4..8] != [0; 4] {
                return Err("expected raw attribute block".into());
            }
            output.extend_from_slice(&header[..16]);
            output.extend_from_slice(&(new_length as u64).to_le_bytes());
            output.extend_from_slice(&header[24..]);
            if let Some(record) = self.records.remove(&key) {
                if record.len() != length {
                    return Err("invalid mesh record length".into());
                }
                output.extend(record);
            } else {
                output.extend_from_slice(&data[..length.min(new_length)]);
                output.resize(output.len() + new_length.saturating_sub(length), 0);
            }
            cursor += length;
        }
        output.extend_from_slice(&bytes[cursor..]);
        *bytes = output;
        Ok(())
    }
}

pub fn export_positions(
    template: &str,
    path: &str,
    meshes: BTreeMap<&str, &Mesh>,
    uv_maps: &BTreeMap<String, BTreeMap<String, Vec<[f64; 2]>>>,
    update_topology: bool,
) -> Result<(), String> {
    let mut bytes = Vec::new();
    open_reader(template)?
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    let modern = bytes.starts_with(b"BLENDER17-01v");
    let (pointer_size, big_endian) = match bytes.get(..9) {
        Some(
            [
                b'B',
                b'L',
                b'E',
                b'N',
                b'D',
                b'E',
                b'R',
                width @ (b'_' | b'-'),
                order @ (b'v' | b'V'),
            ],
        ) => (if *width == b'_' { 4 } else { 8 }, *order == b'V'),
        _ if modern => (8, false),
        _ => return Err("unsupported blend header".into()),
    };
    let read_uint = |field: &[u8]| -> u64 {
        let mut value = [0; 8];
        if big_endian {
            value[8 - field.len()..].copy_from_slice(field);
            u64::from_be_bytes(value)
        } else {
            value[..field.len()].copy_from_slice(field);
            u64::from_le_bytes(value)
        }
    };
    if meshes.is_empty() {
        return Err("no mesh datablocks requested".into());
    }
    if uv_maps.keys().any(|key| !meshes.contains_key(key.as_str())) {
        return Err("UV target missing from mesh selection".into());
    }
    let input = bytes.as_slice();
    let (mut updates, mut indices, resize) = std::panic::catch_unwind(move || {
        let mut file = Blend::new(input).map_err(|e| format!("invalid blend: {e:?}"))?;
        let mut resize = MeshResize::default();
        let mut remaining = meshes;
        let mut indices = BTreeMap::new();
        let mut updates = BTreeMap::new();
        for group in mesh_block_groups(&mut file) {
            file.blend.blocks = group;
            for block in file.instances_with_code(*b"ME") {
                let owner = if modern {
                    block.memory_address().get()
                } else {
                    0
                };
                let name = id_name(&block, b"ME")?;
                let Some(mesh) = remaining.remove(name.as_str()) else {
                    continue;
                };

                if let Some(layers) = uv_maps.get(&name) {
                    let count: usize = mesh.faces.iter().map(Vec::len).sum();
                    for (map, coords) in layers {
                        if count == 0 || coords.len() != count {
                            return Err(format!("expected {count} UV pairs for {map}"));
                        }
                        let layer = uv_layer(&block, map)?;
                        let address = read_uint(
                            layer
                                .data
                                .get(layer.fields["data"].data_start, pointer_size),
                        );
                        let mut words = Vec::with_capacity(count * 2);
                        for &x in coords.iter().flatten() {
                            let value = x as f32;
                            if !value.is_finite() {
                                return Err("UV coordinate exceeds Float32 range".into());
                            }
                            words.push(value.to_bits());
                        }
                        if address == 0 || indices.insert((owner, address), words).is_some() {
                            return Err("invalid or shared UV storage".into());
                        }
                    }
                }
                let original = decode(block.clone())?;
                let changed_vertices = original.vertices.len() != mesh.vertices.len();
                if changed_vertices
                    || original.faces != mesh.faces
                    || (original.edges != mesh.edges && stored_edge_order(&block) != mesh.edges)
                {
                    if !update_topology || has_pointer(&block, "mvert") {
                        return Err("mesh topology differs from template".into());
                    }
                    let key = |a: usize, b: usize| [a.min(b), a.max(b)];
                    let mut needed: BTreeSet<_> =
                        mesh.edges.iter().map(|&[a, b]| key(a, b)).collect();
                    let explicit_count = needed.len();
                    for face in &mesh.faces {
                        needed.extend(
                            face.iter()
                                .zip(face.iter().cycle().skip(1))
                                .map(|(&a, &b)| key(a, b)),
                        );
                    }
                    let edge_layer = attribute_layer(&block, "edata", ".edge_verts")?;
                    let mut ends = edge_layer.get_u32_vec("data");
                    let corners = mesh.faces.iter().map(Vec::len).sum::<usize>();
                    if changed_vertices
                        || needed.len() * 2 != ends.len()
                        || original.faces.len() != mesh.faces.len()
                        || original.faces.iter().map(Vec::len).sum::<usize>() != corners
                    {
                        if !modern {
                            return Err("mesh topology differs from template".into());
                        }
                        resize.plan(
                            &block,
                            [mesh.vertices.len(), needed.len(), mesh.faces.len(), corners],
                        )?;
                        ends.resize(needed.len() * 2, u32::MAX);
                    }
                    let mut slots = BTreeMap::new();
                    if mesh.edges.len() == explicit_count && explicit_count == needed.len() {
                        // A complete explicit edge array carries editable edge indices and orientation.
                        for (i, &[a, b]) in mesh.edges.iter().enumerate() {
                            ends[2 * i..2 * i + 2].copy_from_slice(&[a as u32, b as u32]);
                            slots.insert(key(a, b), i as u32);
                        }
                    } else {
                        let mut free = Vec::new();
                        for (i, &[a, b]) in ends.as_chunks::<2>().0.iter().enumerate() {
                            let edge = key(a as usize, b as usize);
                            if needed.remove(&edge) {
                                slots.insert(edge, i as u32);
                            } else {
                                free.push(i);
                            }
                        }
                        for (edge, i) in needed.into_iter().zip(free) {
                            ends[2 * i..2 * i + 2].copy_from_slice(&edge.map(|v| v as u32));
                            slots.insert(edge, i as u32);
                        }
                    }
                    let mut corners = Vec::new();
                    let mut corner_edges = Vec::new();
                    for face in &mesh.faces {
                        for (&a, &b) in face.iter().zip(face.iter().cycle().skip(1)) {
                            corners.push(a as u32);
                            corner_edges.push(slots[&key(a, b)]);
                        }
                    }
                    if !original
                        .faces
                        .iter()
                        .map(Vec::len)
                        .eq(mesh.faces.iter().map(Vec::len))
                    {
                        let field = &block.fields["poly_offset_indices"];
                        let address = read_uint(block.data.get(field.data_start, pointer_size));
                        let mut offsets = Vec::with_capacity(mesh.faces.len() + 1);
                        offsets.push(0u32);
                        for polygon in &mesh.faces {
                            offsets.push(offsets.last().unwrap() + polygon.len() as u32);
                        }
                        if address == 0 || indices.insert((owner, address), offsets).is_some() {
                            return Err("invalid or shared face offset storage".into());
                        }
                    }
                    for (domain, attr, values) in [
                        ("edata", ".edge_verts", ends),
                        ("ldata", ".corner_vert", corners),
                        ("ldata", ".corner_edge", corner_edges),
                    ] {
                        if values.is_empty() {
                            continue;
                        }
                        let layer = attribute_layer(&block, domain, attr)?;
                        let address = read_uint(
                            layer
                                .data
                                .get(layer.fields["data"].data_start, pointer_size),
                        );
                        if address == 0 || indices.insert((owner, address), values).is_some() {
                            return Err("invalid or shared topology storage".into());
                        }
                    }
                }
                if mesh.vertices.is_empty() {
                    continue;
                }
                let (address, stride, co_offset) = if !has_pointer(&block, "mvert") {
                    let layer = attribute_layer(&block, "vdata", "position")?;
                    let field = &layer.fields["data"];
                    let addr = read_uint(layer.data.get(field.data_start, pointer_size));
                    if addr == 0 {
                        return Err("missing position attribute storage".into());
                    }
                    (addr, 12, 0)
                } else {
                    let field = &block.fields["mvert"];
                    let addr = read_uint(block.data.get(field.data_start, pointer_size));
                    let vertex = block
                        .get_iter("mvert")
                        .next()
                        .ok_or("missing vertex array")?;
                    (
                        addr,
                        vertex.data.data().len(),
                        vertex.fields["co"].data_start,
                    )
                };
                if updates
                    .insert((owner, address), (mesh, stride, co_offset))
                    .is_some()
                {
                    return Err("multiple targets share position storage".into());
                }
            }
        }
        if let Some(name) = remaining.keys().next() {
            return Err(format!("unknown mesh datablock {name}"));
        }
        Ok((updates, indices, resize))
    })
    .map_err(|_| "invalid mesh template")??;
    resize.apply(&mut bytes)?;
    {
        let mut owner = 0;
        let mut cursor = if modern { 17 } else { 12 };
        let header_size = if modern { 32 } else { 16 + pointer_size };
        while !updates.is_empty() || !indices.is_empty() {
            let header = bytes
                .get(cursor..cursor + header_size)
                .ok_or("missing vertex block")?;
            let length = if modern {
                usize::try_from(u64::from_le_bytes(header[16..24].try_into().unwrap()))
                    .map_err(|_| "block length overflow")?
            } else {
                read_uint(&header[4..8]) as usize
            };
            let addr = read_uint(&header[8..8 + pointer_size]);
            if modern && &header[..4] != b"DATA" {
                owner = addr;
            }
            cursor += header_size;
            let data = bytes
                .get_mut(cursor..cursor.checked_add(length).ok_or("block length overflow")?)
                .ok_or("invalid block size")?;
            if let Some(values) = indices.remove(&(owner, addr)) {
                if values.len().checked_mul(4) != Some(length) {
                    return Err("invalid mesh index block length".into());
                }
                for (dst, value) in data.as_chunks_mut::<4>().0.iter_mut().zip(values) {
                    *dst = if big_endian {
                        value.to_be_bytes()
                    } else {
                        value.to_le_bytes()
                    };
                }
            }
            if let Some((mesh, stride, co_offset)) = updates.remove(&(owner, addr)) {
                if stride < co_offset + 12
                    || stride.checked_mul(mesh.vertices.len()) != Some(length)
                {
                    return Err("invalid position block stride".into());
                }
                for (record, point) in data.chunks_exact_mut(stride).zip(&mesh.vertices) {
                    for (dst, &v) in record[co_offset..co_offset + 12]
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(point)
                    {
                        let value = v as f32;
                        if !value.is_finite() {
                            return Err("position exceeds blend float range".into());
                        }
                        *dst = if big_endian {
                            value.to_be_bytes()
                        } else {
                            value.to_le_bytes()
                        };
                    }
                }
            }
            cursor += length;
        }
    }
    save(path, &bytes)
}
pub(super) fn save(path: &str, bytes: &[u8]) -> Result<(), String> {
    use std::{io::Write, path::Path};
    let output = Path::new(path);
    let parent = output
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    temporary.write_all(bytes).map_err(|e| e.to_string())?;
    temporary
        .persist_noclobber(output)
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[cfg(test)]
mod resize_tests {
    use super::*;
    #[test]
    fn resize_and_replace_corner_uvs() {
        // Only the mesh, its DATA blocks and DNA from a Blender 5.1 cube with UV layer Atlas.
        let template = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/mesh5.blend.gz");
        let cube = read(template, "Cube", true).unwrap();
        let mut tetra = cube.clone();
        tetra.vertices.truncate(4);
        tetra.vertices[3][2] += 2.;
        tetra.edges.clear();
        tetra.faces = vec![vec![0, 2, 1], vec![0, 1, 3], vec![1, 2, 3], vec![2, 0, 3]];
        let dir = tempfile::tempdir().unwrap();
        let small = dir.path().join("small.blend");
        let small = small.to_str().unwrap();
        let large = dir.path().join("large.blend");
        let large = large.to_str().unwrap();
        let write = |pairs, update| {
            export_positions(
                template,
                small,
                BTreeMap::from([("Cube", &tetra)]),
                &BTreeMap::from([("Cube".into(), BTreeMap::from([("Atlas".into(), pairs)]))]),
                update,
            )
        };
        let uv: Vec<_> = (0..12).map(|i| [i as f64 / 8., -0.5]).collect();
        assert!(write(uv.clone(), false).is_err());
        assert!(write(vec![], true).is_err());
        assert!(!std::path::Path::new(small).exists());
        write(uv.clone(), true).unwrap();
        let saved = read(small, "Cube", true).unwrap();
        assert_eq!(saved.vertices, tetra.vertices);
        assert_eq!(saved.edges.len(), 6);
        assert_eq!(saved.faces, tetra.faces);
        assert_eq!(
            read_uv(small, "Cube", "Atlas").unwrap()["values"],
            serde_json::json!(uv)
        );
        export_positions(
            small,
            large,
            BTreeMap::from([("Cube", &cube)]),
            &BTreeMap::new(),
            true,
        )
        .unwrap();
        let restored = read(large, "Cube", true).unwrap();
        assert_eq!(restored.edges, cube.edges);
        assert_eq!(restored.faces, cube.faces);
        assert_eq!(restored.vertices, cube.vertices);
        let mut expected = uv;
        expected.resize(24, [0., 0.]);
        assert_eq!(
            read_uv(large, "Cube", "Atlas").unwrap()["values"],
            serde_json::json!(expected)
        );
    }
}
