# Headless Blender 0.2.0

**English** · [简体中文](README.md) · [Website](https://bennix.github.io/headlessBlender/en.html) · [Try the prompts](https://bennix.github.io/headlessBlender/en.html#prompts) · [Apple Silicon download](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/headless-blender-macos-arm64.dmg) · [911 model and renders](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/911-model-and-renders.zip)

**A standalone Rust 3D engine. No Blender, Python, GUI or Blender plug-in is required at runtime.** Describe your scene in Codex. Codex selects MCP tools and sends structured requests to a local process that builds geometry, renders frames and writes files. You can also run JSON jobs directly without Codex.

This independent project is unaffiliated with the Blender Foundation. See [compatibility](#compatibility) for the supported subset of Blender features.

[Try the red and silver 911 prompts](#911-mcp)

![911 modeled via MCP and rendered in Rust studio mode](docs/img/front.webp)

## Connect Codex

If Codex already lists `headless_blender` as enabled, go to [Ask Codex](#ask-codex).

### 1. Install the executable

**Apple Silicon Mac** — Download the [signed, Apple-notarized DMG](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/headless-blender-macos-arm64.dmg). Copy the executable, examples and README into a permanent, writable folder, eject the disk image and open a terminal in the new folder. The older tar.gz archive is not notarized.

**Build from source** — Install stable Rust on macOS or Linux, then run the commands below. Keep the binary at its registered path.

```sh
git clone https://github.com/bennix/headlessBlender.git
cd headlessBlender
cargo build --release --locked
```

### 2. Register once using either method

**Codex desktop app** — In Settings, open MCP servers and add a local stdio server named `headless_blender`. Use the absolute path to the executable as the command and `--mcp` as a separate argument. Alternatively, merge the following entry into `~/.codex/config.toml`. Replace the path. If the entry exists, edit it in place.

```toml
[mcp_servers.headless_blender]
command = "/absolute/path/to/headless-blender"
args = ["--mcp"]
```

**Codex CLI** — Run these commands in the folder copied from the DMG. For a source build, use `$PWD/target/release/headless-blender` in the first command.

```sh
codex mcp add headless_blender -- "$PWD/headless-blender" --mcp
codex mcp get headless_blender
```

### 3. Verify the connection

Open a new Codex session. Check the MCP server list in Settings or type `/mcp` in the CLI to see the tools. Codex launches the process over stdio. No manual server startup or listening port is needed.

If tools are missing, check the absolute path, execute permissions and the separate `--mcp` argument. Run `"/absolute/path/to/headless-blender" --version` in your terminal. Reconnect after replacing the binary or restart Codex if needed.

## Ask Codex

Send these prompts one at a time in a fresh conversation. Keep the same MCP session for follow-up edits. You can describe the object, style and destination in plain language without writing code or installing Node.js.

1. Use headless_blender to make a red cube on a light floor. Render an 800 × 600 PNG from above at an angle. Save it in a new folder in this project and show me the image.

2. Keep the cube, change its finish to blue metal and move the camera to the other side. Save a second image and show both side by side.

3. Export the blue cube as a .blend file with its material and as an OBJ. Verify both files and give me their absolute paths.

![Actual MCP output from the cube example](docs/img/cube.webp)

Check Codex’s tool activity for `scene_command` and `render_png_file`. Ask to see the actual images and absolute paths. The in-memory scene lasts for one server process. After reconnecting, import saved geometry before continuing.

**Another task to try** — Open this repository in Codex and ask it to “Read examples/chair.json. Call its tools in order in an empty headless_blender session, export the chair to a fresh project folder and verify that the .blend contains ten objects.”

## 911 MCP

**Direct the 911 shoot** · [Copy the prompts on the website](https://bennix.github.io/headlessBlender/en.html#car-prompts)

Connect Codex, open the latest repository and send these prompts in one chat. This example uses Node.js 20+ to run the included MCP client.

1. **Red paint · 4K** — Use headless_blender and examples/911.mjs to build a red Porsche 911. Keep the metal wheels and glass. Render the front three-quarter view in studio mode at 3840 × 2160. Save the PNG in a new folder and show it to me.

2. **Silver · Low angle** — Keep the same car and wheels. Change the paint to metallic silver and lower the camera for a front-left view. Save a second 4K render in a new folder and compare it with the red version.

3. **Export and verify** — Export the silver version as a .blend with materials and an OBJ. Reuse existing exports if available. Check the object and material counts with inspect_blend, verify that the OBJ contains vertices and faces, and give me the file paths.

| Red · Front three-quarter | Silver · Low angle |
| --- | --- |
| ![Red · Front three-quarter](docs/img/911-red.webp) | ![Silver · Low angle](docs/img/911-silver.webp) |

To reproduce the previews, run these commands from the repository root with the latest [911 client](examples/911.mjs) on main. The older script in the DMG lacks paint and height options. For the DMG executable, set HB to the absolute path of your local copy.

```sh
export HB="$PWD/target/release/headless-blender"
WIDTH=3840 HEIGHT=2160 SS=1 AO=8 PAINT=red VIEWS=front PREVIEW=1 node examples/911.mjs output/red
WIDTH=3840 HEIGHT=2160 SS=1 AO=8 PAINT=silver VIEWS=low node examples/911.mjs output/silver
```

The first render produces only the red preview. The second produces the silver preview, 911.blend and 911.obj. Each run rebuilds the same geometry via MCP. Use SS=1 at 4K to stay within the sample limit. Web images are reduced previews.

## Run an MCP client

The [example client](examples/mcp.mjs) uses Node.js 20+ without npm dependencies. Each run starts a new server, completes the MCP initialization handshake, lists tools and sends each tools/call request in sequence. Run from the repository root after building. For a DMG installation, set HB to "$PWD/headless-blender" in the copied folder.

```sh
export HB="$PWD/target/release/headless-blender"
node examples/mcp.mjs examples/cube.json output/cube
node examples/mcp.mjs examples/chair.json output/chair
node examples/mcp.mjs examples/vase.json output/vase
node examples/mcp.mjs examples/icosphere.json output/icosphere
node examples/mcp.mjs examples/gem.json output/gem
node examples/911.mjs output/911
```

| Example | Tools | Output |
| --- | --- | --- |
| [Cube](examples/cube.json) | scene_command, render_png_file | PNG, OBJ and .blend with a material |
| [Chair](examples/chair.json) | scene_command | 10 independent objects in a compressed .blend |
| [Vase](examples/vase.json) | scene_command | Two UV maps named Glaze and Lightmap |
| [Icosphere](examples/icosphere.json) | node_tree, bake_mesh, scene_command | Mesh baked from a geometry node |
| [Camera animation](examples/gem.json) | object_material, render_exr, render_mp4 and others | OBJ, PNG, EXR and 48 frames of H.264 video at 24 fps |
| [911](examples/911.mjs) | scene_command, render_png_file | .blend, OBJ and multiple PNG views |

Use a fresh output directory for each run. MP4 encoding requires FFmpeg with libx264.

## Direct execution

The Rust executable can run job arrays without Node.js. From the folder copied from the DMG, try the following commands.

```sh
app="$PWD/headless-blender"
job="$PWD/examples/gem.json"
work=$(mktemp -d)
(cd "$work" && "$app" --run "$job")
echo "$work"
```

For a persistent source install, run `cargo install --locked --path . --root "$HOME/.local"` and put ~/.local/bin on PATH.

- `headless-blender --schema` prints tool descriptions and JSON schemas. MCP clients can use tools/list.
- `--run JOB.json` and `--run -` parse a complete array of name and arguments pairs, then run steps in order. Each step produces one JSON line. Execution stops on failure with a nonzero exit code. Earlier files remain. Relative paths resolve against the process working directory.
- With no flags, stdin accepts one raw scene command per line, such as `{"op":"cube","name":"Box","size":2}`. Check each response’s ok field.
- `scene_command` manages mesh editing, sculpting, modifiers and files. `node_tree`, `bake_mesh` and `object_material` handle graphs, geometry and material bindings.
- `render_png` and `render_png_sequence` return image content. `render_emission` returns linear pixels. `render_png_file`, `render_exr` and `render_mp4` write new files.

## Other MCP clients

[Sample JSON configuration](examples/mcp-config.json). Replace the executable path. Use absolute file paths and only trusted clients. The server inherits the launching user’s file permissions.

```json
{"mcpServers":{"headless_blender":{"command":"/absolute/path/headless-blender","args":["--mcp"]}}}
```

In one empty session, first call `scene_command` with these arguments.

```json
{"command":{"op":"cube","name":"Box","size":2}}
```

Then call `render_png_file` with a new path in an existing directory.

```json
{"path":"/tmp/box-preview.png","camera":{"width":640,"height":360,"position":[3,-5,3.2],"rotation_euler":[1.069,0,0.5404],"span":5,"background":[0.05,0.08,0.12],"studio":{"materials":{"Box":{"color":[0.8,0.08,0.025]}}}}}
```

## Compatibility

The schema exposes 10 tools, 77 scene commands, 41 node types and 11 modifiers. Supported modifiers include Weld, Geometry Nodes, Build, Subdivision Surface, Mirror, Array, Triangulate, Displace, Cast, Simple Deform and Smooth. Mesh editing, sculpting, materials, animation, OBJ attributes and Blender parameters have partial coverage. CYCLES and BLENDER_EEVEE share a simplified Rust backend. Full Cycles and EEVEE implementations remain out of scope for this release.

### Blender files

`export_blend` builds a scene using bundled Blender 5.1 structures. It writes evaluated world-space meshes at a chosen frame (default 0), including points, loose edges, faces, named UV layers, optional Principled materials and optional Zstd compression. The new scene omits the original modifier stack, hierarchy, cameras, lights, animation curves and arbitrary custom node trees. `inspect_blend` can list more datablock types than the engine can edit.

Use `export_blend_positions` to preserve the rest of an existing project. The default requires matching topology. With update_topology enabled, some nonempty Blender 5 array domains can change size. Shape keys, deform weights and selection history prevent resizing. Supply uv_maps to update existing corner UV layers. Other attributes retain their slots or grow with zeros. Check their meaning after topology changes. Keep the original file.

Import attempts to read per-corner Float2 UV arrays from Blender 4.2 and 5.1. Export preserves compatible layers and accepts overrides by object and layer name. OBJ uses the first layer. Some Blender UV editing state is lost.

## 911 studio example

The MCP client generates parametric geometry in metres with the nose facing -X. This 964-inspired model uses open panels, approximate dimensions and simplified interior, mechanical parts and badges. Run from the folder copied from the DMG.

```sh
HB="$PWD/headless-blender" WIDTH=2560 SS=2 AO=16 VIEWS=front,nose node examples/911.mjs ./studio
HB="$PWD/headless-blender" PREVIEW=1 WIDTH=1840 SS=2 AO=12 VIEWS=rear,side,wheel node examples/911.mjs ./studio
```

`camera.studio` uses CPU ray tracing with a procedural environment, one mirror bounce, thin-surface transmission and ambient occlusion. It overrides scene lighting, world and shader graphs. Key materials by object name. Color is linear RGB. Metal, gloss and transmission range from 0 to 1. Smooth enables angle-weighted vertex normals. Emission sets light intensity. The limit is 16,777,216 samples for width × height × samples_per_axis². Materials passed to export_blend become Principled materials. The studio environment and camera live in the render request, so Blender’s default view differs from the preview.

[MITNC-1.0](LICENSE) · [Independent work by bennix only / 仅限 bennix 可独立授权的原创内容](LICENSING.md)
