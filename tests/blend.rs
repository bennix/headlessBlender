use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
fn run(commands: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_headless-blender"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    for c in commands {
        writeln!(child.stdin.as_mut().unwrap(), "{c}").unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect()
}
#[test]
fn standalone_blend_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.blend");
    let b = dir.path().join("b.blend");
    let uv = json!([[0, 0], [1, 0], [0.5, 1]]);
    let second = json!([[-1, 2], [0, 2], [0.25, 3]]);
    let result = run(&[
        json!({"op":"mesh","name":"面","mesh":{"vertices":[[0,0,0],[1,0,0],[0,1,0]],"faces":[[0,1,2]]}}),
        json!({"op":"mesh","name":"线","mesh":{"vertices":[[0,0,0],[0,1,2]],"edges":[[1,0]],"faces":[]}}),
        json!({"op":"mesh","name":"点","mesh":{"vertices":[[0,1,0]],"faces":[]}}),
        json!({"op":"export_blend","path":a,"uv_maps":{"面":{"Atlas":uv,"第二层":second}}}),
        json!({"op":"export_blend","path":a}),
    ]);
    assert!(result[..4].iter().all(|v| v["ok"] == true), "{result:?}");
    assert_eq!(result[4]["ok"], false);
    let result = run(&[
        json!({"op":"import_blend_objects","path":a,"preserve_edge_indices":true}),
        json!({"op":"export_blend","path":b,"compress":true}),
    ]);
    assert_eq!(result[1]["result"]["objects"], 3, "{result:?}");
    assert!(
        std::fs::read(&b)
            .unwrap()
            .starts_with(&[0x28, 0xb5, 0x2f, 0xfd])
    );
    let result = run(&[
        json!({"op":"import_blend_meshes","path":b}),
        json!({"op":"read_blend_uv_map","path":b,"datablock":"面","name":"第二层"}),
        json!({"op":"obj"}),
    ]);
    assert_eq!(
        result[1]["result"]["values"],
        json!([[-1.0, 2.0], [0.0, 2.0], [0.25, 3.0]]),
        "{result:?}"
    );
    let obj = result[2]["result"].as_str().unwrap();
    assert!(
        obj.contains("vt 0.5 1") && obj.contains("l ") && obj.contains("o 点"),
        "{obj}"
    );
}

#[test]
fn studio_material_and_render() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("material.blend");
    let materials =
        json!({"Panel":{"color":[0.7,0.01,0.01],"gloss":0.45,"metal":0.2,"smooth":true}});
    let results = run(&[
        json!({"op":"cube","name":"Panel","size":1}),
        json!({"op":"export_blend","path":file,"materials":materials}),
        json!({"op":"inspect_blend","path":file}),
    ]);
    assert_eq!(
        results[2]["result"]["datablocks"]["materials"],
        json!(["Panel"])
    );
    let steps = json!([
        {"name":"scene_command","arguments":{"command":{"op":"import_blend_objects","path":file}}},
        {"name":"render_emission","arguments":{"position":[0,0,4],"span":3,"width":9,"height":9,"studio":{"materials":materials,"occlusion_samples":4},"film_transparent":true}}
    ]);
    let job = dir.path().join("test.json");
    std::fs::write(&job, steps.to_string()).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_headless-blender"))
        .arg("--run")
        .arg(job)
        .output()
        .unwrap();
    let s = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{s}");
    let last: Value = serde_json::from_str(s.lines().last().unwrap()).unwrap();
    let frame = &last["result"];
    assert_eq!(frame["alpha"][0], 0.0);
    assert_eq!(frame["alpha"][40], 1.0);
    let pixel = &frame["pixels"][40];
    assert!(pixel[0].as_f64().unwrap() > pixel[1].as_f64().unwrap());
}
