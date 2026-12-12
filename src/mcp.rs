use crate::{Request, Scene, execute};
use base64::prelude::*;
use rmcp::{
    ServerHandler, ServiceExt,
    handler::server::wrapper::Parameters,
    model::{CallToolResult, ContentBlock, ServerCapabilities, ServerConfig},
    tool, tool_handler, tool_router,
};
use std::{io, sync::Mutex};

#[derive(Default)]
struct Server {
    scene: Mutex<Scene>,
    trees: Mutex<crate::nodes::Trees>,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct Arguments {
    command: Request,
}
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct BakeMesh {
    /// Return endpoint pairs for these indices in the evaluated node output's explicit edge array.
    /// Pairs retain request order and can be passed to mesh selection commands.
    #[serde(default)]
    edge_indices: Vec<usize>,
    tree: String,
    node: String,
    object: String,
    /// Object supplying Group Input geometry, evaluated in world space at the bake frame.
    source_object: Option<String>,
    /// Fractional scene frame to bake (default 1).
    frame: Option<f64>,
    /// Playback rate for Scene Time in a standalone node tree (default 24).
    fps: Option<f64>,
}
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct MaterialRequest {
    object: String,
    command: MaterialCommand,
}
#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
enum MaterialCommand {
    Bind { tree: String, node: String },
    Unbind,
    Evaluate,
}

#[derive(serde::Deserialize, schemars::JsonSchema)]
struct RenderSequence {
    camera: crate::render::Camera,
    start: i32,
    end: i32,
    #[serde(default = "one_frame")]
    step: u32,
}
impl RenderSequence {
    fn count(&self) -> Result<i64, String> {
        if self.end < self.start || self.step == 0 {
            return Err("expected start <= end and positive step".into());
        }
        Ok((i64::from(self.end) - i64::from(self.start)) / i64::from(self.step) + 1)
    }
}
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct RenderFile {
    camera: crate::render::Camera,
    /// Destination image file on the server.
    path: std::path::PathBuf,
}
#[derive(serde::Deserialize, schemars::JsonSchema)]
struct RenderMp4 {
    #[serde(flatten)]
    sequence: RenderSequence,
    /// Destination MP4 file on the server. Existing files are preserved.
    path: std::path::PathBuf,
    /// Playback frames per second as a number or an exact numerator/denominator pair.
    fps: FrameRate,
}
#[derive(serde::Deserialize, serde::Serialize, schemars::JsonSchema)]
#[serde(untagged, deny_unknown_fields)]
enum FrameRate {
    Number(f64),
    Fraction { numerator: i32, denominator: i32 },
}

impl FrameRate {
    fn ffmpeg_argument(&self) -> Result<String, String> {
        match *self {
            Self::Number(fps) if fps.is_finite() && fps > 0. => Ok(fps.to_string()),
            Self::Fraction {
                numerator,
                denominator,
            } if numerator > 0 && denominator > 0 => Ok(format!("{numerator}/{denominator}")),
            _ => Err("fps and all fraction components must be positive".into()),
        }
    }
}

fn one_frame() -> u32 {
    1
}

#[tool_router]
impl Server {
    fn frame(&self, camera: crate::render::Camera) -> Result<crate::render::Frame, String> {
        let scene = self.scene.lock().map_err(|_| "scene unavailable")?;
        let mut trees = self.trees.lock().map_err(|_| "node trees unavailable")?;
        crate::render::emission(&scene, &mut trees, camera)
    }
    #[tool(
        description = "Export an animated camera frame range as an H.264 MP4 file on the server using FFmpeg. Uses yuv420p for even dimensions and yuv444p for odd dimensions."
    )]
    fn render_mp4(&self, Parameters(args): Parameters<RenderMp4>) -> Result<String, String> {
        use std::{
            io::Write,
            process::{Command, Stdio},
        };
        let seq = args.sequence;
        let count = seq.count()?;
        let fps = args.fps.ffmpeg_argument()?;
        let dest = std::path::absolute(args.path).map_err(|e| e.to_string())?;
        if dest.exists() {
            return Err("destination already exists".into());
        }
        let temp =
            tempfile::NamedTempFile::new_in(dest.parent().ok_or("missing output directory")?)
                .map_err(|e| e.to_string())?;
        let pixel_format =
            if seq.camera.width.is_multiple_of(2) && seq.camera.height.is_multiple_of(2) {
                "yuv420p"
            } else {
                "yuv444p"
            };
        let scene = self.scene.lock().map_err(|_| "scene unavailable")?;
        let mut trees = self.trees.lock().map_err(|_| "node trees unavailable")?;
        if !seq
            .camera
            .pixel_aspect
            .iter()
            .all(|v| v.is_finite() && *v > 0.)
        {
            return Err("pixel aspect components must be positive and finite".into());
        }
        let (w, h) = crate::render::sample_aspect_ratio(seq.camera.pixel_aspect);
        let sar = format!("setsar={w}/{h}:max=65535");
        let mut child = Command::new(ffmpeg())
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "image2pipe",
                "-framerate",
                &fps,
                "-c:v",
                "png",
                "-i",
                "pipe:0",
                "-an",
                "-vf",
                &sar,
                "-c:v",
                "libx264",
                "-pix_fmt",
                pixel_format,
                "-movflags",
                "+faststart",
                "-f",
                "mp4",
            ])
            .arg(temp.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .map_err(|e| format!("starting ffmpeg: {e}"))?;
        let written = (|| {
            let mut input = child.stdin.take().ok_or("missing encoder input")?;
            for frame in (seq.start..=seq.end).step_by(seq.step as usize) {
                let png = crate::render::emission(&scene, &mut trees, seq.camera.at_frame(frame))?
                    .png()
                    .map_err(|e| e.to_string())?;
                input.write_all(&png).map_err(|e| e.to_string())?;
            }
            Ok::<(), String>(())
        })();
        let status = child.wait().map_err(|e| e.to_string())?;
        written?;
        if !status.success() {
            return Err(format!("ffmpeg exited with {status}"));
        }
        temp.persist_noclobber(&dest).map_err(|e| e.to_string())?;
        Ok(serde_json::json!({"path":dest,"frames":count,"fps":args.fps}).to_string())
    }
    #[tool(
        description = "Render an inclusive ascending integer frame range, returning one PNG image per sampled frame in chronological order. Step defaults to 1. Camera animation is evaluated at each sampled frame."
    )]
    fn render_png_sequence(
        &self,
        Parameters(args): Parameters<RenderSequence>,
    ) -> Result<CallToolResult, String> {
        let count = args.count()?;
        let pixels = args.camera.width.saturating_mul(args.camera.height);
        // Bound a single in-memory MCP reply. Longer sequences can be requested in ranges.
        if count > 1024 || pixels.saturating_mul(count as usize) > 4_000_000 {
            return Err("sequence exceeds reply capacity; request a shorter frame range".into());
        }
        let scene = self.scene.lock().map_err(|_| "scene unavailable")?;
        let mut trees = self.trees.lock().map_err(|_| "node trees unavailable")?;
        let mut images = Vec::with_capacity(count as usize);
        for frame in (args.start..=args.end).step_by(args.step as usize) {
            let image = crate::render::emission(&scene, &mut trees, args.camera.at_frame(frame))?
                .png()
                .map_err(|e| e.to_string())?;
            images.push(ContentBlock::image(
                BASE64_STANDARD.encode(image),
                "image/png",
            ));
        }
        Ok(CallToolResult::success(images))
    }
    #[tool(
        description = "Save an 8-bit sRGB PNG to a new file on the server. Returns its path without sending image bytes."
    )]
    fn render_png_file(&self, Parameters(args): Parameters<RenderFile>) -> Result<String, String> {
        self.write_image(args, true)
    }
    #[tool(
        description = "Export the rendered frame to a new OpenEXR file with scene-linear 32-bit floating-point RGBA and premultiplied alpha."
    )]
    fn render_exr(&self, Parameters(args): Parameters<RenderFile>) -> Result<String, String> {
        self.write_image(args, false)
    }
    fn write_image(&self, args: RenderFile, png: bool) -> Result<String, String> {
        let path = std::path::absolute(args.path).map_err(|e| e.to_string())?;
        let mut output =
            tempfile::NamedTempFile::new_in(path.parent().ok_or("missing output directory")?)
                .map_err(|e| e.to_string())?;
        let frame = self.frame(args.camera)?;
        if png {
            use std::io::Write;
            output
                .write_all(&frame.png().map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        } else {
            frame.write_exr(output.as_file_mut())?;
        }
        output.persist_noclobber(&path).map_err(|e| e.to_string())?;
        Ok(serde_json::json!({"path":path}).to_string())
    }
    #[tool(
        description = "Render emissive and sun-lit Lambertian planar polygons as an 8-bit sRGB PNG image. Uses the same camera as render_emission and clips channels to the display range."
    )]
    fn render_png(
        &self,
        Parameters(camera): Parameters<crate::render::Camera>,
    ) -> Result<CallToolResult, String> {
        let bytes = self.frame(camera)?.png().map_err(|e| e.to_string())?;
        Ok(CallToolResult::success(vec![ContentBlock::image(
            BASE64_STANDARD.encode(bytes),
            "image/png",
        )]))
    }
    #[tool(
        description = "Render emissive and sun-lit Lambertian planar polygons with an rotatable orthographic or perspective camera. Returns row-major scene-linear RGB pixels, top row first."
    )]
    fn render_emission(
        &self,
        Parameters(camera): Parameters<crate::render::Camera>,
    ) -> Result<String, String> {
        serde_json::to_string(&self.frame(camera)?).map_err(|e| e.to_string())
    }
    #[tool(
        description = "Bind a Material Output node to an entire mesh object, unbind it, or evaluate its current Surface."
    )]
    fn object_material(
        &self,
        Parameters(args): Parameters<MaterialRequest>,
    ) -> Result<String, String> {
        let mut scene = self.scene.lock().map_err(|_| "scene unavailable")?;
        let mesh = scene.get_mut(&args.object).ok_or("unknown object")?;
        let evaluate = |binding: &crate::MaterialBinding| {
            self.trees
                .lock()
                .map_err(|_| "node trees unavailable")?
                .execute(crate::nodes::Command::Evaluate {
                    name: binding.tree.clone(),
                    node: binding.node.clone(),
                    output: Some(crate::nodes::Output::Surface),
                })
        };
        match args.command {
            MaterialCommand::Bind { tree, node } => {
                let binding = crate::MaterialBinding { tree, node };
                evaluate(&binding)?;
                mesh.material = Some(binding);
            }
            MaterialCommand::Unbind => mesh.material = None,
            MaterialCommand::Evaluate => {
                return match &mesh.material {
                    Some(binding) => evaluate(binding).map(|v| v.to_string()),
                    None => Ok("null".into()),
                };
            }
        }
        Ok(serde_json::json!({"object":args.object,"material":mesh.material}).to_string())
    }
    #[tool(
        description = "Evaluate a mesh node and create a named scene object from its current output."
    )]
    fn bake_mesh(&self, Parameters(args): Parameters<BakeMesh>) -> Result<String, String> {
        let frame = args.frame.unwrap_or(1.);
        let mut scene = self.scene.lock().map_err(|_| "scene unavailable")?;
        let source = args
            .source_object
            .as_ref()
            .map(|name| {
                scene
                    .get(name)
                    .ok_or("unknown source object")?
                    .at_frame(frame, false)
            })
            .transpose()?;
        let trees = self.trees.lock().map_err(|_| "node trees unavailable")?;
        let output = trees.get(&args.tree)?.evaluate_mesh_value(
            &args.node,
            source.as_deref(),
            frame,
            args.fps.unwrap_or(24.),
        )?;
        let mut endpoints = Vec::with_capacity(args.edge_indices.len());
        for index in args.edge_indices {
            endpoints.push(
                output["edges"]
                    .get(index)
                    .ok_or_else(|| format!("unknown node output edge {index}"))?
                    .clone(),
            );
        }
        let mesh = crate::nodes::mesh_output(output)?;
        let mut result = crate::insert(&mut scene, args.object, mesh)?;
        if !endpoints.is_empty() {
            result["edge_endpoints"] = serde_json::Value::Array(endpoints);
        }
        Ok(result.to_string())
    }
    #[tool(
        description = "Store, inspect or evaluate a named Geometry Nodes or Shader Nodes graph. Put replaces the whole graph atomically."
    )]
    fn node_tree(
        &self,
        Parameters(args): Parameters<crate::nodes::Arguments>,
    ) -> Result<String, String> {
        if let crate::nodes::Command::RenameNode { name, id, new_id } = &args.command {
            // Match the scene-then-trees lock order used by rendering and material evaluation.
            let mut scene = self.scene.lock().map_err(|_| "scene unavailable")?;
            let mut trees = self.trees.lock().map_err(|_| "node trees unavailable")?;
            let bindings: Vec<_> = scene
                .values_mut()
                .filter_map(|mesh| mesh.material.as_mut())
                .filter(|binding| binding.tree == *name && binding.node == *id)
                .collect();
            let new_id = new_id.clone();
            let result = trees.execute(args.command)?;
            for binding in bindings {
                binding.node.clone_from(&new_id);
            }
            return Ok(result.to_string());
        }
        let mut trees = self.trees.lock().map_err(|_| "node trees unavailable")?;
        trees.execute(args.command).map(|value| value.to_string())
    }
    #[tool(
        description = "Edit or query the current session's mesh scene. Coordinates are XYZ. Mesh polygon indices start at zero. obj returns Wavefront OBJ text."
    )]
    fn scene_command(&self, Parameters(args): Parameters<Arguments>) -> Result<String, String> {
        let mut scene = self.scene.lock().map_err(|_| "scene unavailable")?;
        let value = execute(&mut scene, args.command)?;
        Ok(match value {
            serde_json::Value::String(s) => s,
            other => other.to_string(),
        })
    }
}

