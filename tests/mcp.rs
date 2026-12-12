use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
};

#[test]
fn client_models_and_exports_over_stdio() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_headless-blender"))
        .arg("--mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut rpc = |id: Option<u32>, method: &str, params: Value| -> Value {
        let mut msg = json!({"jsonrpc":"2.0","method":method,"params":params});
        if let Some(id) = id {
            msg["id"] = json!(id);
        }
        writeln!(input, "{msg}").unwrap();
        input.flush().unwrap();
        if id.is_none() {
            return Value::Null;
        }
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], json!(id));
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    };
    let init = rpc(
        Some(1),
        "initialize",
        json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"acceptance","version":"1"}}),
    );
    assert!(init["capabilities"]["tools"].is_object());
    rpc(None, "notifications/initialized", json!({}));
    let listing = rpc(Some(2), "tools/list", json!({}));
    for name in ["scene_command", "node_tree"] {
        assert!(listing["tools"].as_array().unwrap().iter().any(|t| t["name"]==name && t["inputSchema"]["properties"]["command"].is_object()));
    }
    assert!(
        listing["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "bake_mesh")
    );
    for ty in ["GeometryNodeTree", "ShaderNodeTree"] {
        let mut call_node = |id, cmd| {
            rpc(
                Some(id),
                "tools/call",
                json!({"name":"node_tree","arguments":{"command":cmd}}),
            )
        };
        for (mode, expected) in [
            ("LINEAR", 0.25),
            ("STEPPED", 0.0),
            ("SMOOTHSTEP", 0.15625),
            ("SMOOTHERSTEP", 0.103515625),
        ] {
            let tree = json!({"tree_type":ty,"nodes":{"source":{"type":"ShaderNodeValue","value":0.25},"mapped":{"type":"ShaderNodeMapRange","interpolation_type":mode,"inputs":[{"from":"source"},0,1,0,1,2]}}});
            let saved = call_node(362, json!({"op":"put","name":"mapping","tree":tree}));
            assert_ne!(saved["isError"], true, "{saved}");
            let result = call_node(
                363,
                json!({"op":"evaluate","name":"mapping","node":"mapped"}),
            );
            assert_eq!(
                result["content"][0]["text"]
                    .as_str()
                    .unwrap()
                    .parse::<f64>()
                    .unwrap(),
                expected
            );
        }
        let mut tree = json!({"tree_type":ty,"nodes":{"v":{"type":"ShaderNodeValue","value":3},"out":{"type":"ShaderNodeMath","operation":"MULTIPLY","inputs":[{"from":"v"},{"from":"v"}]}}});
        assert_ne!(
            call_node(20, json!({"op":"put","name":ty,"tree":tree}))["isError"],
            true
        );
        tree["nodes"]["out"]["inputs"][0] = json!({"from":"out"});
        assert_eq!(
            call_node(21, json!({"op":"put","name":ty,"tree":tree}))["isError"],
            true
        );
        assert_eq!(
            call_node(22, json!({"op":"evaluate","name":ty,"node":"out"}))["content"][0]["text"],
            "9.0"
        );
        let edit = |edits: Value| json!({"op":"edit","name":ty,"edits":edits});
        let evaluate = json!({"op":"evaluate","name":ty,"node":"out"});
        for (edits, expected) in [
            (
                json!([{"action":"set_default","to":"out","socket":0,"value":7},{"action":"disconnect","to":"out","socket":0}]),
                "21.0",
            ),
            (
                json!([{"action":"put_node","id":"w","node":{"type":"ShaderNodeValue","value":4}},{"action":"connect","from":"w","to":"out","socket":0}]),
                "12.0",
            ),
            (json!([{"action":"remove_node","id":"w"}]), "21.0"),
        ] {
            assert_ne!(call_node(25, edit(edits))["isError"], true);
            assert_eq!(
                call_node(26, evaluate.clone())["content"][0]["text"],
                expected
            );
        }
        let invalid = json!([{"action":"set_default","to":"out","socket":0,"value":99},{"action":"connect","from":"out","to":"out","socket":1}]);
        assert_eq!(call_node(27, edit(invalid))["isError"], true);
        assert_eq!(call_node(28, evaluate)["content"][0]["text"], "21.0");
        tree["nodes"]["out"] =
            json!({"type":"ShaderNodeMath","operation":"POWER","inputs":[0,-2],"use_clamp":true});
        assert_ne!(
            call_node(23, json!({"op":"put","name":ty,"tree":tree}))["isError"],
            true
        );
        assert_eq!(
            call_node(24, json!({"op":"evaluate","name":ty,"node":"out"}))["content"][0]["text"],
            "1.0"
        );
        for (operation, inputs, expected) in [
            ("MULTIPLY_ADD", json!([2,3,{"from":"v"}]), 9.0),
            ("MULTIPLY_ADD", json!([]), 0.75),
            ("FRACT", json!([-1.25]), 0.75),
            ("ROUND", json!([-1.5]), -1.0),
            ("MODULO", json!([-5, 3]), -2.0),
            ("FLOORED_MODULO", json!([-5, 3]), 1.0),
            ("INVERSE_SQRT", json!([0]), 0.0),
            ("POWER", json!([-2, 3]), -8.),
            ("POWER", json!([-2, 0.5]), 0.),
            ("POWER", json!([0, 0]), 1.),
            ("LOGARITHM", json!([8, 2]), 3.),
            ("LOGARITHM", json!([8, 1]), 0.),
            ("EXPONENT", json!([0]), 1.),
            ("SIGN", json!([-1]), -1.),
            ("COMPARE", json!([1, 1.5, 0.5]), 1.),
            ("SNAP", json!([-3, 2]), -4.),
            ("SNAP", json!([3, 0]), 0.),
            ("WRAP", json!([-1, 5, 2]), 2.),
            ("WRAP", json!([8, 2, 2]), 2.),
            ("PINGPONG", json!([-3, 2]), 1.),
            ("SMOOTH_MIN", json!([1, 1, 3]), 0.5),
            ("SMOOTH_MAX", json!([1, 1, 3]), 1.5),
            ("SINH", json!([0]), 0.),
            ("COSH", json!([0]), 1.),
            ("TANH", json!([0]), 0.),
            ("ARCSINE", json!([2]), std::f32::consts::FRAC_PI_2),
            ("ARCCOSINE", json!([-2]), std::f32::consts::PI),
            ("ARCTANGENT", json!([0]), 0.),
        ] {
            tree["nodes"]["out"] =
                json!({"type":"ShaderNodeMath","operation":operation,"inputs":inputs});
            assert_ne!(
                call_node(23, json!({"op":"put","name":ty,"tree":tree}))["isError"],
                true
            );
            let reply = call_node(24, json!({"op":"evaluate","name":ty,"node":"out"}));
            let actual = reply["content"][0]["text"]
                .as_str()
                .unwrap()
                .parse::<f32>()
                .unwrap();
            if matches!(operation, "ARCSINE" | "ARCCOSINE") {
                assert!(
                    actual.to_bits().abs_diff(expected.to_bits()) <= 1,
                    "{operation}: {actual}"
                );
            } else {
                assert_eq!(actual, expected, "{operation}");
            }
        }
    }
    let mut line_call = |id, command| {
        rpc(
            Some(id),
            "tools/call",
            json!({"name":"node_tree","arguments":{"command":command}}),
        )
    };
    for (mode, count_mode, z) in [
        ("OFFSET", "TOTAL", vec![1., 6., 11.]),
        ("END_POINTS", "TOTAL", vec![1., 3., 5.]),
        ("END_POINTS", "RESOLUTION", vec![1., 2.5, 4.]),
    ] {
        let mut tree = json!({"tree_type":"GeometryNodeTree","nodes":{"n":{"type":"ShaderNodeValue","value":3},"line":{"type":"GeometryNodeMeshLine","mode":mode,"count_mode":count_mode,"count":{"from":"n"},"resolution":1.5,"start":[0,0,1],"offset":[0,0,5]}}});
        assert_ne!(
            line_call(29, json!({"op":"put","name":"line","tree":tree}))["isError"],
            true
        );
        let reply = line_call(30, json!({"op":"evaluate","name":"line","node":"line"}));
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let vertices: Vec<_> = z.iter().map(|v| json!([0.0, 0.0, v])).collect();
        assert_eq!(
            mesh,
            json!({"vertices":vertices,"edges":[[0,1],[1,2]],"faces":[]})
        );
        tree["tree_type"] = json!("ShaderNodeTree");
        assert_eq!(
            line_call(31, json!({"op":"put","name":"invalid","tree":tree}))["isError"],
            true
        );
    }
    for (mode, count, end, expected) in [
        ("TOTAL", 0, 1., json!([])),
        ("TOTAL", 1, 3., json!([[0., 0., 0.]])),
        ("RESOLUTION", 0, 0.25, json!([[0., 0., 0.]])),
        ("RESOLUTION", 0, 0., json!([[0., 0., 0.]])),
        // Blender adds one in float precision before converting the count to an integer.
        (
            "RESOLUTION",
            0,
            f32::from_bits(1f32.to_bits() - 1),
            json!([[0., 0., 0.], [0., 0., 1.]]),
        ),
    ] {
        let tree = json!({"tree_type":"GeometryNodeTree","nodes":{"line":{"type":"GeometryNodeMeshLine","mode":"END_POINTS","count_mode":mode,"count":count,"offset":[0,0,end]}}});
        assert_ne!(
            line_call(114, json!({"op":"put","name":"line_boundary","tree":tree}))["isError"],
            true
        );
        let reply = line_call(
            115,
            json!({"op":"evaluate","name":"line_boundary","node":"line"}),
        );
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(mesh["vertices"], expected);
    }
    for (fill, count, faces) in [
        ("NONE", 4, json!([])),
        ("NGON", 4, json!([[0, 1, 2, 3]])),
        (
            "TRIANGLE_FAN",
            4,
            json!([[0, 1, 4], [1, 2, 4], [2, 3, 4], [3, 0, 4]]),
        ),
        ("TRIANGLE_FAN", 2, json!([])),
    ] {
        let tree = json!({"tree_type":"GeometryNodeTree","nodes":{
            "count":{"type":"ShaderNodeValue","value":count},
            "circle":{"type":"GeometryNodeMeshCircle","fill_type":fill,"inputs":[{"from":"count"},2]},
            "move":{"type":"GeometryNodeTransform","geometry":{"from":"circle"},"translation":[0,0,3]}
        }});
        assert_ne!(
            line_call(116, json!({"op":"put","name":"circle","tree":tree}))["isError"],
            true
        );
        let reply = line_call(117, json!({"op":"evaluate","name":"circle","node":"move"}));
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(mesh["faces"], faces);
        let mut edges = vec![];
        if count >= 3 {
            edges.extend([[0, 1], [1, 2], [2, 3], [3, 0]]);
            assert_eq!(mesh["vertices"][0], json!([2., 0., 3.]));
            if fill == "TRIANGLE_FAN" {
                edges.extend([[4, 0], [4, 1], [4, 2], [4, 3]]);
                assert_eq!(mesh["vertices"][4], json!([0., 0., 3.]));
            }
        } else {
            assert_eq!(mesh["vertices"], json!([]));
        }
        assert_eq!(mesh["edges"], json!(edges));
    }
    for (width, expected_edges, expected_faces) in [
        (
            2,
            json!([[0, 1], [2, 3], [0, 2], [1, 3]]),
            json!([[0, 2, 3, 1]]),
        ),
        (1, json!([[0, 1]]), json!([])),
        (0, json!([]), json!([])),
    ] {
        let tree = json!({"tree_type":"GeometryNodeTree","nodes":{"n":{"type":"ShaderNodeValue","value":width},"grid":{"type":"GeometryNodeMeshGrid","inputs":[4,2,{"from":"n"},2]}}});
        assert_ne!(
            line_call(38, json!({"op":"put","name":"grid","tree":tree}))["isError"],
            true
        );
        let reply = line_call(39, json!({"op":"evaluate","name":"grid","node":"grid"}));
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(mesh["edges"], expected_edges);
        assert_eq!(mesh["faces"], expected_faces);
        if width == 2 {
            assert_eq!(
                mesh["vertices"],
                json!([
                    [-2.0, -1.0, 0.0],
                    [-2.0, 1.0, 0.0],
                    [2.0, -1.0, 0.0],
                    [2.0, 1.0, 0.0]
                ])
            );
        }
    }
    for (sx, sy, nx) in [(4, 2, 3), (-4, 2, 3), (0, 2, 3), (4, 0, 3), (4, 2, 1)] {
        let tree = json!({"tree_type":"GeometryNodeTree","nodes":{"grid":{"type":"GeometryNodeMeshGrid","inputs":[sx,sy,nx,2]}}});
        assert_ne!(
            line_call(40, json!({"op":"put","name":"uv","tree":tree}))["isError"],
            true
        );
        let reply = line_call(
            41,
            json!({"op":"evaluate","name":"uv","node":"grid","output":"UV Map"}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let u = if sx == 0 { 0. } else { 1. };
        let v = if sy == 0 { 0. } else { 1. };
        let expected = if nx == 1 {
            json!([])
        } else {
            json!([
                [0., 0., 0.],
                [u * 0.5, 0., 0.],
                [u * 0.5, v, 0.],
                [0., v, 0.],
                [u * 0.5, 0., 0.],
                [u, 0., 0.],
                [u, v, 0.],
                [u * 0.5, v, 0.]
            ])
        };
        assert_eq!(result, json!({"domain":"CORNER","values":expected}));
    }
    let mut shader = json!({"tree_type":"ShaderNodeTree","nodes":{"light":{"type":"ShaderNodeEmission"},"power":{"type":"ShaderNodeValue","value":4}}});
    for (node, rgb) in [
        (json!({"type":"ShaderNodeEmission"}), json!([1.0, 1.0, 1.0])),
        (
            json!({"type":"ShaderNodeEmission","color":[0.25,0.5,1,0],"strength":{"from":"power"}}),
            json!([1.0, 2.0, 4.0]),
        ),
    ] {
        shader["nodes"]["light"] = node;
        assert_ne!(
            line_call(42, json!({"op":"put","name":"material","tree":shader}))["isError"],
            true
        );
        let reply = line_call(
            43,
            json!({"op":"evaluate","name":"material","node":"light","output":"Emission"}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result, json!({"closure":"emission","radiance":rgb}));
    }
    let edit_shader = |edits: Value| json!({"op":"edit","name":"material","edits":edits});
    let surface = json!({"op":"evaluate","name":"material","node":"output","output":"Surface"});
    assert_ne!(
        line_call(
            45,
            edit_shader(json!([
                {"action":"put_node","id":"output","node":{"type":"ShaderNodeOutputMaterial"}},
                {"action":"connect","from":"light","to":"output","socket":0},
                {"action":"put_node","id":"power","node":{"type":"ShaderNodeValue","value":8}}
            ]))
        )["isError"],
        true
    );
    assert_eq!(
        line_call(
            46,
            edit_shader(json!([{"action":"connect","from":"power","to":"output","socket":0}]))
        )["isError"],
        true
    );
    let reply = line_call(47, surface.clone());
    let closure: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        closure,
        json!({"closure":"emission","radiance":[2.0,4.0,8.0]})
    );
    assert_ne!(
        line_call(
            48,
            edit_shader(json!([{"action":"remove_node","id":"light"}]))
        )["isError"],
        true
    );
    assert_eq!(line_call(49, surface)["content"][0]["text"], "null");
    shader["tree_type"] = json!("GeometryNodeTree");
    assert_eq!(
        line_call(44, json!({"op":"put","name":"material","tree":shader}))["isError"],
        true
    );
    let mut call = |id, command| {
        rpc(
            Some(id),
            "tools/call",
            json!({"name":"scene_command","arguments":{"command":command}}),
        )
    };
    let cube = json!({"op":"cube","name":"Box","size":2});
    assert_ne!(call(3, cube.clone())["isError"], true);
    assert_eq!(call(4, cube)["isError"], true);
    let exported = call(5, json!({"op":"obj"}));
    let obj = exported["content"][0]["text"].as_str().unwrap();
    assert_eq!(obj.lines().filter(|l| l.starts_with("v ")).count(), 8);
    assert_eq!(obj.lines().filter(|l| l.starts_with("f ")).count(), 6);
    let divided = call(6, json!({"op":"subdivide","name":"Box"}));
    let counts: Value =
        serde_json::from_str(divided["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(counts, json!({"faces":24,"vertices":26}));
    let scene = call(7, json!({"op":"scene"}));
    let meshes: Value =
        serde_json::from_str(scene["content"][0]["text"].as_str().unwrap()).unwrap();
    for coordinate in meshes["Box"]["vertices"][0].as_array().unwrap() {
        assert!((coordinate.as_f64().unwrap() + 5.0 / 9.0).abs() < 1e-12);
    }
    let plane = json!({"op":"mesh","name":"Plane","mesh":{"vertices":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],"faces":[[0,1,2,3]]}});
    assert_ne!(call(8, plane)["isError"], true);
    assert_ne!(
        call(9, json!({"op":"subdivide","name":"Plane"}))["isError"],
        true
    );
    let scene = call(10, json!({"op":"scene"}));
    let meshes: Value =
        serde_json::from_str(scene["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(meshes["Plane"]["vertices"][0], json!([0.125, 0.125, 0.0]));
    assert_eq!(meshes["Plane"]["vertices"].as_array().unwrap().len(), 9);
    assert_eq!(meshes["Plane"]["faces"].as_array().unwrap().len(), 4);
    let imported = call(
        11,
        json!({"op":"import_obj","text":"v 0 0 0\nv 1 0 0\nv 0 1 0\no Left\nf -3 -2 -1\no Right\nf 3 2 1"}),
    );
    assert_ne!(imported["isError"], true);
    let before = call(12, json!({"op":"scene"}));
    let meshes: Value =
        serde_json::from_str(before["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(meshes["Left"]["faces"], json!([[0, 1, 2]]));
    assert_eq!(meshes["Right"]["faces"], json!([[2, 1, 0]]));
    assert!(meshes.get("Object").is_none());
    let conflict = call(
        13,
        json!({"op":"import_obj","text":"o A\nv 0 0 0\no Box\nv 1 1 1"}),
    );
    assert_eq!(conflict["isError"], true);
    assert_eq!(before, call(14, json!({"op":"scene"})));
    assert_ne!(
        call(15, json!({"op":"subdivide","name":"Left"}))["isError"],
        true
    );
    let exported = call(16, json!({"op":"obj"}));
    assert!(
        exported["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("o Left\n")
    );
    let sheet = json!({"op":"mesh","name":"Sheet","mesh":{"vertices":[[0,0,0],[1,0,0],[1,1,0],[0,1,0]],"faces":[[0,1,2],[0,2,3]]}});
    assert_ne!(call(17, sheet)["isError"], true);
    let extrusion = call(
        18,
        json!({"op":"extrude","name":"Sheet","faces":[0,1],"offset":[0,0,2],"keep_base":true}),
    );
    let result: Value =
        serde_json::from_str(extrusion["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result, json!({"side_count":4,"cap_faces":[2,3]}));
    let state = call(19, json!({"op":"scene"}));
    let meshes: Value =
        serde_json::from_str(state["content"][0]["text"].as_str().unwrap()).unwrap();
    let sheet = &meshes["Sheet"];
    assert_eq!(sheet["vertices"][6], json!([1.0, 1.0, 2.0]));
    assert_eq!(sheet["faces"][0], json!([2, 1, 0]));
    assert_eq!(sheet["faces"][2], json!([4, 5, 6]));
    assert_eq!(sheet["faces"].as_array().unwrap().len(), 8);
    for wall in &sheet["faces"].as_array().unwrap()[4..] {
        let a = wall[0].as_u64().unwrap();
        let b = wall[1].as_u64().unwrap();
        assert_ne!((a.min(b), a.max(b)), (0, 2));
    }
    let baked = rpc(
        Some(32),
        "tools/call",
        json!({"name":"bake_mesh","arguments":{"tree":"line","node":"line","object":"Wire"}}),
    );
    assert_ne!(baked["isError"], true);
    let mut scene_call = |id, command| {
        rpc(
            Some(id),
            "tools/call",
            json!({"name":"scene_command","arguments":{"command":command}}),
        )
    };
    let scene = scene_call(33, json!({"op":"scene"}));
    let snapshot: Value =
        serde_json::from_str(scene["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(snapshot["Wire"]["edges"], json!([[0, 1], [1, 2]]));
    let exported = scene_call(34, json!({"op":"obj"}));
    let text = exported["content"][0]["text"].as_str().unwrap();
    assert_eq!(text.lines().filter(|l| l.starts_with("l ")).count(), 2);
    for name in snapshot.as_object().unwrap().keys() {
        assert_ne!(
            scene_call(35, json!({"op":"remove","name":name}))["isError"],
            true
        );
    }
    assert_ne!(
        scene_call(36, json!({"op":"import_obj","text":text}))["isError"],
        true
    );
    let restored = scene_call(37, json!({"op":"scene"}));
    assert_eq!(restored, scene);
    let mut tool_call = |id, name: &str, args: Value| {
        rpc(
            Some(id),
            "tools/call",
            json!({"name":name,"arguments":args}),
        )
    };
    for (curve, expected) in [
        ("linear", 0.25),
        ("smooth", 0.15625),
        ("sharp", 0.0625),
        ("smoother", 0.103515625),
        ("root", 0.5),
        ("constant", 1.),
        ("sphere", 0.4375_f64.sqrt()),
        ("pow4", 1. / 256.),
        ("inverse_square", 0.4375),
    ] {
        let mut command = |id, cmd| tool_call(id, "scene_command", json!({"command":cmd}));
        let mesh = json!({"vertices":[[0,0,0],[0.75,0,0],[1.25,0,0]],"faces":[]});
        assert_ne!(
            command(372, json!({"op":"mesh","name":"falloff_test","mesh":mesh}))["isError"],
            true
        );
        let reply = command(
            373,
            json!({"op":"sculpt_stroke","name":"falloff_test","falloff":curve,"samples":[{"brush":"grab","center":[0,0,0],"radius":1,"delta":[0,0,1]}]}),
        );
        assert_ne!(reply["isError"], true, "{reply}");
        let reply = command(374, json!({"op":"evaluated_mesh","name":"falloff_test"}));
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let z = |i: usize| mesh["vertices"][i][2].as_f64().unwrap();
        assert_eq!((z(0), z(2)), (1., 0.));
        assert!((z(1) - expected).abs() < 1e-12, "{curve}");
        assert_ne!(
            command(375, json!({"op":"remove","name":"falloff_test"}))["isError"],
            true
        );
    }
    for (reverse, expected) in [(false, [3, 2]), (true, [5, 0])] {
        let mut edit_mesh =
            |id, command| tool_call(id, "scene_command", json!({"command":command}));
        let mesh = json!({"vertices":[[0,0,0],[1,0,0],[2,0,0],[0,1,0],[1,1,0],[2,1,0]],"faces":[[0,1,4,3],[1,2,5,4]]});
        assert_ne!(
            edit_mesh(364, json!({"op":"mesh","name":"strip","mesh":mesh}))["isError"],
            true
        );
        let rotated = edit_mesh(
            365,
            json!({"op":"rotate_edge","name":"strip","edge":[1,4],"reverse":reverse}),
        );
        let value: Value =
            serde_json::from_str(rotated["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(value["edge"], json!(expected));
        assert_eq!(
            edit_mesh(366, json!({"op":"rotate_edge","name":"strip","edge":[1,4]}))["isError"],
            true
        );
        let result = edit_mesh(367, json!({"op":"evaluated_mesh","name":"strip"}));
        let value: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            value["faces"],
            if reverse {
                json!([[5, 4, 3, 0], [0, 1, 2, 5]])
            } else {
                json!([[3, 0, 1, 2], [2, 5, 4, 3]])
            }
        );
        assert_ne!(
            edit_mesh(368, json!({"op":"remove","name":"strip"}))["isError"],
            true
        );
    }
    let binding = json!({"object":"Box","command":{"op":"bind","tree":"material","node":"output"}});
    assert_ne!(tool_call(50, "object_material", binding)["isError"], true);
    let edits = json!([{"action":"put_node","id":"emit","node":{"type":"ShaderNodeEmission","strength":3}},{"action":"connect","from":"emit","to":"output","socket":0}]);
    assert_ne!(
        tool_call(
            51,
            "node_tree",
            json!({"command":{"op":"edit","name":"material","edits":edits}})
        )["isError"],
        true
    );
    assert_ne!(
        tool_call(
            52,
            "scene_command",
            json!({"command":{"op":"subdivide","name":"Box"}})
        )["isError"],
        true
    );
    let invalid = json!({"object":"Box","command":{"op":"bind","tree":"material","node":"power"}});
    assert_eq!(tool_call(53, "object_material", invalid)["isError"], true);
    let eval = json!({"object":"Box","command":{"op":"evaluate"}});
    let reply = tool_call(54, "object_material", eval.clone());
    let surface: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        surface,
        json!({"closure":"emission","radiance":[3.0,3.0,3.0]})
    );
    assert_ne!(
        tool_call(
            55,
            "object_material",
            json!({"object":"Box","command":{"op":"unbind"}})
        )["isError"],
        true
    );
    assert_eq!(
        tool_call(56, "object_material", eval)["content"][0]["text"],
        "null"
    );
    for (object, x, z, width) in [
        ("Lit", 100., 0., 3.),
        ("Occluder", 100., 1., 1.),
        ("BehindCamera", 101., 4., 1.),
    ] {
        let mesh = json!({"vertices":[[x-width/2.,-0.5,z],[x+width/2.,-0.5,z],[x+width/2.,0.5,z],[x-width/2.,0.5,z]],"faces":[[0,1,2,3]]});
        assert_ne!(
            tool_call(
                57,
                "scene_command",
                json!({"command":{"op":"mesh","name":object,"mesh":mesh}})
            )["isError"],
            true
        );
    }
    assert_ne!(
        tool_call(
            58,
            "object_material",
            json!({"object":"Lit","command":{"op":"bind","tree":"material","node":"output"}})
        )["isError"],
        true
    );
    let reply = tool_call(
        59,
        "render_emission",
        json!({"position":[100,0,3],"span":5,"width":5,"height":1,"background":[0.5,0.25,0.0]}),
    );
    let image: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        image["pixels"],
        json!([
            [0.5, 0.25, 0.0],
            [3.0, 3.0, 3.0],
            [0.0, 0.0, 0.0],
            [3.0, 3.0, 3.0],
            [0.5, 0.25, 0.0]
        ])
    );
    for (name, y, radius) in [("Wall", 0., 1.5), ("Panel", -1., 0.5)] {
        let vertices = json!([
            [200. - radius, y, 0.5],
            [200. + radius, y, 0.5],
            [200. + radius, y, 1.5],
            [200. - radius, y, 1.5]
        ]);
        assert_ne!(
            tool_call(
                60,
                "scene_command",
                json!({"command":{"op":"mesh","name":name,"mesh":{"vertices":vertices,"faces":[[0,1,2,3]]}}})
            )["isError"],
            true
        );
    }
    assert_ne!(
        tool_call(
            61,
            "object_material",
            json!({"object":"Wall","command":{"op":"bind","tree":"material","node":"output"}})
        )["isError"],
        true
    );
    let mut camera = json!({"position":[200,-3,0],"rotation_euler":[std::f64::consts::FRAC_PI_2,0,0],"span":3,"width":3,"height":3,"background":[1,0,0]});
    let bright = json!([3.0, 3.0, 3.0]);
    let black = json!([0.0, 0.0, 0.0]);
    let bg = json!([1.0, 0.0, 0.0]);
    for (near, far, top) in [
        (0., 5., json!([bright, black, bright])),
        (2.5, 5., json!([bright, bright, bright])),
        (0., 2.5, json!([bg, black, bg])),
    ] {
        camera["clip_start"] = json!(near);
        camera["clip_end"] = json!(far);
        let reply = tool_call(62, "render_emission", camera.clone());
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let pixels = frame["pixels"].as_array().unwrap();
        assert_eq!(&pixels[..3], top.as_array().unwrap());
        assert!(pixels[3..].iter().all(|p| p == &bg));
    }
    for (name, vertices) in [
        (
            "LensTest",
            json!([
                [298.95, -1, 0],
                [301.05, -1, 0],
                [301.05, 1, 0],
                [298.95, 1, 0]
            ]),
        ),
        (
            "NearTest",
            json!([[399, -1, 0], [401, -1, -2], [401, 1, -2], [399, 1, 0]]),
        ),
    ] {
        let command =
            json!({"op":"mesh","name":name,"mesh":{"vertices":vertices,"faces":[[0,1,2,3]]}});
        assert_ne!(
            tool_call(63, "scene_command", json!({"command":command}))["isError"],
            true
        );
    }
    for (x, z, mask) in [
        (300., 1., [true; 5]),
        (300., 3., [false, false, true, false, false]),
        (400., 0., [false, false, true, true, false]),
    ] {
        let camera = json!({"position":[x,0,z],"horizontal_fov":std::f64::consts::FRAC_PI_2,"clip_start":1,"clip_end":4,"width":5,"height":1,"background":[1,0,0]});
        let reply = tool_call(64, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            frame["pixels"],
            json!(mask.map(|hit| if hit { black.clone() } else { bg.clone() }))
        );
    }
    let exr_dir = tempfile::tempdir().unwrap();
    let path = exr_dir.path().join("hdr.exr");
    let args = json!({"path":path,"camera":{"position":[900,0,2],"width":3,"height":2,"span":1,"background":[8,0.03125,0.12345678],"pixel_aspect":[2,1]}});
    assert_ne!(tool_call(369, "render_exr", args.clone())["isError"], true);
    assert_eq!(tool_call(370, "render_exr", args)["isError"], true);
    let hdr = exr::prelude::read_first_rgba_layer_from_file(
        &path,
        |size, _| vec![vec![[0.; 4]; size.width()]; size.height()],
        |pixels, pos, (r, g, b, a): (f32, f32, f32, f32)| pixels[pos.y()][pos.x()] = [r, g, b, a],
    )
    .unwrap();
    assert_eq!(hdr.attributes.pixel_aspect, 2.);
    assert_eq!(
        hdr.layer_data.channel_data.pixels,
        vec![vec![[8., 0.03125, 0.12345678, 1.]; 3]; 2]
    );
    let reply = tool_call(
        65,
        "render_png",
        json!({"position":[200,-3,0],"rotation_euler":[std::f64::consts::FRAC_PI_2,0,0],"span":3,"width":3,"height":3,"background":[0.5,0.003,0.25]}),
    );
    let image = &reply["content"][0];
    assert_eq!(image["type"], "image");
    assert_eq!(image["mimeType"], "image/png");
    use base64::prelude::*;
    let bytes = BASE64_STANDARD
        .decode(image["data"].as_str().unwrap())
        .unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    assert!(decoder.info().srgb.is_some());
    let mut buffer = vec![0; decoder.output_buffer_size().unwrap()];
    let info = decoder.next_frame(&mut buffer).unwrap();
    assert_eq!(
        (info.width, info.height, info.color_type),
        (3, 3, png::ColorType::Rgb)
    );
    assert_eq!(&buffer[..9], &[255, 255, 255, 0, 0, 0, 255, 255, 255]);
    assert_eq!(buffer[9..], [188, 10, 137].repeat(6));
    let camera = json!({"position":[200,-3,0],"rotation_euler":[std::f64::consts::FRAC_PI_2,0,0],"span":3,"width":3,"height":3,"background":[1,0,0],"film_transparent":true});
    let reply = tool_call(66, "render_emission", camera.clone());
    let frame: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(frame["alpha"], json!([1., 1., 1., 0., 0., 0., 0., 0., 0.]));
    let reply = tool_call(67, "render_png", camera);
    let bytes = BASE64_STANDARD
        .decode(reply["content"][0]["data"].as_str().unwrap())
        .unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut rgba = vec![0; decoder.output_buffer_size().unwrap()];
    let info = decoder.next_frame(&mut rgba).unwrap();
    assert_eq!(info.color_type, png::ColorType::Rgba);
    assert_eq!(
        rgba[..12],
        [255, 255, 255, 255, 0, 0, 0, 255, 255, 255, 255, 255]
    );
    assert_eq!(rgba[12..], [0; 24]);
    let edits = json!([{"action":"set_default","to":"emit","socket":1,"value":0.5}]);
    assert_ne!(
        tool_call(
            68,
            "node_tree",
            json!({"command":{"op":"edit","name":"material","edits":edits}})
        )["isError"],
        true
    );
    let edge = json!({"position":[98.5,0,3],"width":1,"height":1,"span":1,"samples_per_axis":2,"film_transparent":true});
    let reply = tool_call(69, "render_emission", edge.clone());
    let frame: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(frame["pixels"], json!([[0.25, 0.25, 0.25]]));
    assert_eq!(frame["alpha"], json!([0.5]));
    let reply = tool_call(70, "render_png", edge);
    let bytes = BASE64_STANDARD
        .decode(reply["content"][0]["data"].as_str().unwrap())
        .unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let mut pixel = [0; 4];
    decoder.next_frame(&mut pixel).unwrap();
    assert_eq!(pixel, [188, 188, 188, 128]);
    let edits = json!([
        {"action":"put_node","id":"red","node":{"type":"ShaderNodeEmission","color":[1,0,0,1],"strength":2}},
        {"action":"put_node","id":"sum","node":{"type":"ShaderNodeAddShader","inputs":[{"from":"emit"},null]}},
        {"action":"connect","from":"red","to":"sum","socket":1},
        {"action":"connect","from":"sum","to":"output","socket":0}
    ]);
    assert_ne!(
        tool_call(
            71,
            "node_tree",
            json!({"command":{"op":"edit","name":"material","edits":edits}})
        )["isError"],
        true
    );
    let camera = json!({"position":[99,0,3],"width":1,"height":1,"span":0.1});
    let reply = tool_call(72, "render_emission", camera.clone());
    let frame: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(frame["pixels"], json!([[2.5, 0.5, 0.5]]));
    assert_ne!(
        tool_call(
            73,
            "node_tree",
            json!({"command":{"op":"edit","name":"material","edits":[{"action":"disconnect","to":"sum","socket":0}]}})
        )["isError"],
        true
    );
    let reply = tool_call(74, "render_emission", camera);
    let frame: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(frame["pixels"], json!([[2.0, 0.0, 0.0]]));
    let edits = json!([
        {"action":"put_node","id":"mix","node":{"type":"ShaderNodeMixShader"}},
        {"action":"connect","from":"emit","to":"mix","socket":1},
        {"action":"connect","from":"red","to":"mix","socket":2},
        {"action":"connect","from":"power","to":"mix","socket":0},
        {"action":"connect","from":"mix","to":"output","socket":0}
    ]);
    assert_ne!(
        tool_call(
            75,
            "node_tree",
            json!({"command":{"op":"edit","name":"material","edits":edits}})
        )["isError"],
        true
    );
    for (factor, pixel) in [
        (0.25, [0.875, 0.375, 0.375]),
        (-2., [0.5; 3]),
        (3., [2., 0., 0.]),
    ] {
        let edits = json!([{"action":"put_node","id":"power","node":{"type":"ShaderNodeValue","value":factor}}]);
        assert_ne!(
            tool_call(
                76,
                "node_tree",
                json!({"command":{"op":"edit","name":"material","edits":edits}})
            )["isError"],
            true
        );
        let reply = tool_call(
            77,
            "render_emission",
            json!({"position":[99,0,3],"width":1,"height":1,"span":0.1}),
        );
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(frame["pixels"], json!([pixel]));
    }
    for (edits, pixel) in [
        (
            json!([{"action":"put_node","id":"tint","node":{"type":"ShaderNodeRGB","color":[0,0.25,1,0.5]}},{"action":"connect","from":"tint","to":"red","socket":0}]),
            [0., 0.5, 2.],
        ),
        (
            json!([{"action":"put_node","id":"tint","node":{"type":"ShaderNodeRGB","color":[0,1,0,1]}}]),
            [0., 2., 0.],
        ),
        (json!([{"action":"remove_node","id":"tint"}]), [2., 0., 0.]),
    ] {
        assert_ne!(
            tool_call(
                78,
                "node_tree",
                json!({"command":{"op":"edit","name":"material","edits":edits}})
            )["isError"],
            true
        );
        let reply = tool_call(
            79,
            "render_emission",
            json!({"position":[99,0,3],"width":1,"height":1,"span":0.1}),
        );
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(frame["pixels"], json!([pixel]));
    }
    for (mode, expected) in [
        ("RGB", [1., 2., 0.5]),
        ("HSV", [0., 0.5, 0.5]),
        ("HSL", [0., 1., 1.]),
    ] {
        let edits = json!([
            {"action":"put_node","id":"channel","node":{"type":"ShaderNodeValue","value":0.5}},
            {"action":"put_node","id":"combine","node":{"type":"ShaderNodeCombineColor","mode":mode,"inputs":[0,1,0.25]}},
            {"action":"connect","from":"channel","to":"combine","socket":0},
            {"action":"connect","from":"combine","to":"red","socket":0}
        ]);
        assert_ne!(
            tool_call(
                80,
                "node_tree",
                json!({"command":{"op":"edit","name":"material","edits":edits}})
            )["isError"],
            true
        );
        let reply = tool_call(
            81,
            "render_emission",
            json!({"position":[99,0,3],"width":1,"height":1,"span":0.1}),
        );
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(frame["pixels"], json!([expected]), "{mode}");
    }
    let tree = json!({"tree_type":"GeometryNodeTree","nodes":{
        "base":{"type":"GeometryNodeMeshGrid","inputs":[2,2,2,2]},
        "turn":{"type":"GeometryNodeTransform","geometry":{"from":"base"},"scale":[2,1,1],"rotation":[0,0,std::f32::consts::FRAC_PI_2],"translation":[5,0,0]},
        "raise":{"type":"GeometryNodeTransform","translation":[0,0,3]}
    }});
    assert_ne!(
        tool_call(
            82,
            "node_tree",
            json!({"command":{"op":"put","name":"stack","tree":tree}})
        )["isError"],
        true
    );
    assert_ne!(
        tool_call(
            83,
            "node_tree",
            json!({"command":{"op":"edit","name":"stack","edits":[{"action":"connect","from":"turn","to":"raise","socket":0}]}})
        )["isError"],
        true
    );
    assert_ne!(
        tool_call(
            84,
            "bake_mesh",
            json!({"tree":"stack","node":"raise","object":"Transformed"})
        )["isError"],
        true
    );
    let reply = tool_call(85, "scene_command", json!({"command":{"op":"scene"}}));
    let objects: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    let mesh = &objects["Transformed"];
    assert_eq!(mesh["faces"], json!([[0, 2, 3, 1]]));
    let vertices: Vec<[f64; 3]> = serde_json::from_value(mesh["vertices"].clone()).unwrap();
    assert_eq!(vertices.len(), 4);
    for (p, expected) in
        vertices
            .iter()
            .zip([[6., -2., 3.], [4., -2., 3.], [6., 2., 3.], [4., 2., 3.]])
    {
        assert!(p.iter().zip(expected).all(|(v, e)| (v - e).abs() < 1e-6));
    }
    let edits = json!([
        {"action":"put_node","id":"turn","node":{"type":"GeometryNodeTransform","mode":"MATRIX","geometry":{"from":"base"},
          "translation":[100,100,100],"transform":[[1,2,0,4],[0,-1,0,5],[0,0,1,6],[0,0,0,1]]}}
    ]);
    assert_ne!(
        tool_call(
            86,
            "node_tree",
            json!({"command":{"op":"edit","name":"stack","edits":edits}})
        )["isError"],
        true
    );
    let reply = tool_call(
        87,
        "node_tree",
        json!({"command":{"op":"evaluate","name":"stack","node":"raise"}}),
    );
    let mesh: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        mesh["vertices"],
        json!([[1., 6., 9.], [5., 4., 9.], [3., 6., 9.], [7., 4., 9.]])
    );
    assert_eq!(mesh["faces"], json!([[0, 2, 3, 1]]));
    for (edits, first) in [
        (
            json!([{"action":"put_node","id":"matrix","node":{"type":"FunctionNodeCombineTransform","scale":[2,3,4],"translation":[1,2,3]}},{"action":"connect","from":"matrix","to":"turn","socket":5}]),
            [-1., -1., 6.],
        ),
        (
            json!([{"action":"put_node","id":"matrix","node":{"type":"FunctionNodeCombineTransform","translation":[8,9,10]}}]),
            [7., 8., 13.],
        ),
        (
            json!([{"action":"disconnect","to":"turn","socket":5}]),
            [1., 6., 9.],
        ),
    ] {
        assert_ne!(
            tool_call(
                88,
                "node_tree",
                json!({"command":{"op":"edit","name":"stack","edits":edits}})
            )["isError"],
            true
        );
        let reply = tool_call(
            89,
            "node_tree",
            json!({"command":{"op":"evaluate","name":"stack","node":"raise"}}),
        );
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(mesh["vertices"][0], json!(first));
    }
    let edits = json!([
        {"action":"put_node","id":"mat","node":{"type":"FunctionNodeCombineTransform","scale":[-2,3,4],"translation":[8,9,10]}},
        {"action":"put_node","id":"det","node":{"type":"FunctionNodeMatrixDeterminant"}},
        {"action":"connect","from":"mat","to":"det","socket":0},
        {"action":"put_node","id":"magnitude","node":{"type":"ShaderNodeMath","operation":"ABSOLUTE","inputs":[{"from":"det"}]}}
    ]);
    for (batch, node, expected) in [
        (edits, "det", -24.0),
        (json!([]), "magnitude", 24.0),
        (
            json!([{"action":"put_node","id":"clamp","node":{"type":"ShaderNodeClamp"}}]),
            "clamp",
            1.,
        ),
        (
            json!([{"action":"set_default","to":"clamp","socket":1,"value":30},{"action":"connect","from":"magnitude","to":"clamp","socket":2}]),
            "clamp",
            24.,
        ),
        (
            json!([{"action":"put_node","id":"clamp","node":{"type":"ShaderNodeClamp","clamp_type":"RANGE","inputs":[{"from":"magnitude"},30,1]}}]),
            "clamp",
            24.,
        ),
        (
            json!([{"action":"disconnect","to":"clamp","socket":0}]),
            "clamp",
            1.,
        ),
        (
            json!([{"action":"put_node","id":"mat","node":{"type":"FunctionNodeCombineTransform","scale":[2,0,3]}}]),
            "det",
            0.0,
        ),
        (
            json!([{"action":"disconnect","to":"det","socket":0}]),
            "det",
            1.0,
        ),
        (
            json!([{"action":"put_node","id":"det","node":{"type":"FunctionNodeMatrixDeterminant","matrix":[[1,0,0,0],[0,1,0,0],[0,0,1,2],[0,0,3,4]]}}]),
            "det",
            -2.0,
        ),
    ] {
        assert_ne!(
            tool_call(
                90,
                "node_tree",
                json!({"command":{"op":"edit","name":"stack","edits":batch}})
            )["isError"],
            true
        );
        let reply = tool_call(
            91,
            "node_tree",
            json!({"command":{"op":"evaluate","name":"stack","node":node}}),
        );
        assert_eq!(
            reply["content"][0]["text"]
                .as_str()
                .unwrap()
                .parse::<f32>()
                .unwrap(),
            expected
        );
    }
    let edits = json!([
        {"action":"put_node","id":"matte","node":{"type":"ShaderNodeBsdfDiffuse","color":[0.5,0.25,1,1]}},
        {"action":"put_node","id":"sum","node":{"type":"ShaderNodeAddShader","inputs":[{"from":"matte"},{"from":"emit"}]}},
        {"action":"connect","from":"sum","to":"output","socket":0}
    ]);
    assert_ne!(
        tool_call(
            92,
            "node_tree",
            json!({"command":{"op":"edit","name":"material","edits":edits}})
        )["isError"],
        true
    );
    for (direction, cosine) in [([0., 0., 2.], 1.), ([3., 0., 4.], 0.8), ([0., 0., -1.], 0.)] {
        let camera = json!({"position":[99,0,3],"width":1,"height":1,"span":0.1,"suns":[{"direction":direction,"irradiance":[std::f32::consts::PI, std::f32::consts::PI,std::f32::consts::PI]}]});
        let reply = tool_call(93, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        for (v, a) in rgb.into_iter().zip([0.5, 0.25, 1.]) {
            assert!((v - (0.5 + cosine * a)).abs() < 1e-6);
        }
    }
    // At x=99 the camera sees Lit, while a ray towards +X,+Z hits Occluder at x=100,z=1.
    for (dx, visible) in [(1., false), (-1., true)] {
        let camera = json!({"position":[99,0,3],"width":1,"height":1,"span":0.1,"suns":[{"direction":[dx,0,1],"irradiance":[1,1,1],"shadows":true}]});
        let reply = tool_call(94, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        for (v, a) in rgb.into_iter().zip([0.5, 0.25, 1.]) {
            let direct = if visible {
                a * std::f64::consts::FRAC_1_SQRT_2 / std::f64::consts::PI
            } else {
                0.
            };
            assert!((v - 0.5 - direct).abs() < 1e-6);
        }
    }
    let unit_power = 4. * std::f64::consts::PI.powi(2);
    for (pos, gain) in [
        ([99., 0., 1.], 1.),
        ([99., 0., 2.], 0.25),
        ([99.5, 0., 0.5], std::f64::consts::SQRT_2),
        ([101., 0., 2.], 0.),
    ] {
        let camera = json!({"position":[99,0,3],"width":1,"height":1,"span":0.1,"point_lights":[{"position":pos,"power":[unit_power,0,0],"shadows":true}]});
        let reply = tool_call(95, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        assert!((rgb[0] - 0.5 - 0.5 * gain).abs() < 1e-6);
        assert_eq!(&rgb[1..], &[0.5, 0.5]);
    }
    for (axis_cos, blend, gain) in [
        (1.0_f64, 1., 1.),
        (0.75, 1., 0.5),
        (0.625, 1., 0.15625),
        (0.625, 0., 1.),
        (0.4, 0., 0.),
    ] {
        let spot = json!({"direction":[(1.-axis_cos*axis_cos).sqrt(),0,-axis_cos],"angle":std::f64::consts::TAU/3.,"blend":blend});
        let camera = json!({"position":[99,0,3],"width":1,"height":1,"span":0.1,"point_lights":[{"position":[99,0,1],"power":[unit_power,0,0],"spot":spot,"shadows":true}]});
        let reply = tool_call(96, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        assert!((rgb[0] - (0.5 + 0.5 * gain)).abs() < 1e-6);
        assert_eq!(&rgb[1..], &[0.5, 0.5]);
    }
    // A 90-degree spread cuts off at lateral offset 1 for a source one unit above the receiver.
    for offset in [0.0_f64, 0.5, 1.25] {
        let area = json!({"spread":std::f64::consts::FRAC_PI_2,"position":[99.+offset,0,1],"edge_u":[1,0,0],"edge_v":[0,-1,0],"power":[std::f64::consts::PI.powi(2),0,0],"samples_per_axis":1});
        let camera =
            json!({"position":[99,0,3],"span":0.1,"width":1,"height":1,"area_lights":[area]});
        let reply = tool_call(371, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let gain = (1. - offset).max(0.) / (1. - std::f64::consts::FRAC_PI_4);
        let expected = 0.5 + 0.5 * gain / (1. + offset * offset).powi(2);
        assert!((frame["pixels"][0][0].as_f64().unwrap() - expected).abs() < 1e-6);
    }
    // Four samples at (+/-2,+/-0.25,2) relative to the receiver. The blocker covers the +X pair.
    for (edge_y, shadows, visible) in [(-1., false, 1.), (-1., true, 0.5), (1., false, 0.)] {
        let area = json!({"position":[99,0,2],"edge_u":[8,0,0],"edge_v":[0,edge_y,0],"power":[std::f64::consts::PI.powi(2),0,0],"samples_per_axis":2,"shadows":shadows});
        let reply = tool_call(
            97,
            "render_emission",
            json!({"position":[99,0,3],"width":1,"height":1,"span":0.1,"area_lights":[area]}),
        );
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        let expected = 0.5 + 0.5 * visible * 4. / 8.0625_f64.powi(2);
        assert!(
            (rgb[0] - expected).abs() < 1e-6,
            "{rgb:?} expected {expected}"
        );
        assert_eq!(&rgb[1..], &[0.5, 0.5]);
    }
    for (shape, shadows, visible, r2) in [
        ("ELLIPSE", false, 1., 2. + 1. / 32.),
        ("ELLIPSE", true, 0.5, 2. + 1. / 32.),
        ("DISK", false, 1., 4.),
    ] {
        let area = json!({"shape":shape,"position":[99,0,2],"edge_u":[8,0,0],"edge_v":[0,-1,0],"power":[std::f64::consts::PI.powi(2),0,0],"samples_per_axis":2,"shadows":shadows});
        let reply = tool_call(
            98,
            "render_emission",
            json!({"position":[99,0,3],"width":1,"height":1,"span":0.1,"area_lights":[area]}),
        );
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let red = frame["pixels"][0][0].as_f64().unwrap();
        assert!((red - (0.5 + 0.5 * visible * 4. / (4_f64 + r2).powi(2))).abs() < 1e-6);
    }
    // On-axis analytic result for a disk of radius 4 at distance 2.
    let area = json!({"shape":"DISK","position":[99,0,2],"edge_u":[8,0,0],"edge_v":[0,-1,0],"power":[std::f64::consts::PI.powi(2),0,0],"samples_per_axis":65});
    let reply = tool_call(
        99,
        "render_emission",
        json!({"position":[99,0,3],"width":1,"height":1,"span":0.1,"area_lights":[area]}),
    );
    let frame: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!((frame["pixels"][0][0].as_f64().unwrap() - 0.525).abs() < 0.0001);
    let world = json!({"radiance":[2,1,0.25],"samples_per_axis":3});
    let mut camera = json!({"position":[99,0,0.1],"span":0.1,"width":1,"height":1,"film_transparent":true,"world":world});
    // Use an isolated receiver to measure the full unobstructed hemisphere.
    let receiver =
        json!({"vertices":[[599,-1,0],[601,-1,0],[601,1,0],[599,1,0]],"faces":[[0,1,2,3]]});
    assert_ne!(
        tool_call(
            100,
            "scene_command",
            json!({"command":{"op":"mesh","name":"WorldReceiver","mesh":receiver}})
        )["isError"],
        true
    );
    assert_ne!(
        tool_call(
            101,
            "object_material",
            json!({"object":"WorldReceiver","command":{"op":"bind","tree":"material","node":"output"}})
        )["isError"],
        true
    );
    camera["position"][0] = json!(600);
    for expected in [[1.5, 0.75, 0.75], [0.5, 0.5, 0.5]] {
        let reply = tool_call(102, "render_emission", camera.clone());
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        assert!(
            rgb.into_iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-6)
        );
        if expected[0] > 1. {
            let mut textured = camera.clone();
            textured["world"] = json!({"radiance":[2,1,0.25],"samples_per_axis":1,"environment":{"width":1,"height":2,"pixels":[[1,1,1],[0,0,0]]}});
            let reply = tool_call(113, "render_emission", textured);
            let frame: Value =
                serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(frame["pixels"][0], json!([1.5, 0.75, 0.75]));
            let roof =
                json!({"vertices":[[595,-5,1],[605,-5,1],[605,5,1],[595,5,1]],"faces":[[0,1,2,3]]});
            assert_ne!(
                tool_call(
                    103,
                    "scene_command",
                    json!({"command":{"op":"mesh","name":"Roof","mesh":roof}})
                )["isError"],
                true
            );
        }
    }
    camera["position"][0] = json!(700);
    for transparent in [false, true] {
        camera["film_transparent"] = json!(transparent);
        let reply = tool_call(104, "render_emission", camera.clone());
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            frame["pixels"][0],
            if transparent {
                json!([0., 0., 0.])
            } else {
                json!([2., 1., 0.25])
            }
        );
        if transparent {
            assert_eq!(frame["alpha"], json!([0.]));
        }
    }
    // The camera is below the emitting roof and sees only the receiver.
    camera["position"][0] = json!(600);
    camera["world"]["radiance"] = json!([0., 0., 0.]);
    assert_ne!(
        tool_call(
            105,
            "object_material",
            json!({"object":"Roof","command":{"op":"bind","tree":"material","node":"output"}})
        )["isError"],
        true
    );
    for expected in [[0.75, 0.625, 1.0], [0.5, 0.5, 0.5]] {
        let reply = tool_call(106, "render_emission", camera.clone());
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        assert!(
            rgb.into_iter()
                .zip(expected)
                .all(|(v, e)| (v - e).abs() < 1e-6)
        );
        if expected[0] > 0.5 {
            let mesh = json!({"vertices":[[595,-5,0.5],[605,-5,0.5],[605,5,0.5],[595,5,0.5]],"faces":[[0,1,2,3]]});
            assert_ne!(
                tool_call(
                    107,
                    "scene_command",
                    json!({"command":{"op":"mesh","name":"Shade","mesh":mesh}})
                )["isError"],
                true
            );
        }
    }
    for (name, z) in [("LowerBounce", 0.), ("UpperBounce", 0.001)] {
        let mesh = json!({"vertices":[[1900,-100,z],[2100,-100,z],[2100,100,z],[1900,100,z]],"faces":[[0,1,2,3]]});
        assert_ne!(
            tool_call(
                108,
                "scene_command",
                json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
            )["isError"],
            true
        );
        assert_ne!(
            tool_call(
                109,
                "object_material",
                json!({"object":name,"command":{"op":"bind","tree":"material","node":"output"}})
            )["isError"],
            true
        );
    }
    for bounces in 0..=3 {
        let camera = json!({"position":[2000,0,0.0005],"width":1,"height":1,"span":1,"world":{"radiance":[0,0,0],"samples_per_axis":2,"diffuse_bounces":bounces}});
        let reply = tool_call(110, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        for (channel, reflectance) in rgb.into_iter().zip([0.5_f64, 0.25, 1.]) {
            let expected: f64 = (0..=bounces).map(|k| 0.5 * reflectance.powi(k)).sum();
            assert!((channel - expected).abs() < 1e-6);
        }
    }
    // The lower panel faces away from the light; its only direct-light contribution comes via the upper panel.
    for (kind, shadow, gain) in [
        ("sun", false, 1.),
        ("point", false, 1.),
        ("point", true, 0.),
        ("area", false, 1.),
    ] {
        let mut camera = json!({"position":[2000,0,0.0005],"width":1,"height":1,"span":1,"world":{"radiance":[0,0,0],"samples_per_axis":1,"diffuse_bounces":1}});
        match kind {
            "sun" => {
                camera["suns"] =
                    json!([{"direction":[0,0,-1],"irradiance":[std::f64::consts::PI,0,0]}])
            }
            "point" => {
                camera["point_lights"] =
                    json!([{"position":[2000,0,-0.999],"power":[unit_power,0,0],"shadows":shadow}])
            }
            _ => {
                camera["area_lights"] = json!([{"position":[2000,0,-0.999],"edge_u":[1,0,0],"edge_v":[0,1,0],"samples_per_axis":1,"power":[unit_power/4.,0,0]}])
            }
        }
        let reply = tool_call(111, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let rgb: [f64; 3] = serde_json::from_value(frame["pixels"][0].clone()).unwrap();
        assert!(
            (rgb[0] - (0.75 + 0.25 * gain)).abs() < 1e-6,
            "{kind} {rgb:?}"
        );
        assert_eq!(&rgb[1..], &[0.625, 1.]);
    }
    let mut camera = json!({"position":[3000,0,0],"width":1,"height":1,"span":1,"world":{"radiance":[1,1,1],"samples_per_axis":1,"environment":{"width":1,"height":2,"pixels":[[1,0,0],[0,0,2]]}}});
    for (angle, expected) in [(0., [0., 0., 2.]), (std::f64::consts::PI, [1., 0., 0.])] {
        camera["rotation_euler"] = json!([angle, 0, 0]);
        let reply = tool_call(112, "render_emission", camera.clone());
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(frame["pixels"][0], json!(expected));
    }
    let ring = json!({"tree_type":"GeometryNodeTree","nodes":{"ring":{"type":"GeometryNodeMeshCircle","inputs":[4,1]}}});
    assert_ne!(
        tool_call(
            118,
            "node_tree",
            json!({"command":{"op":"put","name":"wire","tree":ring}})
        )["isError"],
        true
    );
    assert_ne!(
        tool_call(
            119,
            "bake_mesh",
            json!({"tree":"wire","node":"ring","object":"WireRing"})
        )["isError"],
        true
    );
    assert_ne!(
        tool_call(
            120,
            "scene_command",
            json!({"command":{"op":"subdivide","name":"WireRing"}})
        )["isError"],
        true
    );
    let obj = tool_call(121, "scene_command", json!({"command":{"op":"obj"}}));
    let object = obj["content"][0]["text"]
        .as_str()
        .unwrap()
        .split(
            "o WireRing
",
        )
        .nth(1)
        .unwrap()
        .split(
            "
o ",
        )
        .next()
        .unwrap();
    let points: Vec<Vec<f64>> = object
        .lines()
        .filter_map(|l| l.strip_prefix("v "))
        .map(|v| v.split_whitespace().map(|s| s.parse().unwrap()).collect())
        .collect();
    assert_eq!(points.len(), 8);
    assert!((points[0][0] - 2. / 3.).abs() < 1e-6);
    for &coord in &points[4][..2] {
        assert!((coord - 22. / 48.).abs() < 1e-6);
    }
    assert_eq!(object.lines().filter(|l| l.starts_with("l ")).count(), 8);
    let tree = json!({"tree_type":"ShaderNodeTree","nodes":{"rgb":{"type":"ShaderNodeRGB","color":[2,0,0.25,0.125]},"factor":{"type":"ShaderNodeValue","value":0.25},"invert":{"type":"ShaderNodeInvert"},"emit":{"type":"ShaderNodeEmission","color_link":{"from":"invert"}}}});
    assert_ne!(
        tool_call(
            122,
            "node_tree",
            json!({"command":{"op":"put","name":"invert","tree":tree}})
        )["isError"],
        true
    );
    let edits = json!([{"action":"connect","from":"rgb","to":"invert","socket":1},{"action":"connect","from":"factor","to":"invert","socket":0}]);
    for (edits, expected) in [
        (edits, json!([1.25, 0.25, 0.375, 0.125])),
        (
            json!([{"action":"remove_node","id":"factor"}]),
            json!([-1., 1., 0.75, 0.125]),
        ),
        (
            json!([{"action":"disconnect","to":"invert","socket":1}]),
            json!([1., 1., 1., 1.]),
        ),
    ] {
        assert_ne!(
            tool_call(
                123,
                "node_tree",
                json!({"command":{"op":"edit","name":"invert","edits":edits}})
            )["isError"],
            true
        );
        let reply = tool_call(
            124,
            "node_tree",
            json!({"command":{"op":"evaluate","name":"invert","node":"invert","output":"Color"}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result, expected);
    }
    for (kind, zero) in [
        ("GeometryNodeTree", json!([-2., 0., 1., 0.25])),
        ("ShaderNodeTree", json!([1., 1., 1., 0.25])),
    ] {
        let tree = json!({"tree_type":kind,"nodes":{"rgb":{"type":"ShaderNodeRGB","color":[-2,0,4,0.25]},"power":{"type":"ShaderNodeValue","value":0.5},"gamma":{"type":"ShaderNodeGamma"}}});
        assert_ne!(
            tool_call(
                125,
                "node_tree",
                json!({"command":{"op":"put","name":"gamma","tree":tree}})
            )["isError"],
            true
        );
        for (edits, expected) in [
            (
                json!([{"action":"connect","from":"rgb","to":"gamma","socket":0},{"action":"connect","from":"power","to":"gamma","socket":1}]),
                json!([-2., 0., 2., 0.25]),
            ),
            (
                json!([{"action":"put_node","id":"power","node":{"type":"ShaderNodeValue","value":0}}]),
                zero,
            ),
            (
                json!([{"action":"remove_node","id":"power"}]),
                json!([-2., 0., 4., 0.25]),
            ),
        ] {
            assert_ne!(
                tool_call(
                    126,
                    "node_tree",
                    json!({"command":{"op":"edit","name":"gamma","edits":edits}})
                )["isError"],
                true
            );
            let reply = tool_call(
                127,
                "node_tree",
                json!({"command":{"op":"evaluate","name":"gamma","node":"gamma","output":"Color"}}),
            );
            let actual: Value =
                serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(actual, expected);
        }
    }
    for (edits, expected) in [
        (
            json!([{"action":"set_default","to":"gamma","socket":0,"value":[2,3,4,0.5]}]),
            json!([-2., 0., 4., 0.25]),
        ),
        (
            json!([{"action":"disconnect","to":"gamma","socket":0}]),
            json!([2., 3., 4., 0.5]),
        ),
    ] {
        assert_ne!(
            tool_call(
                128,
                "node_tree",
                json!({"command":{"op":"edit","name":"gamma","edits":edits}})
            )["isError"],
            true
        );
        let reply = tool_call(
            129,
            "node_tree",
            json!({"command":{"op":"evaluate","name":"gamma","node":"gamma"}}),
        );
        assert_eq!(
            serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap(),
            expected
        );
    }
    let tree = json!({"tree_type":"GeometryNodeTree","nodes":{"mat":{"type":"FunctionNodeCombineTransform"},"det":{"type":"FunctionNodeMatrixDeterminant","matrix_link":{"from":"mat"}}}});
    assert_ne!(
        tool_call(
            130,
            "node_tree",
            json!({"command":{"op":"put","name":"defaults","tree":tree}})
        )["isError"],
        true
    );
    for (edits, expected, error) in [
        (
            json!([{"action":"set_default","to":"mat","socket":2,"value":[2,3,4]},{"action":"set_default","to":"det","socket":0,"value":[[1,0,0,0],[0,2,0,0],[0,0,1,0],[0,0,0,1]]}]),
            24.,
            false,
        ),
        (
            json!([{"action":"disconnect","to":"det","socket":0},{"action":"set_default","to":"mat","socket":2,"value":[1,2,3,4]}]),
            24.,
            true,
        ),
        (
            json!([{"action":"disconnect","to":"det","socket":0}]),
            2.,
            false,
        ),
    ] {
        let reply = tool_call(
            131,
            "node_tree",
            json!({"command":{"op":"edit","name":"defaults","edits":edits}}),
        );
        assert_eq!(reply["isError"] == true, error);
        let reply = tool_call(
            132,
            "node_tree",
            json!({"command":{"op":"evaluate","name":"defaults","node":"det"}}),
        );
        assert_eq!(
            serde_json::from_str::<f64>(reply["content"][0]["text"].as_str().unwrap()).unwrap(),
            expected
        );
    }
    let tree = json!({"tree_type":"ShaderNodeTree","nodes":{"strength":{"type":"ShaderNodeValue","value":2},"em":{"type":"ShaderNodeEmission","strength":{"from":"strength"}},"out":{"type":"ShaderNodeOutputMaterial","surface":{"from":"em"}}}});
    assert_ne!(
        tool_call(
            133,
            "node_tree",
            json!({"command":{"op":"put","name":"rename","tree":tree}})
        )["isError"],
        true
    );
    assert_ne!(
        tool_call(
            134,
            "object_material",
            json!({"object":"WireRing","command":{"op":"bind","tree":"rename","node":"out"}})
        )["isError"],
        true
    );
    for (id, new_id, error) in [
        ("strength", "energy", false),
        ("em", "light", false),
        ("out", "light", true),
        ("out", "surface", false),
    ] {
        let reply = tool_call(
            135,
            "node_tree",
            json!({"command":{"op":"rename_node","name":"rename","id":id,"new_id":new_id}}),
        );
        assert_eq!(reply["isError"] == true, error);
        let reply = tool_call(
            136,
            "object_material",
            json!({"object":"WireRing","command":{"op":"evaluate"}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result["radiance"], json!([2., 2., 2.]));
    }
    let tree = json!({"tree_type":"ShaderNodeTree","nodes":{
        "overflow":{"type":"ShaderNodeMath","operation":"EXPONENT","inputs":[1000]},
        "valid":{"type":"ShaderNodeEmission","strength":2}
    }});
    assert_ne!(
        tool_call(
            137,
            "node_tree",
            json!({"command":{"op":"put","name":"branches","tree":tree}})
        )["isError"],
        true
    );
    let reply = tool_call(
        138,
        "node_tree",
        json!({"command":{"op":"evaluate","name":"branches","node":"valid"}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["radiance"], json!([2., 2., 2.]));
    assert_eq!(
        tool_call(
            139,
            "node_tree",
            json!({"command":{"op":"evaluate","name":"branches","node":"overflow"}})
        )["isError"],
        true
    );
    for (object, x) in [("shared-left", 5999.5), ("shared-right", 6000.5)] {
        assert_ne!(
            tool_call(
                140,
                "scene_command",
                json!({"command":{"op":"cube","name":object,"size":0.8,"center":[x,0,0]}})
            )["isError"],
            true
        );
        assert_ne!(
            tool_call(
                141,
                "object_material",
                json!({"object":object,"command":{"op":"bind","tree":"rename","node":"surface"}})
            )["isError"],
            true
        );
    }
    for strength in [2., 3.] {
        if strength == 3. {
            let edit = json!({"action":"put_node","id":"energy","node":{"type":"ShaderNodeValue","value":strength}});
            assert_ne!(
                tool_call(
                    142,
                    "node_tree",
                    json!({"command":{"op":"edit","name":"rename","edits":[edit]}})
                )["isError"],
                true
            );
        }
        let reply = tool_call(
            143,
            "render_emission",
            json!({"width":2,"height":1,"span":2,"position":[6000,0,2]}),
        );
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            frame["pixels"],
            json!([
                [strength, strength, strength],
                [strength, strength, strength]
            ])
        );
    }
    // A half-width shift moves the right-hand cube into the left pixel.
    for projection in [
        json!({"span":2}),
        json!({"horizontal_fov":2.*(0.5f64).atan()}),
    ] {
        let mut camera = projection;
        for (k, v) in json!({"width":2,"height":1,"position":[6000,0,2],"shift_x":0.5})
            .as_object()
            .unwrap()
        {
            camera[k] = v.clone();
        }
        let reply = tool_call(144, "render_emission", camera);
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(frame["pixels"], json!([[3., 3., 3.], [0., 0., 0.]]));
    }
    // The center perspective ray points along (0,1,-1), 45 degrees from the unshifted ray.
    let reply = tool_call(
        145,
        "render_emission",
        json!({"width":1,"height":1,"position":[10000,0,2],"horizontal_fov":std::f64::consts::FRAC_PI_2,"shift_y":0.5,"world":{"radiance":[1,1,1],"samples_per_axis":1,"environment":{"width":1,"height":4,"pixels":[[1,0,0],[1,0,0],[0,1,0],[0,0,1]]}}}),
    );
    let frame: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(frame["pixels"], json!([[0., 0.5, 0.5]]));
    let name = "shared-left";
    let smooth = json!({"type":"smooth","factor":1,"axes":[true,false,false]});
    for (stack, expected) in [(json!([]), 3.), (json!([smooth]), 0.)] {
        assert_ne!(
            tool_call(
                146,
                "scene_command",
                json!({"command":{"op":"set_modifiers","name":name,"modifiers":stack}})
            )["isError"],
            true
        );
        let reply = tool_call(
            147,
            "render_emission",
            json!({"width":1,"height":1,"span":0.01,"position":[5999.84,0,2]}),
        );
        let frame: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(frame["pixels"], json!([[expected, expected, expected]]));
    }
    let reply = tool_call(
        148,
        "scene_command",
        json!({"command":{"op":"sculpt_grab","name":name,"center":[5999.1,-0.4,-0.4],"radius":0.2,"delta":[0,0,-1]}}),
    );
    let stroke: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(stroke["affected"], 1);
    assert_ne!(
        tool_call(
            149,
            "scene_command",
            json!({"command":{"op":"set_modifiers","name":name,"modifiers":[smooth,{"type":"subdivision_surface"}]}})
        )["isError"],
        true
    );
    let reply = tool_call(
        150,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let evaluated: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(evaluated["faces"].as_array().unwrap().len(), 24);
    let reply = tool_call(151, "scene_command", json!({"command":{"op":"scene"}}));
    let original: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(original[name]["vertices"][0], json!([5999.1, -0.4, -1.4]));
    assert_eq!(original[name]["faces"].as_array().unwrap().len(), 6);
    let name = "cast-edit";
    let mesh =
        json!({"vertices":[[3,4,12],[0,0,0],[1,0,0],[0,1,0]],"edges":[[0,1]],"faces":[[1,2,3]]});
    assert_ne!(
        tool_call(
            152,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (shape, expected) in [
        ("sphere", [3., 4., 12.]),
        ("cylinder", [7.8, 10.4, 12.]),
        ("cuboid", [3.25, 13. / 3., 13.]),
    ] {
        let cast =
            json!({"type":"cast","shape":shape,"factor":1,"size":13,"size_from_radius":false});
        assert_ne!(
            tool_call(
                153,
                "scene_command",
                json!({"command":{"op":"set_modifiers","name":name,"modifiers":[cast]}})
            )["isError"],
            true
        );
        let reply = tool_call(
            154,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        for (k, x) in expected.into_iter().enumerate() {
            assert!((mesh["vertices"][0][k].as_f64().unwrap() - x).abs() < 1e-8);
        }
    }
    for (edge, invalid) in [([0, 2], true), ([1, 0], false)] {
        let reply = tool_call(
            155,
            "scene_command",
            json!({"command":{"op":"translate_selection","name":name,"vertices":[1],"edges":[edge,[3,2]],"faces":[0],"offset":[1,2,3]}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
    }
    let reply = tool_call(156, "scene_command", json!({"command":{"op":"scene"}}));
    let scene: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        scene[name]["vertices"],
        json!([[4., 6., 15.], [1., 2., 3.], [2., 2., 3.], [1., 3., 3.]])
    );
    // Right cube centered at 6000.5. Only the interpolated middle frame sees it.
    let mut camera = json!({"width":1,"height":1,"span":0.2,"position":[0,0,0],"animation":{"frame":0,"position":[{"frame":3,"value":[6001.5,0,2]},{"frame":1,"value":[5999.5,0,2]}]}});
    for (frame, angle, expected) in [
        (2., 0., 3.),
        (2., std::f64::consts::PI, 0.),
        (3., 0., 0.),
        (2.25, 0., 3.),
    ] {
        camera["animation"]["frame"] = json!(frame);
        camera["animation"]["rotation_euler"] = json!([{"frame":1,"value":[angle,0,0],"interpolation":"constant"},{"frame":3,"value":[0,0,0]}]);
        let reply = tool_call(157, "render_emission", camera.clone());
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result["pixels"], json!([[expected, expected, expected]]));
    }
    camera["animation"]["position"][0]["frame"] = json!(1);
    assert_eq!(tool_call(158, "render_png", camera)["isError"], true);
    let sequence = json!({"start":-1,"end":3,"step":2,"camera":{"position":[0,0,0],"width":8,"height":6,"span":0.1,"animation":{"position":[{"frame":-1,"value":[6004,0,2]},{"frame":1,"value":[6000.5,0,2]},{"frame":3,"value":[6004,0,2]}]}}});
    let reply = tool_call(159, "render_png_sequence", sequence.clone());
    let images = reply["content"].as_array().unwrap();
    assert_eq!(images.len(), 3);
    for (image, pixel) in images.iter().zip([0, 255, 0]) {
        let bytes = BASE64_STANDARD
            .decode(image["data"].as_str().unwrap())
            .unwrap();
        let mut dec = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; dec.output_buffer_size().unwrap()];
        let info = dec.next_frame(&mut pixels).unwrap();
        assert_eq!((info.width, info.height), (8, 6));
        assert!(pixels.iter().all(|x| *x == pixel));
    }
    let dir = tempfile::tempdir().unwrap();
    let movie = dir.path().join("camera.mp4");
    let mut args = sequence;
    args["path"] = json!(movie);
    args["fps"] = json!(12);
    let reply = tool_call(160, "render_mp4", args.clone());
    assert_ne!(reply["isError"], true, "{reply}");
    assert_eq!(tool_call(161, "render_mp4", args)["isError"], true);
    let decoded = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .arg(&movie)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    assert_eq!(decoded.stdout.len(), 8 * 6 * 3 * 3);
    for (frame, expected) in decoded
        .stdout
        .as_chunks::<{ 8 * 6 * 3 }>()
        .0
        .iter()
        .zip([0u8, 255, 0])
    {
        assert!(frame.iter().all(|p| p.abs_diff(expected) <= 2));
    }
    let keys = json!([{"frame":3,"value":[2,0,0]},{"frame":1,"value":[-2,0,0]}]);
    assert_ne!(
        tool_call(
            162,
            "scene_command",
            json!({"command":{"op":"set_translation_keys","name":"shared-right","keys":keys}})
        )["isError"],
        true
    );
    let reply = tool_call(
        163,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":"shared-right","frame":1.5}}),
    );
    let animated: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!((animated["vertices"][0][0].as_f64().unwrap() - 5999.1).abs() < 1e-8);
    let movie = dir.path().join("object.mp4");
    let reply = tool_call(
        164,
        "render_mp4",
        json!({"path":movie,"fps":12,"start":1,"end":3,"camera":{"width":8,"height":6,"span":0.1,"position":[6000.5,0,2]}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let output = std::process::Command::new("ffmpeg")
        .args(["-loglevel", "error", "-i"])
        .arg(movie)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout.len(), 3 * 8 * 6 * 3);
    for (frame, expected) in output
        .stdout
        .as_chunks::<{ 8 * 6 * 3 }>()
        .0
        .iter()
        .zip([0u8, 255, 0])
    {
        assert!(frame.iter().all(|p| p.abs_diff(expected) <= 2));
    }
    let name = "AnimatedPoint";
    assert_ne!(
        tool_call(
            165,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":{"vertices":[[3,2,1]],"faces":[]}}})
        )["isError"],
        true
    );
    let tracks = json!({"pivot":[2,2,1],"rotation_euler":[{"frame":1,"value":[0,0,0]},{"frame":3,"value":[0,0,std::f64::consts::PI]}],"scale":[{"frame":1,"value":[1,1,1]},{"frame":3,"value":[3,1,1]}]});
    assert_ne!(
        tool_call(
            166,
            "scene_command",
            json!({"command":{"op":"set_rotation_scale_keys","name":name,"tracks":tracks}})
        )["isError"],
        true
    );
    assert_ne!(
        tool_call(
            167,
            "scene_command",
            json!({"command":{"op":"set_translation_keys","name":name,"keys":[{"frame":1,"value":[0,0,5]}]}})
        )["isError"],
        true
    );
    for (frame, expected) in [(1, [3., 2., 6.]), (2, [2., 4., 6.]), (3, [-1., 2., 6.])] {
        let reply = tool_call(
            168,
            "scene_command",
            json!({"command":{"op":"obj","frame":frame}}),
        );
        let obj = reply["content"][0]["text"].as_str().unwrap();
        let vertex = obj
            .split(
                "o AnimatedPoint
",
            )
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap();
        let xyz: Vec<f64> = vertex
            .strip_prefix("v ")
            .unwrap()
            .split_whitespace()
            .map(|v| v.parse().unwrap())
            .collect();
        assert_eq!(xyz.len(), 3);
        for (a, b) in xyz.iter().zip(expected) {
            assert!((a - b).abs() < 1e-8);
        }
    }
    let keys = json!([{"frame":0,"value":[0,0,0],"interpolation":"bezier","handle_right":[[0,0],[0,0],[0,0]]},{"frame":4,"value":[8,0,0],"handle_left":[[-4,8],[4,0],[4,0]]}]);
    assert_ne!(
        tool_call(
            169,
            "scene_command",
            json!({"command":{"op":"set_translation_keys","name":name,"keys":keys}})
        )["isError"],
        true
    );
    let reply = tool_call(
        170,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name,"frame":0.5}}),
    );
    let mesh: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    // Corrected X times [0,0,0,4] reach frame 0.5 at curve parameter 0.5.
    assert_eq!(mesh["vertices"][0], json!([7., 2., 1.]));
    let mut invalid = keys;
    invalid[1].as_object_mut().unwrap().remove("handle_left");
    assert_eq!(
        tool_call(
            171,
            "scene_command",
            json!({"command":{"op":"set_translation_keys","name":name,"keys":invalid}})
        )["isError"],
        true
    );
    let name = "000-flip";
    let mesh =
        json!({"vertices":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[1,2,0]],"faces":[[0,1,2,3],[3,2,4]]});
    assert_ne!(
        tool_call(
            172,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (selection, invalid, expected) in [
        (json!([0, 9]), true, "f 1 2 3 4"),
        (json!([0, 0]), false, "f 1 4 3 2"),
        (json!([0]), false, "f 1 2 3 4"),
    ] {
        let reply = tool_call(
            173,
            "scene_command",
            json!({"command":{"op":"flip_normals","name":name,"faces":selection}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
        let reply = tool_call(174, "scene_command", json!({"command":{"op":"obj"}}));
        let obj = reply["content"][0]["text"].as_str().unwrap();
        let faces: Vec<_> = obj
            .lines()
            .take_while(|l| !l.starts_with("o ") || *l == "o 000-flip")
            .filter(|l| l.starts_with("f "))
            .collect();
        assert_eq!(faces, [expected, "f 4 3 5"]);
    }
    for (selection, invalid, lines, polygons) in [
        (json!([0, 7]), true, 0, 2),
        (json!([0, 0]), false, 3, 1),
        (json!([0]), false, 6, 0),
    ] {
        let reply = tool_call(
            175,
            "scene_command",
            json!({"command":{"op":"delete_only_faces","name":name,"faces":selection}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
        let reply = tool_call(176, "scene_command", json!({"command":{"op":"obj"}}));
        let obj = reply["content"][0]["text"].as_str().unwrap();
        let object = obj
            .strip_prefix(
                "o 000-flip
",
            )
            .unwrap()
            .split(
                "
o ",
            )
            .next()
            .unwrap();
        assert_eq!(object.lines().filter(|l| l.starts_with("v ")).count(), 5);
        let loose: std::collections::BTreeSet<_> =
            object.lines().filter(|l| l.starts_with("l ")).collect();
        assert_eq!(loose.len(), lines);
        assert_eq!(loose.contains("l 3 4"), polygons == 0);
        assert_eq!(
            object.lines().filter(|l| l.starts_with("f ")).count(),
            polygons
        );
    }
    let name = "delete-vertices";
    let mesh = json!({"vertices":[[0,0,0],[1,0,0],[1,1,0],[0,1,0],[1,2,0],[0,3,0]],"edges":[[4,5]],"faces":[[0,1,2,3],[3,2,4]]});
    assert_ne!(
        tool_call(
            177,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (selection, invalid) in [(json!([0, 6]), true), (json!([0, 0]), false)] {
        let reply = tool_call(
            178,
            "scene_command",
            json!({"command":{"op":"delete_vertices","name":name,"vertices":selection}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
        let reply = tool_call(
            179,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        if invalid {
            assert_eq!(result["faces"], mesh["faces"]);
        } else {
            assert_eq!(result["vertices"].as_array().unwrap().len(), 5);
            assert_eq!(result["edges"], json!([[3, 4], [0, 1]]));
            assert_eq!(result["faces"], json!([[2, 1, 3]]));
        }
    }
    for (vertices, invalid) in [
        (json!([2, 4]), false),
        (json!([4, 2]), true),
        (json!([0, 1, 3, 4, 2]), false),
        (json!([4, 3, 1, 0, 2]), true),
        (json!([2, 4]), true),
    ] {
        let reply = tool_call(
            180,
            "scene_command",
            json!({"command":{"op":"make_edge_face","name":name,"vertices":vertices}}),
        );
        assert_eq!(reply["isError"] == true, invalid, "{reply}");
    }
    let reply = tool_call(
        181,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["faces"], json!([[2, 1, 3], [0, 1, 3, 4, 2]]));
    assert!(result.get("edges").is_none());
    let name = "split-edge";
    let mesh = json!({"vertices":[[0,0,0],[2,0,0],[0,2,0],[2,2,0],[2,4,0]],"edges":[[3,4]],"faces":[[0,1,2],[2,1,3]]});
    assert_ne!(
        tool_call(
            182,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (edge, invalid) in [([0, 3], true), ([1, 2], false), ([4, 3], false)] {
        let reply = tool_call(
            183,
            "scene_command",
            json!({"command":{"op":"split_edge","name":name,"edge":edge,"factor":0.25}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
    }
    let reply = tool_call(
        184,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let mesh: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(mesh["faces"], json!([[0, 1, 5, 2], [2, 5, 1, 3]]));
    assert_eq!(mesh["edges"], json!([[3, 6], [6, 4]]));
    assert_eq!(mesh["vertices"][5], json!([1.5, 0.5, 0.]));
    assert_eq!(mesh["vertices"][6], json!([2., 3.5, 0.]));
    let name = "face-diagonal";
    let mesh = json!({"vertices":[[0,0,0],[2,0,0],[3,1,0],[1,3,0],[0,2,0]],"edges":[[3,1]],"faces":[[0,1,2,3,4]]});
    assert_ne!(
        tool_call(
            185,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (diagonal, invalid) in [([0, 4], true), ([1, 6], true), ([3, 1], false)] {
        let reply = tool_call(
            186,
            "scene_command",
            json!({"command":{"op":"split_face","name":name,"face":0,"diagonal":diagonal}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
    }
    let reply = tool_call(
        187,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["faces"], json!([[1, 2, 3], [3, 4, 0, 1]]));
    assert!(result.get("edges").is_none());
    // An L-shaped face in the YZ plane, clockwise in its dominant projection.
    let name = "concave";
    let mesh = json!({"vertices":[[1,0,0],[1,2,0],[1,2,1],[1,1,1],[1,1,2],[1,0,2]],"faces":[[5,4,3,2,1,0]]});
    assert_ne!(
        tool_call(
            188,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (diagonal, invalid) in [([2, 4], true), ([1, 5], true), ([0, 3], false)] {
        let reply = tool_call(
            189,
            "scene_command",
            json!({"command":{"op":"split_face","name":name,"face":0,"diagonal":diagonal}}),
        );
        assert_eq!(reply["isError"] == true, invalid, "{reply}");
    }
    let name = "triangulated-L";
    assert_ne!(
        tool_call(
            190,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (minimum, count) in [(7, 1), (4, 4)] {
        assert_ne!(
            tool_call(
                191,
                "scene_command",
                json!({"command":{"op":"set_modifiers","name":name,"modifiers":[{"type":"triangulate","min_vertices":minimum}]}})
            )["isError"],
            true
        );
        let reply = tool_call(
            192,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let evaluated: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let faces: Vec<Vec<usize>> = serde_json::from_value(evaluated["faces"].clone()).unwrap();
        assert_eq!(faces.len(), count);
        if count == 4 {
            let points: Vec<[f64; 3]> =
                serde_json::from_value(evaluated["vertices"].clone()).unwrap();
            let mut area = 0.;
            for face in faces {
                let [a, b, c]: [usize; 3] = face.try_into().unwrap();
                let [p, q, r] = [points[a], points[b], points[c]];
                let twice = (q[1] - p[1]) * (r[2] - p[2]) - (q[2] - p[2]) * (r[1] - p[1]);
                assert!(twice < 0.);
                area += twice;
            }
            assert_eq!(area, -6.);
        }
    }
    let reply = tool_call(193, "scene_command", json!({"command":{"op":"scene"}}));
    let scene: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(scene[name]["faces"], mesh["faces"]);
    let name = "quad-methods";
    let mesh = json!({"vertices":[[0,0,0],[4,0,0],[2,1,0],[0,1,0]],"faces":[[0,1,2,3]]});
    assert_ne!(
        tool_call(
            194,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (method, ac) in [
        (None, true),
        (Some("fixed"), true),
        (Some("fixed_alternate"), false),
        (Some("shortest_diagonal"), true),
        (Some("longest_diagonal"), false),
    ] {
        let mut modifier = json!({"type":"triangulate"});
        if let Some(method) = method {
            modifier["quad_method"] = json!(method);
        }
        assert_ne!(
            tool_call(
                195,
                "scene_command",
                json!({"command":{"op":"set_modifiers","name":name,"modifiers":[modifier]}})
            )["isError"],
            true
        );
        let reply = tool_call(
            196,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            result["faces"],
            if ac {
                json!([[0, 2, 3], [0, 1, 2]])
            } else {
                json!([[1, 3, 0], [1, 2, 3]])
            }
        );
    }
    let name = "000-edit-triangles";
    let mesh = json!({"vertices":[[0,0,0],[2,0,0],[2,2,0],[0,2,0],[2,3,0]],"faces":[[0,1,2,3],[2,4,3]],"edges":[[2,0]]});
    assert_ne!(
        tool_call(
            197,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (faces, invalid) in [(json!([0, 5]), true), (json!([0]), false)] {
        let reply = tool_call(
            198,
            "scene_command",
            json!({"command":{"op":"triangulate_faces","name":name,"faces":faces,"quad_method":"fixed"}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
        if !invalid {
            let mapping: Value =
                serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(mapping["faces"]["0"], json!([0, 2]));
        }
    }
    let reply = tool_call(199, "scene_command", json!({"command":{"op":"obj"}}));
    let object = reply["content"][0]["text"]
        .as_str()
        .unwrap()
        .strip_prefix(
            "o 000-edit-triangles
",
        )
        .unwrap()
        .split(
            "
o ",
        )
        .next()
        .unwrap();
    assert_eq!(
        object
            .lines()
            .filter(|l| l.starts_with("f "))
            .collect::<Vec<_>>(),
        ["f 1 3 4", "f 3 5 4", "f 1 2 3"]
    );
    assert!(!object.lines().any(|l| l.starts_with("l ")));
    for (edge, invalid) in [([0, 1], true), ([2, 0], false), ([0, 2], true)] {
        let reply = tool_call(
            200,
            "scene_command",
            json!({"command":{"op":"dissolve_edge","name":name,"edge":edge}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
    }
    let reply = tool_call(
        201,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let restored: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(restored["faces"], json!([[2, 3, 0, 1], [2, 4, 3]]));
    assert!(restored.get("edges").is_none());
    for (faces, invalid) in [(json!([0, 2]), true), (json!([0, 1, 0]), false)] {
        let reply = tool_call(
            202,
            "scene_command",
            json!({"command":{"op":"duplicate_faces","name":name,"faces":faces,"offset":[0,0,1]}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
        if !invalid {
            let ids: Value =
                serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(ids["faces"], json!({"0":2,"1":3}));
            assert_eq!(ids["vertices"].as_object().unwrap().len(), 5);
        }
    }
    let reply = tool_call(
        203,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let copy: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        copy["faces"],
        json!([[2, 3, 0, 1], [2, 4, 3], [5, 6, 7, 8], [5, 9, 6]])
    );
    assert_eq!(copy["vertices"][5], json!([2., 2., 1.]));
    let source = "shared-left";
    let copy = "animated-copy";
    let keys = json!([{"frame":1,"value":[0,0,0]},{"frame":2,"value":[1,0,0]}]);
    assert_ne!(
        tool_call(
            204,
            "scene_command",
            json!({"command":{"op":"set_translation_keys","name":source,"keys":keys}})
        )["isError"],
        true
    );
    let duplicate = json!({"command":{"op":"duplicate_object","name":source,"new_name":copy}});
    assert_ne!(
        tool_call(205, "scene_command", duplicate.clone())["isError"],
        true
    );
    assert_eq!(tool_call(206, "scene_command", duplicate)["isError"], true);
    let reply = tool_call(207, "scene_command", json!({"command":{"op":"scene"}}));
    let scene: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(scene[source], scene[copy]);
    assert!(!scene[copy]["modifiers"].as_array().unwrap().is_empty());
    assert_eq!(scene[copy]["translation_keys"].as_array().unwrap().len(), 2);
    let reply = tool_call(
        208,
        "object_material",
        json!({"object":copy,"command":{"op":"evaluate"}}),
    );
    let material: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(material["radiance"], json!([3., 3., 3.]));
    assert_ne!(
        tool_call(
            209,
            "scene_command",
            json!({"command":{"op":"translate_selection","name":copy,"vertices":[0],"offset":[0,0,10]}})
        )["isError"],
        true
    );
    let reply = tool_call(210, "scene_command", json!({"command":{"op":"scene"}}));
    let edited: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(edited[source], scene[source]);
    assert_ne!(edited[copy]["vertices"][0], scene[copy]["vertices"][0]);
    let query = json!({"command":{"op":"evaluated_mesh","name":copy,"frame":2}});
    let expected = tool_call(211, "scene_command", query.clone());
    assert_ne!(expected["isError"], true);
    for count in [2, 0] {
        let reply = tool_call(
            212,
            "scene_command",
            json!({"command":{"op":"apply_modifiers","name":copy}}),
        );
        let summary: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(summary["applied"], count);
        assert_eq!(summary["faces"], 24);
        let evaluated = tool_call(213, "scene_command", query.clone());
        assert_eq!(evaluated["content"], expected["content"]);
    }
    let reply = tool_call(214, "scene_command", json!({"command":{"op":"scene"}}));
    let baked: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!(baked[copy].get("modifiers").is_none());
    assert_eq!(baked[copy]["material"], edited[copy]["material"]);
    assert_eq!(
        baked[copy]["translation_keys"],
        edited[copy]["translation_keys"]
    );
    assert_eq!(baked[source], edited[source]);
    for (name, strength) in [("inflate", 0.5), ("deflate", -0.5)] {
        let mesh = json!({"vertices":[[0,0,0],[1,0,0],[0,2,0],[0,0,0]],"faces":[[0,1,2]]});
        assert_ne!(
            tool_call(
                215,
                "scene_command",
                json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
            )["isError"],
            true
        );
        let reply = tool_call(
            216,
            "scene_command",
            json!({"command":{"op":"sculpt_inflate","name":name,"center":[0,0,0],"radius":2,"strength":strength}}),
        );
        assert_eq!(
            serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap()["affected"],
            2
        );
        let reply = tool_call(
            217,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            result["vertices"],
            json!([
                [0., 0., 2. * strength],
                [1., 0., strength],
                [0., 2., 0.],
                [0., 0., 0.]
            ])
        );
    }
    for (name, normal) in [
        ("draw-fixed", json!([0, 2, 0])),
        ("draw-sampled", Value::Null),
    ] {
        let mesh = json!({"vertices":[[0,0,0],[1,0,0],[0,1,0],[0,0,1]],"faces":[[0,1,2],[1,0,3]]});
        assert_ne!(
            tool_call(
                218,
                "scene_command",
                json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
            )["isError"],
            true
        );
        let reply = tool_call(
            219,
            "scene_command",
            json!({"command":{"op":"sculpt_draw","name":name,"center":[0,0,0],"radius":2,"strength":0.5,"normal":normal}}),
        );
        assert_ne!(reply["isError"], true);
        let reply = tool_call(
            220,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let delta = if normal.is_null() {
            [
                0.,
                std::f64::consts::FRAC_1_SQRT_2,
                std::f64::consts::FRAC_1_SQRT_2,
            ]
        } else {
            [0., 1., 0.]
        };
        for k in 0..3 {
            assert!((mesh["vertices"][0][k].as_f64().unwrap() - delta[k]).abs() < 1e-8);
            assert!(
                (mesh["vertices"][3][k].as_f64().unwrap() - [0., 0., 1.][k] - 0.5 * delta[k]).abs()
                    < 1e-8
            );
        }
    }
    let name = "brush-path";
    let mesh = json!({"vertices":[[0,0,0],[2,0,0],[0,2,0]],"faces":[[0,1,2]]});
    assert_ne!(
        tool_call(
            221,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    let first = json!({"brush":"grab","center":[0,0,0],"radius":1,"delta":[0,0,1]});
    for (radius, invalid) in [(0, true), (1, false)] {
        let samples = json!([first,{"brush":"draw","center":[0,0,1],"radius":radius,"normal":[1,0,0],"strength":1}]);
        let reply = tool_call(
            222,
            "scene_command",
            json!({"command":{"op":"sculpt_stroke","name":name,"samples":samples}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
        if !invalid {
            let counts: Value =
                serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(counts["affected"], json!([1, 1]));
        }
        let reply = tool_call(
            223,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            result["vertices"][0],
            if invalid {
                json!([0., 0., 0.])
            } else {
                json!([1., 0., 1.])
            }
        );
    }
    let name = "mirrored";
    let mesh = json!({"vertices":[[-2,0,0],[2,0,0],[0,0,0]],"faces":[]});
    assert_ne!(
        tool_call(
            224,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    let samples = json!([{"brush":"grab","center":[2,0,0],"delta":[1,0,1],"radius":1},{"brush":"grab","center":[0,0,0],"delta":[0,1,0],"radius":1}]);
    let reply = tool_call(
        225,
        "scene_command",
        json!({"command":{"op":"sculpt_stroke","name":name,"samples":samples,"mirror_axes":[true,false,false]}}),
    );
    assert_eq!(
        serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap()["affected"],
        json!([2, 1])
    );
    let reply = tool_call(
        226,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        result["vertices"],
        json!([[-3., 0., 1.], [3., 0., 1.], [0., 1., 0.]])
    );
    let name = "flatten";
    let mesh = json!({"vertices":[[1,0,0],[-1,0,0],[0,1,0],[2,0,0]],"faces":[[0,2,1]]});
    assert_ne!(
        tool_call(
            227,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (normal, invalid) in [([0, 0, 0], true), ([2, 0, 0], false)] {
        let sample =
            json!({"brush":"flatten","center":[0,0,0],"normal":normal,"strength":1,"radius":2});
        let reply = tool_call(
            228,
            "scene_command",
            json!({"command":{"op":"sculpt_stroke","name":name,"samples":[sample],"mirror_axes":[true,false,false]}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
    }
    let reply = tool_call(
        229,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        result["vertices"],
        json!([[0.5, 0., 0.], [-0.5, 0., 0.], [0., 1., 0.], [2., 0., 0.]])
    );
    for (name, expected) in [("fill", [-0.5, 1.]), ("scrape", [-1., 0.5])] {
        let mesh = json!({"vertices":[[0,0,-1],[0,0,1],[1,0,0]],"faces":[[0,1,2]]});
        assert_ne!(
            tool_call(
                230,
                "scene_command",
                json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
            )["isError"],
            true
        );
        let sample =
            json!({"brush":name,"center":[0,0,0],"normal":[0,0,2],"strength":1,"radius":2});
        let reply = tool_call(
            231,
            "scene_command",
            json!({"command":{"op":"sculpt_stroke","name":name,"samples":[sample]}}),
        );
        assert_eq!(
            serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap()["affected"],
            json!([1])
        );
        let reply = tool_call(
            232,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            result["vertices"],
            json!([[0., 0., expected[0]], [0., 0., expected[1]], [1., 0., 0.]])
        );
    }
    for (brush, mode, expected) in [
        ("fill", "invert_displacement", [-1.5, 1.]),
        ("scrape", "invert_displacement", [-1., 1.5]),
        ("fill", "swap_height_depth", [-1., 0.5]),
        ("scrape", "swap_height_depth", [-0.5, 1.]),
        ("flatten", "swap_height_depth", [-0.5, 0.5]),
    ] {
        let name = format!("{brush}-{mode}");
        let mesh = json!({"vertices":[[0,0,-1],[0,0,1],[1,0,0]],"faces":[[0,1,2]]});
        assert_ne!(
            tool_call(
                233,
                "scene_command",
                json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
            )["isError"],
            true
        );
        let sample = json!({"brush":brush,"center":[0,0,0],"normal":[0,0,1],"strength":-1,"radius":2,"invert_mode":mode});
        assert_ne!(
            tool_call(
                234,
                "scene_command",
                json!({"command":{"op":"sculpt_stroke","name":name,"samples":[sample]}})
            )["isError"],
            true
        );
        let reply = tool_call(
            235,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            result["vertices"],
            json!([[0., 0., expected[0]], [0., 0., expected[1]], [1., 0., 0.]])
        );
    }
    for (name, strength, expected) in [
        ("plane-extents", 1., [-1., 0.25]),
        ("plane-swapped", -1., [-0.25, 1.]),
    ] {
        let mesh = json!({"vertices":[[0,0,-1],[0,0,1],[0,0,3]],"faces":[]});
        assert_ne!(
            tool_call(
                236,
                "scene_command",
                json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
            )["isError"],
            true
        );
        let sample = json!({"brush":"flatten","normal":[0,0,1],"center":[0,0,0],"radius":2,"depth":0.5,"height":2,"strength":strength,"invert_mode":"swap_height_depth"});
        assert_ne!(
            tool_call(
                237,
                "scene_command",
                json!({"command":{"op":"sculpt_stroke","name":name,"samples":[sample]}})
            )["isError"],
            true
        );
        let reply = tool_call(
            238,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result["vertices"][0][2], json!(expected[0]));
        assert_eq!(result["vertices"][1][2], json!(expected[1]));
        assert_eq!(
            result["vertices"][2][2],
            json!(if strength > 0. { 2.25 } else { 3. })
        );
    }
    let name = "array";
    let mesh =
        json!({"vertices":[[1,0,0],[3,0,0],[1,1,0],[1,2,0]],"edges":[[2,3]],"faces":[[0,1,2]]});
    assert_ne!(
        tool_call(
            239,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (count, invalid) in [(3, false), (0, true)] {
        let modifier = json!({"type":"array","count":count,"relative_offset":[-0.5,0,0],"constant_offset":[0,2,1]});
        let reply = tool_call(
            240,
            "scene_command",
            json!({"command":{"op":"set_modifiers","name":name,"modifiers":[modifier]}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
    }
    let reply = tool_call(
        241,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["vertices"][8], json!([-1., 4., 2.]));
    assert_eq!(result["edges"], json!([[2, 3], [6, 7], [10, 11]]));
    assert_eq!(result["faces"], json!([[0, 1, 2], [4, 5, 6], [8, 9, 10]]));
    for (length, step, count) in [
        (10., [3., 4., 0.], 3),
        (9.99, [3., 4., 0.], 2),
        (0., [3., 4., 0.], 1),
        (10., [0., 0., 0.], 1),
    ] {
        let modifier = json!({"type":"array","count":1,"fit_length":length,"relative_offset":[0,0,0],"constant_offset":step});
        assert_ne!(
            tool_call(
                242,
                "scene_command",
                json!({"command":{"op":"set_modifiers","name":"array","modifiers":[modifier]}})
            )["isError"],
            true
        );
        let reply = tool_call(
            243,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":"array"}}),
        );
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(mesh["vertices"].as_array().unwrap().len(), 4 * count);
        assert_eq!(
            mesh["vertices"][4 * (count - 1)],
            json!([
                1. + (count - 1) as f64 * step[0],
                (count - 1) as f64 * step[1],
                0.
            ])
        );
    }
    let name = "mirror-mesh";
    let mesh = json!({"vertices":[[0.0002,0,0],[1,0,0],[0,1,0],[0,0,1]],"faces":[[0,1,2]],"edges":[[0,3]]});
    assert_ne!(
        tool_call(
            244,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (modifier, n, faces) in [
        (json!({"type":"mirror"}), 5, 2),
        (json!({"type":"mirror","axes":[true,true,false]}), 6, 4),
        (json!({"type":"mirror","merge_distance":0}), 8, 2),
    ] {
        assert_ne!(
            tool_call(
                245,
                "scene_command",
                json!({"command":{"op":"set_modifiers","name":name,"modifiers":[modifier]}})
            )["isError"],
            true
        );
        let reply = tool_call(
            246,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let result: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(result["vertices"].as_array().unwrap().len(), n);
        assert_eq!(result["faces"].as_array().unwrap().len(), faces);
        if n == 8 {
            assert_eq!(result["faces"][1], json!([4, 6, 5]));
            assert_eq!(result["edges"], json!([[0, 3], [4, 7]]));
        } else {
            assert_eq!(result["vertices"][0], json!([0., 0., 0.]));
            assert_eq!(result["faces"][1], json!([0, 2, 4]));
            assert_eq!(result["edges"], json!([[0, 3]]));
        }
    }
    let name = "extrude-edges";
    let mesh =
        json!({"vertices":[[0,0,0],[1,0,0],[0,1,0],[0,2,0]],"edges":[[2,3]],"faces":[[0,1,2]]});
    assert_ne!(
        tool_call(
            247,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (edges, invalid) in [
        (json!([[1, 2], [0, 3]]), true),
        (json!([[1, 2], [3, 2]]), false),
    ] {
        let reply = tool_call(
            248,
            "scene_command",
            json!({"command":{"op":"extrude_edges","name":name,"edges":edges,"offset":[0,0,1]}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
    }
    let reply = tool_call(
        249,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["vertices"].as_array().unwrap().len(), 7);
    assert_eq!(result["vertices"][4], json!([0., 1., 1.]));
    assert_eq!(
        result["faces"],
        json!([[0, 1, 2], [2, 1, 5, 4], [3, 2, 4, 6]])
    );
    assert!(result.get("edges").is_none());
    let name = "wire-first";
    assert_ne!(
        tool_call(
            250,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    let reply = tool_call(
        251,
        "scene_command",
        json!({"command":{"op":"extrude_edges","name":name,"edges":[[2,3],[2,1]],"offset":[0,0,1]}}),
    );
    assert_ne!(reply["isError"], true);
    let reply = tool_call(
        252,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        result["faces"],
        json!([[0, 1, 2], [3, 2, 5, 4], [2, 1, 6, 5]])
    );
    let name = "vertex-extrusion";
    assert_ne!(
        tool_call(
            253,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":{"vertices":[[0,0,0],[1,0,0]],"edges":[[0,1]],"faces":[]}}})
        )["isError"],
        true
    );
    let mut top = Vec::new();
    for (vertices, invalid) in [(json!([0, 5]), true), (json!([1, 0, 1]), false)] {
        let reply = tool_call(
            254,
            "scene_command",
            json!({"command":{"op":"extrude_vertices","name":name,"vertices":vertices,"offset":[0,1,0]}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
        if !invalid {
            let out: Value =
                serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
            top.extend([
                out["vertices"]["0"].as_u64().unwrap(),
                out["vertices"]["1"].as_u64().unwrap(),
            ]);
        }
    }
    let reply = tool_call(
        255,
        "scene_command",
        json!({"command":{"op":"make_edge_face","name":name,"vertices":top}}),
    );
    assert_ne!(reply["isError"], true);
    let reply = tool_call(
        256,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        result["vertices"],
        json!([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]])
    );
    assert_eq!(result["edges"], json!([[0, 1], [0, 2], [1, 3], [2, 3]]));
    assert_eq!(result["faces"], json!([]));
    let name = "individual-faces";
    let mesh = json!({"vertices":[[0,0,0],[1,0,0],[0,1,0],[0,0,1]],"faces":[[0,1,2],[1,0,3]]});
    assert_ne!(
        tool_call(
            257,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":mesh}})
        )["isError"],
        true
    );
    for (faces, invalid) in [(json!([0, 2]), true), (json!([0, 1]), false)] {
        let reply = tool_call(
            258,
            "scene_command",
            json!({"command":{"op":"extrude_individual_faces","name":name,"faces":faces,"distance":-2}}),
        );
        assert_eq!(reply["isError"] == true, invalid);
        if !invalid {
            assert_eq!(
                serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap())
                    .unwrap(),
                json!({"cap_faces":[0,1],"side_count":6})
            );
        }
    }
    let reply = tool_call(
        259,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["vertices"][4], json!([0., 0., -2.]));
    assert_eq!(result["vertices"][8], json!([0., -2., 0.]));
    assert_eq!(result["faces"][0], json!([4, 5, 6]));
    assert_eq!(result["faces"][1], json!([7, 8, 9]));
    assert_eq!(result["faces"][2], json!([0, 1, 5, 4]));
    assert_eq!(result["faces"][5], json!([1, 0, 8, 7]));
    let name = "build-face";
    assert_ne!(
        tool_call(
            260,
            "scene_command",
            json!({"command":{"op":"mesh","name":name,"mesh":{"vertices":[[9,9,9]],"faces":[]}}})
        )["isError"],
        true
    );
    let reply = tool_call(
        261,
        "scene_command",
        json!({"command":{"op":"add_vertices","name":name,"positions":[[0,0,0],[1,0,0],[0,1,0]]}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    let indices = &result["vertices"];
    assert_eq!(*indices, json!([1, 2, 3]));
    for vertices in [json!([indices[0], indices[1]]), indices.clone()] {
        assert_ne!(
            tool_call(
                262,
                "scene_command",
                json!({"command":{"op":"make_edge_face","name":name,"vertices":vertices}})
            )["isError"],
            true
        );
    }
    let reply = tool_call(
        263,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(result["faces"], json!([[1, 2, 3]]));
    assert_eq!(result["vertices"][0], json!([9., 9., 9.]));
    assert!(result.get("edges").is_none());
    for (positions, invalid) in [
        (json!([[0, [0, 0, 0]], [6, [0, 0, 1]]]), true),
        (json!([[1, [2, 0, 1]], [3, [0, 4, -1]]]), false),
    ] {
        let reply = tool_call(
            264,
            "scene_command",
            json!({"command":{"op":"set_vertex_positions","name":name,"positions":positions}}),
        );
        assert_eq!(reply["isError"] == true, invalid, "{reply}");
    }
    let reply = tool_call(
        265,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let result: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        result["vertices"],
        json!([[9., 9., 9.], [2., 0., 1.], [1., 0., 0.], [0., 4., -1.]])
    );
    assert_eq!(result["faces"], json!([[1, 2, 3]]));
    let args = json!({"command":{"op":"transform_selection","name":name,"vertices":[1],"edges":[[2,3]],"faces":[0],"pivot":[1,0,0],"scale":[2,1,1],"rotation_euler":[0,0,std::f64::consts::FRAC_PI_2],"offset":[0,1,2]}});
    let reply = tool_call(266, "scene_command", args);
    assert_eq!(
        serde_json::from_str::<Value>(reply["content"][0]["text"].as_str().unwrap()).unwrap()["affected"],
        3
    );
    let reply = tool_call(
        267,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let mesh: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    let vertices: Vec<[f64; 3]> = serde_json::from_value(mesh["vertices"].clone()).unwrap();
    for (p, q) in vertices
        .iter()
        .zip([[9., 9., 9.], [1., 3., 3.], [1., 1., 2.], [-3., -1., 1.]])
    {
        for k in 0..3 {
            assert!((p[k] - q[k]).abs() < 1e-10);
        }
    }
    let reply = tool_call(
        268,
        "scene_command",
        json!({"command":{"op":"make_edge_face","name":name,"vertices":[0,2,1]}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        269,
        "scene_command",
        json!({"command":{"op":"delete_edges_faces","name":name,"edges":[[2,1],[0,3]]}}),
    );
    assert_eq!(reply["isError"], true);
    let reply = tool_call(
        270,
        "scene_command",
        json!({"command":{"op":"delete_edges_faces","name":name,"edges":[[2,1],[1,2]]}}),
    );
    let stats: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(stats, json!({"affected":1,"removed_faces":2}));
    let reply = tool_call(
        271,
        "scene_command",
        json!({"command":{"op":"delete_edges_faces","name":name,"edges":[[2,0]]}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        272,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let after: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(after["vertices"], mesh["vertices"]);
    assert_eq!(after["faces"], json!([]));
    assert_eq!(after["edges"], json!([[0, 1], [1, 3], [2, 3]]));
    let name = "displace-test";
    for (id, command) in [
        (
            273,
            json!({"op":"mesh","name":name,"mesh":{"vertices":[[0,0,0],[1,0,0],[0,1,0]],"faces":[[0,1,2]]}}),
        ),
        (
            274,
            json!({"op":"set_modifiers","name":name,"modifiers":[{"type":"displace"},{"type":"displace","direction":"y","strength":-4,"midlevel":0.25}]}),
        ),
    ] {
        let reply = tool_call(id, "scene_command", json!({"command":command}));
        assert_ne!(reply["isError"], true, "{reply}");
    }
    let reply = tool_call(
        275,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let displaced: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        displaced["vertices"],
        json!([[0., -3., 0.5], [1., -3., 0.5], [0., -2., 0.5]])
    );
    assert_eq!(displaced["faces"], json!([[0, 1, 2]]));
    // For a triangle with x = [0,1,0], one full midpoint pass yields
    // [1/4,1/2,1/4]. The next pass must use those updated coordinates.
    let reply = tool_call(
        276,
        "scene_command",
        json!({"command":{"op":"set_modifiers","name":name,"modifiers":[{"type":"smooth","factor":1,"repeat":2,"axes":[true,false,false]}]}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        277,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let smooth: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        smooth["vertices"],
        json!([[0.3125, 0., 0.], [0.375, 0., 0.], [0.3125, 1., 0.]])
    );
    // Trimmed Blender 2.80 cube from blend 0.9.0's example files,
    // with an X/Y MirrorModifierData block and merge tolerance 0.125.
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/mirror-cube.blend.gz"
    );
    let reply = tool_call(
        376,
        "scene_command",
        json!({"command":{"op":"inspect_blend","path":path}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let inventory: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    let cube = &inventory["objects"][0];
    assert_eq!(cube["type"], "mesh");
    assert_eq!(cube["name"], "Cube");
    assert_eq!(cube["data"], inventory["datablocks"]["meshes"][0]);
    let name = "imported mirror cube";
    let reply = tool_call(
        278,
        "scene_command",
        json!({"command":{"op":"import_blend_object","path":path,"object":cube["name"],"name":name}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        279,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let reflected: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    let verts = reflected["vertices"].as_array().unwrap();
    assert_eq!(verts.len(), 32);
    assert_eq!(reflected["faces"].as_array().unwrap().len(), 24);
    for i in 0..8 {
        let [x, y, z]: [f64; 3] = serde_json::from_value(verts[i].clone()).unwrap();
        assert_eq!(verts[i + 8], json!([-x, y, z]));
        assert_eq!(verts[i + 16], json!([x, -y, z]));
        assert_eq!(verts[i + 24], json!([-x, -y, z]));
    }
    // Put one side inside the imported weld tolerance and create a loose diagonal.
    let positions: Vec<_> = verts[..4]
        .iter()
        .enumerate()
        .map(|(i, p)| json!([i, [0.05, p[1], p[2]]]))
        .collect();
    for (id, command) in [
        (
            280,
            json!({"op":"set_vertex_positions","name":name,"positions":positions}),
        ),
        (
            281,
            json!({"op":"make_edge_face","name":name,"vertices":[0,3]}),
        ),
    ] {
        let reply = tool_call(id, "scene_command", json!({"command":command}));
        assert_ne!(reply["isError"], true, "{reply}");
    }
    let reply = tool_call(
        282,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let welded: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    let points = welded["vertices"].as_array().unwrap();
    assert_eq!(points.len(), 24);
    assert_eq!(points.iter().filter(|p| p[0] == 0.).count(), 8);
    let faces = welded["faces"].as_array().unwrap();
    assert_eq!(faces.len(), 22);
    assert_eq!(
        faces
            .iter()
            .filter(|face| face
                .as_array()
                .unwrap()
                .iter()
                .all(|v| points[v.as_u64().unwrap() as usize][0] == 0.))
            .count(),
        2
    );
    assert_eq!(welded["edges"], json!([[0, 3], [12, 15]]));
    // Reevaluation snaps the generated surface but leaves editable coordinates intact.
    let reply = tool_call(283, "scene_command", json!({"command":{"op":"scene"}}));
    let base: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(base[name]["vertices"][0][0], 0.05);
    let name = "render subdivision";
    let reply = tool_call(
        284,
        "scene_command",
        json!({"command":{"op":"cube","name":name,"size":2,"center":[800,0,0]}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let camera = json!({"position":[800,0,5],"span":3,"width":40,"height":40,"background":[1,1,1]});
    let mut images = Vec::new();
    for (index, (viewport, render)) in [(0, 0), (0, 2), (2, 2)].into_iter().enumerate() {
        let id = 285 + 3 * index as u32;
        let reply = tool_call(
            id,
            "scene_command",
            json!({"command":{"op":"set_modifiers","name":name,"modifiers":[{"type":"subdivision_surface","levels":viewport,"render_levels":render}]}}),
        );
        assert_ne!(reply["isError"], true, "{reply}");
        let reply = tool_call(
            id + 1,
            "scene_command",
            json!({"command":{"op":"evaluated_mesh","name":name}}),
        );
        let mesh: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            mesh["faces"].as_array().unwrap().len(),
            if viewport == 0 { 6 } else { 96 }
        );
        let reply = tool_call(id + 2, "render_png", camera.clone());
        images.push(reply["content"][0]["data"].as_str().unwrap().to_owned());
    }
    assert_ne!(images[0], images[1]);
    assert_eq!(images[1], images[2]);
    let name = "weld test";
    let reply = tool_call(
        294,
        "scene_command",
        json!({"command":{"op":"mesh","name":name,"mesh":{
            "vertices":[[0,0,0],[1,0,0],[2,1,0],[2,2,0],[1,2,0],[0,1,0],[0,0,1]],
            "faces":[[0,1,2,3,4,5],[0,3,6]],"edges":[[3,6]]
        }}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        295,
        "scene_command",
        json!({"command":{"op":"merge_vertices_center","name":name,"vertices":[0,3,99]}}),
    );
    assert_eq!(reply["isError"], true);
    let reply = tool_call(
        296,
        "scene_command",
        json!({"command":{"op":"merge_vertices_center","name":name,"vertices":[3,0,3]}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        297,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let welded: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(
        welded["vertices"],
        json!([
            [1., 1., 0.],
            [1., 0., 0.],
            [2., 1., 0.],
            [1., 2., 0.],
            [0., 1., 0.],
            [0., 0., 1.]
        ])
    );
    assert_eq!(welded["faces"], json!([[0, 1, 2], [0, 3, 4]]));
    assert_eq!(welded["edges"], json!([[0, 5]]));
    let reply = tool_call(
        298,
        "scene_command",
        json!({"command":{"op":"merge_vertices_target","name":name,"vertices":[1,4],"target":2}}),
    );
    assert_eq!(reply["isError"], true);
    let reply = tool_call(
        299,
        "scene_command",
        json!({"command":{"op":"merge_vertices_target","name":name,"vertices":[1,4],"target":4}}),
    );
    let merged: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(merged["vertex"], 3);
    let reply = tool_call(
        300,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let welded: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(welded["vertices"][3], json!([0., 1., 0.]));
    assert_eq!(welded["faces"], json!([[0, 3, 1], [0, 2, 3]]));
    assert_eq!(welded["edges"], json!([[0, 4]]));
    let reply = tool_call(
        301,
        "scene_command",
        json!({"command":{"op":"set_vertex_positions","name":name,"positions":[[merged["vertex"],[5,6,7]]]}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        302,
        "node_tree",
        json!({"command":{"op":"put","name":"icosphere","tree":{"tree_type":"GeometryNodeTree","nodes":{"level":{"type":"ShaderNodeValue","value":2},"sphere":{"type":"GeometryNodeMeshIcoSphere","inputs":[3,{"from":"level"}]}}}}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        303,
        "bake_mesh",
        json!({"tree":"icosphere","node":"sphere","object":"ico bake"}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        304,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":"ico bake"}}),
    );
    let ico: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    let vertices = ico["vertices"].as_array().unwrap();
    assert_eq!(vertices.len(), 42);
    assert_eq!(ico["faces"].as_array().unwrap().len(), 80);
    for p in vertices {
        let [x, y, z]: [f64; 3] = serde_json::from_value(p.clone()).unwrap();
        assert!((x.hypot(y).hypot(z) - 3.).abs() < 1e-4);
    }
    let reply = tool_call(
        305,
        "node_tree",
        json!({"command":{"op":"evaluate","name":"icosphere","node":"sphere","output":"UV Map"}}),
    );
    let uv: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(uv["domain"], "CORNER");
    let corners = uv["values"].as_array().unwrap();
    assert_eq!(corners.len(), 240);
    // The first corners of base faces 0 and 2 share the south pole in 3D.
    // Their UVs must remain separate after subdivision.
    for (i, expected) in [
        (0, [0.181819, 0.]),
        (1, [0.2272735, 0.0787305]),
        (24, [0.909091, 0.]),
    ] {
        for (j, v) in expected.into_iter().enumerate() {
            assert!((corners[i][j].as_f64().unwrap() - v).abs() < 1e-6);
        }
    }
    let reply = tool_call(
        306,
        "node_tree",
        json!({"command":{"op":"put","name":"thermal","tree":{"tree_type":"ShaderNodeTree","nodes":{"temp":{"type":"ShaderNodeValue","value":12000},"bb":{"type":"ShaderNodeBlackbody","temperature":{"from":"temp"}},"emit":{"type":"ShaderNodeEmission","color_link":{"from":"bb"},"strength":2}}}}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        307,
        "node_tree",
        json!({"command":{"op":"evaluate","name":"thermal","node":"emit"}}),
    );
    let closure: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    for (channel, expected) in [1.652591, 1.989016, 3.1326154].into_iter().enumerate() {
        assert!((closure["radiance"][channel].as_f64().unwrap() - expected).abs() < 1e-6);
    }
    let reply = tool_call(
        308,
        "node_tree",
        json!({"command":{"op":"put","name":"luma","tree":{"tree_type":"ShaderNodeTree","nodes":{"source":{"type":"ShaderNodeRGB","color":[2,0.5,0,0]},"bw":{"type":"ShaderNodeRGBToBW","color_link":{"from":"source"}},"light":{"type":"ShaderNodeEmission","strength":{"from":"bw"}}}}}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let reply = tool_call(
        309,
        "node_tree",
        json!({"command":{"op":"evaluate","name":"luma","node":"bw","output":"Val"}}),
    );
    let val: f64 = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert!((val - 0.7828).abs() < 1e-6);
    let reply = tool_call(
        310,
        "node_tree",
        json!({"command":{"op":"evaluate","name":"luma","node":"light"}}),
    );
    let surface: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    for value in surface["radiance"].as_array().unwrap() {
        assert!((value.as_f64().unwrap() - val).abs() < 1e-6);
    }
    let reply = tool_call(
        311,
        "node_tree",
        json!({"command":{"op":"put","name":"math edit","tree":{"tree_type":"GeometryNodeTree","nodes":{"v":{"type":"ShaderNodeValue","value":3},"m":{"type":"ShaderNodeMath","inputs":[{"from":"v"},2]}}}}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    for (index,(edit,expected)) in [
        (None,5.),
        (Some(json!({"action":"set_math_operation","id":"m","operation":"MULTIPLY","use_clamp":true})),1.),
        (Some(json!({"action":"set_math_operation","id":"m","operation":"ADD"})),1.),
        (Some(json!({"action":"set_math_operation","id":"m","operation":"MULTIPLY_ADD","use_clamp":false})),6.5),
    ].into_iter().enumerate(){
        let id=312+2*index as u32;
        if let Some(edit)=edit {
            let reply=tool_call(id,"node_tree",json!({"command":{"op":"edit","name":"math edit","edits":[edit]}}));
            assert_ne!(reply["isError"],true,"{reply}");
        }
        let reply=tool_call(id+1,"node_tree",json!({"command":{"op":"evaluate","name":"math edit","node":"m"}}));
        let actual:f64=serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(actual,expected);
    }
    let name = "stack editing";
    let reply = tool_call(
        320,
        "scene_command",
        json!({"command":{"op":"mesh","name":name,"mesh":{"vertices":[[1,0,0]],"faces":[]}}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let mirror = json!({"type":"mirror"});
    let offset = json!({"type":"displace","direction":"x","strength":2});
    for (index,(edits,invalid,xs)) in [
        (json!([{"action":"insert","index":0,"modifier":mirror},{"action":"insert","index":0,"modifier":offset}]),false,vec![2.,-2.]),
        (json!([{"action":"move","from":0,"to":1}]),false,vec![2.,0.]),
        (json!([{"action":"remove","index":0},{"action":"move","from":1,"to":0}]),true,vec![2.,0.]),
        (json!([{"action":"remove","index":0},{"action":"replace","index":0,"modifier":{"type":"array","count":0}}]),true,vec![2.,0.]),
        (json!([{"action":"remove","index":1},{"action":"replace","index":0,"modifier":offset}]),false,vec![2.]),
    ].into_iter().enumerate(){
        let id=321+2*index as u32;
        let reply=tool_call(id,"scene_command",json!({"command":{"op":"edit_modifiers","name":name,"edits":edits}}));
        assert_eq!(reply["isError"]==true,invalid,"{reply}");
        let reply=tool_call(id+1,"scene_command",json!({"command":{"op":"evaluated_mesh","name":name}}));
        let mesh:Value=serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let expected:Vec<_>=xs.into_iter().map(|x|[x,0.,0.]).collect();
        assert_eq!(mesh["vertices"],json!(expected));
    }
    let reply = tool_call(
        331,
        "scene_command",
        json!({"command":{"op":"edit_modifiers","name":name,"edits":[{"action":"insert","index":1,"modifier":mirror}]}}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    for (id, count, invalid) in [(332, 3, true), (333, 0, false), (334, 1, false)] {
        let reply = tool_call(
            id,
            "scene_command",
            json!({"command":{"op":"apply_modifiers","name":name,"count":count}}),
        );
        assert_eq!(reply["isError"] == true, invalid, "{reply}");
    }
    let reply = tool_call(335, "scene_command", json!({"command":{"op":"scene"}}));
    let scene: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(scene[name]["vertices"], json!([[2., 0., 0.]]));
    let remaining = scene[name]["modifiers"].as_array().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0]["type"], "mirror");
    let reply = tool_call(
        336,
        "scene_command",
        json!({"command":{"op":"evaluated_mesh","name":name}}),
    );
    let mesh: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(mesh["vertices"], json!([[2., 0., 0.], [-2., 0., 0.]]));
    for (index, (fit, dimension, sensor)) in [
        ("horizontal", 24., 36.),
        ("vertical", 48., 24.),
        ("auto", 48., 36.),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 337 + 2 * index as u32;
        let mut camera = json!({"position":[800,0,5],"width":24,"height":48,"background":[1,1,1],"shift_x":0.125,"shift_y":-0.125,
            "lens":{"focal_length_mm":40,"sensor_fit":fit}});
        let physical = tool_call(id, "render_png", camera.clone());
        let data = physical["content"][0]["data"].as_str().unwrap();
        camera.as_object_mut().unwrap().remove("lens");
        camera["horizontal_fov"] = json!(2. * (24_f64 * sensor / (2. * 40. * dimension)).atan());
        camera["shift_x"] = json!(0.125 * dimension / 24.);
        camera["shift_y"] = json!(-0.125 * dimension / 24.);
        let angular = tool_call(id + 1, "render_png", camera);
        assert_eq!(angular["content"][0]["data"].as_str().unwrap(), data);
    }
    let reply = tool_call(
        343,
        "render_png",
        json!({"position":[800,0,5],"width":24,"height":48,"span":3,"lens":{"focal_length_mm":40}}),
    );
    assert_eq!(reply["isError"], true);
    // A 3:1 pixel spans three square reference pixels horizontally, with
    // its sample center at the middle pixel. Auto fit must use display aspect.
    let mut camera = json!({"position":[800,0,5],"width":11,"height":19,"pixel_aspect":[3,1],
        "lens":{"focal_length_mm":40},"shift_x":0.05,"shift_y":0.08,"background":[1,1,1]});
    let reply = tool_call(344, "render_emission", camera.clone());
    let wide: Value = serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    camera["width"] = json!(33);
    camera.as_object_mut().unwrap().remove("pixel_aspect");
    let reply = tool_call(345, "render_emission", camera);
    let square: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
    let pixels = wide["pixels"].as_array().unwrap();
    assert_eq!(pixels.len(), 209);
    assert!(pixels.iter().any(|p| p != &pixels[0]));
    for (i, p) in pixels.iter().enumerate() {
        assert_eq!(p, &square["pixels"][3 * i + 1]);
    }
    let camera = json!({"position":[800,0,5],"span":3,"width":24,"height":18,"samples_per_axis":2,"pixel_aspect":[1.5,1.]});
    let reply = tool_call(346, "render_png", camera.clone());
    let bytes = BASE64_STANDARD
        .decode(reply["content"][0]["data"].as_str().unwrap())
        .unwrap();
    let reader = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let dims = reader.info().pixel_dims.unwrap();
    assert_eq!(
        (dims.xppu, dims.yppu, dims.unit),
        (2, 3, png::Unit::Unspecified)
    );
    let movie = dir.path().join("anamorphic.mp4");
    let reply = tool_call(
        347,
        "render_mp4",
        json!({"path":movie,"fps":{"numerator":30000,"denominator":1001},"start":1,"end":2,"camera":camera}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=sample_aspect_ratio,display_aspect_ratio,avg_frame_rate,nb_frames",
            "-of",
            "json",
        ])
        .arg(movie)
        .output()
        .unwrap();
    assert!(probe.status.success());
    let metadata: Value = serde_json::from_slice(&probe.stdout).unwrap();
    assert_eq!(metadata["streams"][0]["sample_aspect_ratio"], "3:2");
    assert_eq!(metadata["streams"][0]["display_aspect_ratio"], "2:1");
    assert_eq!(metadata["streams"][0]["avg_frame_rate"], "30000/1001");
    assert_eq!(metadata["streams"][0]["nb_frames"], "2");
    let bad = dir.path().join("invalid-rate.mp4");
    let reply = tool_call(
        348,
        "render_mp4",
        json!({"path":bad,"fps":{"numerator":30,"denominator":0},"start":1,"end":2,"camera":camera}),
    );
    assert_eq!(reply["isError"], true);
    assert!(!bad.exists());
    let mut zoom = json!({"position":[800,0,5],"width":32,"height":32,"background":[1,1,1],"lens":{"focal_length_mm":35}});
    zoom["animation"] = json!({"focal_length_mm":[{"frame":3,"value":60},{"frame":1,"value":20}]});
    let reply = tool_call(
        349,
        "render_png_sequence",
        json!({"start":1,"end":3,"camera":zoom}),
    );
    let frames = reply["content"].as_array().unwrap();
    assert_eq!(frames.len(), 3);
    assert_ne!(frames[0]["data"], frames[2]["data"]);
    zoom.as_object_mut().unwrap().remove("animation");
    for (i, focal) in [20, 40, 60].into_iter().enumerate() {
        zoom["lens"]["focal_length_mm"] = json!(focal);
        let fixed = tool_call(350 + i as u32, "render_png", zoom.clone());
        assert_eq!(frames[i]["data"], fixed["content"][0]["data"]);
    }
    zoom["animation"] = json!({
        "focal_length_mm":[{"frame":1,"value":20},{"frame":3,"value":60}],
        "shift_x":[{"frame":1,"value":-0.25},{"frame":3,"value":0.25}],
        "shift_y":[{"frame":1,"value":0.25},{"frame":3,"value":0.0}]
    });
    let path = dir.path().join("zoom-shift.mp4");
    let reply = tool_call(
        353,
        "render_mp4",
        json!({"start":1,"end":3,"camera":zoom,"fps":24,"path":path}),
    );
    assert_ne!(reply["isError"], true, "{reply}");
    let decoded = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "rawvideo", "-pix_fmt", "gray", "pipe:1"])
        .output()
        .unwrap();
    assert!(decoded.status.success());
    assert_eq!(decoded.stdout.len(), 3 * 32 * 32);
    zoom.as_object_mut().unwrap().remove("animation");
    for (i, frame) in decoded.stdout.as_chunks::<1024>().0.iter().enumerate() {
        zoom["lens"]["focal_length_mm"] = json!(20 + i * 20);
        zoom["shift_x"] = json!(-0.25 + i as f64 * 0.25);
        zoom["shift_y"] = json!(0.25 - i as f64 * 0.125);
        let fixed = tool_call(354 + i as u32, "render_emission", zoom.clone());
        let reference: Value =
            serde_json::from_str(fixed["content"][0]["text"].as_str().unwrap()).unwrap();
        let pixels = reference["pixels"].as_array().unwrap();
        assert!(pixels.iter().any(|p| p != &pixels[0]));
        for (sample, pixel) in frame.iter().zip(pixels) {
            assert_eq!(*sample > 127, pixel[0].as_f64().unwrap() > 0.5);
        }
    }
    let mut ortho =
        json!({"width":32,"height":32,"span":4,"position":[800,0,5],"background":[1,1,1]});
    ortho["animation"] = json!({"span":[{"frame":1,"value":2,"interpolation":"bezier","handle_right":[2,2]},{"frame":3,"value":6,"handle_left":[2,2]}]});
    let reply = tool_call(
        357,
        "render_png_sequence",
        json!({"start":1,"end":3,"camera":ortho}),
    );
    let frames = reply["content"].as_array().unwrap();
    assert_eq!(frames.len(), 3);
    assert_ne!(frames[0]["data"], frames[2]["data"]);
    ortho.as_object_mut().unwrap().remove("animation");
    for (i, width) in [2., 2.5, 6.].into_iter().enumerate() {
        ortho["span"] = json!(width);
        let fixed = tool_call(358 + i as u32, "render_png", ortho.clone());
        assert_eq!(frames[i]["data"], fixed["content"][0]["data"]);
    }
    ortho.as_object_mut().unwrap().remove("span");
    ortho["lens"] = json!({"focal_length_mm":35});
    ortho["animation"] = json!({"span":[{"frame":1,"value":2}]});
    assert_eq!(tool_call(361, "render_png", ortho)["isError"], true);
    drop(input);
    assert!(child.wait().unwrap().success());
}
