use serde_json::{Value, json};
use std::process::Command;

#[test]
fn replay_job_and_preserve_existing_output() {
    let bin = env!("CARGO_BIN_EXE_headless-blender");
    let dir = tempfile::tempdir().unwrap();
    let mut steps: Vec<Value> = serde_json::from_str(include_str!("../examples/gem.json")).unwrap();
    let schema: Value =
        serde_json::from_slice(&Command::new(bin).arg("--schema").output().unwrap().stdout)
            .unwrap();
    for step in &steps {
        assert!(
            schema["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["name"] == step["name"])
        );
    }
    steps.retain(|s| {
        !matches!(
            s["name"].as_str(),
            Some("render_mp4" | "render_exr" | "scene_command")
        )
    });
    let job = dir.path().join("test.json");
    steps.push(json!({"name":"scene_command","arguments":{"command":{"op":"export_obj_file","path":"after.obj"}}}));
    std::fs::write(&job, serde_json::to_vec(&steps).unwrap()).unwrap();
    let run = || {
        Command::new(bin)
            .current_dir(dir.path())
            .arg("--run")
            .arg(&job)
            .output()
            .unwrap()
    };
    let first = run();
    assert!(first.status.success(), "{first:?}");
    let image = dir.path().join("gem.png");
    assert!(std::fs::read(&image).unwrap().starts_with(b"\x89PNG"));
    std::fs::remove_file(dir.path().join("after.obj")).unwrap();
    std::fs::write(&image, b"existing").unwrap();
    let second = run();
    assert!(!second.status.success());
    assert_eq!(std::fs::read(image).unwrap(), b"existing");
    assert!(!dir.path().join("after.obj").exists());
    let error: Value = serde_json::from_str(
        String::from_utf8(second.stdout)
            .unwrap()
            .lines()
            .last()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(error["ok"], false);
    assert!(error["error"].as_str().unwrap().starts_with("step 5:"));
}