#[tool_handler]
impl ServerHandler for Server {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }
}

#[tokio::main(flavor = "current_thread")]
pub async fn serve() -> io::Result<()> {
    let server = Server::default();
    let running = server
        .serve(rmcp::transport::stdio())
        .await
        .map_err(io::Error::other)?;
    running.waiting().await.map_err(io::Error::other)?;
    Ok(())
}

// GUI-launched MCP hosts on macOS often omit Homebrew from PATH.
fn ffmpeg() -> std::path::PathBuf {
    let name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    let paths = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&paths)
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .chain(["/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"].map(Into::into))
        .find(|p| p.is_file())
        .unwrap_or_else(|| name.into())
}

pub fn schema() -> serde_json::Value {
    serde_json::json!({"tools":Server::tool_router().list_all()})
}

#[derive(serde::Deserialize)]
#[serde(
    tag = "name",
    content = "arguments",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Step {
    SceneCommand(Arguments),
    NodeTree(crate::nodes::Arguments),
    ObjectMaterial(MaterialRequest),
    BakeMesh(BakeMesh),
    RenderPngFile(RenderFile),
    RenderExr(RenderFile),
    RenderMp4(RenderMp4),
    RenderEmission(crate::render::Camera),
    RenderPng(crate::render::Camera),
    RenderPngSequence(RenderSequence),
}
pub fn run_job(reader: impl io::Read) -> Result<(), String> {
    use serde_json::{Value, json};
    let steps: Vec<Step> =
        serde_json::from_reader(io::BufReader::new(reader)).map_err(|e| e.to_string())?;
    let server = Server::default();
    for (i, step) in steps.into_iter().enumerate() {
        let call = || -> Result<Value, String> {
            let text = match step {
                Step::SceneCommand(a) => {
                    return execute(
                        &mut *server.scene.lock().map_err(|_| "scene unavailable")?,
                        a.command,
                    );
                }
                Step::NodeTree(a) => server.node_tree(Parameters(a)),
                Step::ObjectMaterial(a) => server.object_material(Parameters(a)),
                Step::BakeMesh(a) => server.bake_mesh(Parameters(a)),
                Step::RenderPngFile(a) => server.render_png_file(Parameters(a)),
                Step::RenderExr(a) => server.render_exr(Parameters(a)),
                Step::RenderMp4(a) => server.render_mp4(Parameters(a)),
                Step::RenderEmission(a) => server.render_emission(Parameters(a)),
                Step::RenderPng(a) => return Ok(json!(server.render_png(Parameters(a))?.content)),
                Step::RenderPngSequence(a) => {
                    return Ok(json!(server.render_png_sequence(Parameters(a))?.content));
                }
            }?;
            Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
        };
        let result = call().map_err(|e| format!("step {}: {e}", i + 1))?;
        println!("{}", json!({"step":i+1,"ok":true,"result":result}));
    }
    Ok(())
}
