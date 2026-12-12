# Headless Blender 0.2.0

[项目主页](https://bennix.github.io/headlessBlender/) · [macOS Apple Silicon 应用](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/headless-blender-macos-arm64.dmg) · [911 模型和渲染图](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/911-model-and-renders.zip) · [示例目录](examples/)

用 AI 客户端通过 MCP 在本地创建三维网格、编辑节点、渲染图片和动画。引擎使用 Rust 编写，无需运行 GUI、Python 或 Blender。独立项目，与 Blender Foundation 无隶属关系。仅覆盖部分 Blender 功能，详见[兼容范围](#兼容范围)。

![通过 MCP 构建的 911 模型，使用 Rust 摄影棚模式渲染](docs/img/front.webp)

## 快速接入 Codex

macOS / Linux 系统需安装当前稳定版 Rust 和 Codex CLI。以下命令在本地编译，并注册一个 stdio MCP 服务。注册后请保留可执行文件，重新打开 Codex 会话，用 `/mcp` 检查工具。

```sh
git clone https://github.com/bennix/headlessBlender.git
cd headlessBlender
cargo build --release --locked
codex mcp add headless_blender -- "$PWD/target/release/headless-blender" --mcp
codex mcp get headless_blender
```

Apple Silicon Mac 用户请下载[已签名并通过 Apple 公证的 DMG](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/headless-blender-macos-arm64.dmg)。打开磁盘映像，把 headless-blender、examples 和 README.md 一起复制到本机的可写目录。推出磁盘映像，在终端进入复制后的目录，再执行下面的命令。请保留这个目录，Codex 会按绝对路径启动程序。 旧版 tar.gz 未公证。

```sh
./headless-blender --version
codex mcp add headless_blender -- "$PWD/headless-blender" --mcp
```

试试以下提示词。

> 用 headless_blender 的 scene_command 创建一个边长 2 的立方体 Box。用 render_png_file 从 [3,-5,3.2] 拍摄，rotation_euler 为 [1.069,0,0.5404]，span 为 5。在 camera.studio.materials 里为 Box 设置 color [0.8,0.08,0.025]，将 800 × 600 的 PNG 写入当前工作目录的新文件，并告诉我绝对路径。

## 跑通真实 MCP 示例

[示例客户端](examples/mcp.mjs) 只需 Node.js 20+，无需安装 npm 包。它启动本地服务，完成 initialize 和 notifications/initialized，通过 tools/list 获取工具，再按顺序执行 tools/call。每次运行会启动独立会话。先用上面的命令编译，再从仓库根目录运行。预编译包用户将 HB 换成 "$PWD/headless-blender"。

```sh
export HB="$PWD/target/release/headless-blender"
node examples/mcp.mjs examples/cube.json output/cube
node examples/mcp.mjs examples/chair.json output/chair
node examples/mcp.mjs examples/vase.json output/vase
node examples/mcp.mjs examples/icosphere.json output/icosphere
node examples/mcp.mjs examples/gem.json output/gem
node examples/911.mjs output/911
```

| 调用案例 | MCP 工具 | 输出 |
| --- | --- | --- |
| [立方体](examples/cube.json) | scene_command、render_png_file | PNG、OBJ、带材质的 .blend |
| [椅子](examples/chair.json) | scene_command | 10 个独立对象的压缩 .blend |
| [花瓶](examples/vase.json) | scene_command | 包含 Glaze、Lightmap 两层 UV 的 .blend |
| [几何节点球体](examples/icosphere.json) | node_tree、bake_mesh、scene_command | 节点生成并烘焙的球体 |
| [镜头动画](examples/gem.json) | object_material、render_exr、render_mp4 等 | PNG、OBJ、EXR、2 秒 H.264 视频 |
| [911](examples/911.mjs) | scene_command、render_png_file | .blend、OBJ、多视角 PNG |

所有输出请使用未占用的文件名。重跑时换一个输出目录。视频导出需要支持 libx264 的 FFmpeg。Rust 本体不依赖 Node.js，可使用 `headless-blender --run` 直接执行相同的工具调用数组。

## 安装与运行

将 DMG 中的文件复制到本机后可直接运行 `./headless-blender --help`。以下命令从复制后的目录运行，使用新目录存放输出。

```sh
app="$PWD/headless-blender"
job="$PWD/examples/gem.json"
work=$(mktemp -d)
(cd "$work" && "$app" --run "$job")
echo "$work"
```

从源码安装可用 `cargo install --locked --path . --root "$HOME/.local"`。将 ~/.local/bin 加入 PATH。

## 其他 AI 客户端

[下载配置示例](examples/mcp-config.json)。使用 stdio 传输。将 command 改为本机可执行文件的绝对路径。服务按客户端请求启动，无需监听端口。

```json
{"mcpServers":{"headless_blender":{"command":"/absolute/path/headless-blender","args":["--mcp"]}}}
```

同一 MCP 进程共享网格和节点树。进程结束后内存场景释放。使用绝对路径读写文件，服务继承调用者的本地文件权限，仅向可信客户端开放。长时间运行的客户端更新程序后需重新连接服务。

在 MCP 客户端调用 `scene_command` 时可传入以下 arguments。使用同一个空会话依次执行以下两个调用。

```json
{"command":{"op":"cube","name":"Box","size":2}}
```

随后调用 render_png_file 写入一张预览图。输出目录需要存在。

```json
{"path":"/tmp/box-preview.png","camera":{"width":640,"height":360,"position":[3,-5,3.2],"rotation_euler":[1.069,0,0.5404],"span":5,"background":[0.05,0.08,0.12],"studio":{"materials":{"Box":{"color":[0.8,0.08,0.025]}}}}}
```

## 接口

- `headless-blender --schema` 输出工具名、说明和 JSON Schema。也可使用 MCP tools/list。
- `--run examples/gem.json` 或 `--run -` 接受由 name 和 arguments 组成的 MCP 调用数组。先解析整个任务，再顺序执行，逐行输出 JSON。步骤失败返回非零退出码，已成功写入的文件保留。相对路径以进程工作目录为准。
- 无参数时从标准输入逐行读取原始场景命令，例如 `{"op":"cube","name":"Box","size":2}`。每行独立返回 ok，请检查错误字段。
- scene_command 管理网格、编辑、雕刻、修改器和文件。node_tree 编辑节点，bake_mesh 生成对象，object_material 绑定材质。
- render_png 和 render_png_sequence 返回图像内容。render_emission 返回线性像素。render_png_file、render_exr、render_mp4 写入新文件。示例使用两帧镜头关键帧，24 fps，帧范围 1 到 48，包含两端。

## 兼容范围

接口定义包含 77 个场景命令、41 种节点、11 种修改器。仅支持其中部分 Blender 参数及行为。修改器包括 Weld、Geometry Nodes、Build、Subdivision Surface、Mirror、Array、Triangulate、Displace、Cast、Simple Deform 和 Smooth。

CYCLES 和 BLENDER_EEVEE 共用 Rust 简化渲染后端，尚未实现两套完整引擎。点线面编辑、雕刻、材质、动画和 OBJ 属性也只覆盖部分功能。

修改已有工程时，export_blend_positions 默认要求拓扑匹配。update_topology 开启后，支持部分 Blender 5 非空数组域扩缩，存在形态键、变形权重或选择历史等情况时拒绝扩缩。uv_maps 可指定现有 UV 层的面角坐标。未指定属性按槽位保留或补零，不能保证拓扑变化后的语义对应。请保留源文件。

## Blender 文件与实例

`scene_command` 的 `export_blend` 使用随应用打包的 Blender 5.1 初始场景结构，在 Rust 中写出指定帧的世界坐标网格。无需用户提供模板。支持多个对象、点、松散边、面、命名 UV 层、可选的 Principled BSDF 材质和 Zstd 压缩。默认帧为 0。原始修改器、对象层级、摄影机、灯光、动画曲线和任意自定义节点树不会随新建文件保存。需要保留已有项目的其余数据时使用模板写回。inspect_blend 能列出更多数据块类型，列出名称不代表支持编辑。

在新目录中运行下列命令生成示例。每次运行请使用空的输出目录。

```sh
headless-blender --run /absolute/path/examples/chair.json
headless-blender --run /absolute/path/examples/vase.json
headless-blender --run /absolute/path/examples/icosphere.json
```

导入 Blender 4.2 或 5.1 网格时会尝试读取面角 Float2 UV 数组。新场景导出会保留拓扑仍匹配的 UV，可用 uv_maps 按对象名和层名覆盖。OBJ 使用第一层。多层数据的全部 Blender 编辑状态未保存。

## 911 摄影棚示例

示例是独立 Node.js MCP 客户端，无第三方 npm 包。Rust 应用本身无需 Node.js。客户端构造参数化几何，经 stdio 提交网格、执行文件导出和渲染。模型以 964 双门版外形为参考，尺寸单位为米，车头朝向 -X。面板并非封闭实体。未按原厂工程图测量，内饰、机件和徽标为简化表现。

```sh
HB="$PWD/headless-blender" WIDTH=2560 SS=2 AO=16 VIEWS=front,nose node examples/911.mjs ./studio
HB="$PWD/headless-blender" PREVIEW=1 WIDTH=1840 SS=2 AO=12 VIEWS=rear,side,wheel node examples/911.mjs ./studio
```

camera.studio 启用 CPU 光线追踪，替代场景光源、世界和材质节点。materials 以物件名为键，color 为线性 RGB，metal、gloss、transmission 在 0 到 1 之间，smooth 启用角度加权顶点法线，emission 为自发光强度。摄影棚模式使用程序化环境、一次镜面反射、薄片透射和环境遮蔽。width × height × samples_per_axis² 最多 16,777,216。传给 export_blend 的 materials 会转换成 Blender 5.1 的 Principled 材质。摄影棚环境和视角只存在于渲染请求，Blender 中打开的默认视图与成图不同。
