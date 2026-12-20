# Headless Blender 0.2.0

**简体中文** · [English](README.en.md) · [项目主页](https://bennix.github.io/headlessBlender/) · [用自然语言驱动](https://bennix.github.io/headlessBlender/#prompts) · [下载应用](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/headless-blender-macos-arm64.dmg) · [911 模型及渲染图](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/911-model-and-renders.zip)

**独立的 Rust 三维引擎，运行时无需安装或启动 Blender，也无需 Python、图形界面或 Blender 插件。** 你在 Codex 里描述需求，Codex 选择 MCP 工具并传入参数，本机程序完成建模、渲染和文件写入。程序也可以脱离 Codex 运行 JSON 任务。项目与 Blender Foundation 无隶属关系，功能和文件兼容性见[兼容范围](#兼容范围)。

[用红色和银灰色 911 练习连续对话](#911-mcp)

![通过 MCP 构建的 911 模型](docs/img/front.webp)

## 连接 Codex

已经能在 Codex 中看到已启用的 `headless_blender`？直接跳到[用自然语言驱动](#用自然语言驱动)。每台电脑只需配置一次。

### 1. 准备本机程序

- **Apple Silicon Mac** — 下载[已签名、经 Apple 公证的 DMG](https://github.com/bennix/headlessBlender/releases/download/v0.2.0/headless-blender-macos-arm64.dmg)。把程序、examples 和 README.md 复制到固定的可写目录，推出磁盘映像，在终端进入复制后的目录。旧版 tar.gz 未公证。
- **从源码编译** — 在 macOS 或 Linux 上安装稳定版 Rust，然后运行下面的命令。配置时使用生成的 `target/release/headless-blender` 绝对路径。不要在注册后移动或删除程序。

```sh
git clone https://github.com/bennix/headlessBlender.git
cd headlessBlender
cargo build --release --locked
```

### 2. 任选一种注册方式

**Codex 桌面端** — 打开设置中的 MCP 服务器，添加本地 stdio 服务。名称填 `headless_blender`，命令填可执行文件的绝对路径，参数单独填 `--mcp`。也可将以下内容合并到 `~/.codex/config.toml`。替换示例路径。已有同名配置时修改原条目。

```toml
[mcp_servers.headless_blender]
command = "/absolute/path/to/headless-blender"
args = ["--mcp"]
```

**Codex CLI** — 如果使用 DMG，在复制后的目录中执行以下命令。源码用户将第一行中的 `$PWD/headless-blender` 换成 `$PWD/target/release/headless-blender`。

```sh
codex mcp add headless_blender -- "$PWD/headless-blender" --mcp
codex mcp get headless_blender
```

### 3. 确认连接

重新打开 Codex 会话，在桌面端设置中确认服务已启用，或在 Codex CLI 中输入 `/mcp` 查看工具。Codex 会通过标准输入输出自动启动本机进程，无需手动运行服务或开放端口。

若看不到工具，核对路径、可执行权限和 `--mcp` 参数，试运行 `"/absolute/path/to/headless-blender" --version`。更换程序后重新连接，必要时重启 Codex。

## 用自然语言驱动

在新对话里逐条发送下面的提示词。每一步完成后再发下一条，保持同一个 MCP 会话。日常使用只需描述对象、希望的效果和输出位置，无需编写代码或安装 Node.js。

1. 用 headless_blender 做一个红色立方体，放在浅色地面上。从斜上方渲染一张 800 × 600 的 PNG，保存到当前项目的新目录，并展示给我。

2. 保留这个立方体，把表面换成蓝色金属。把镜头移到另一侧，另存一张图，和上一张并排展示。

3. 把这个蓝色立方体导出为带材质的 .blend 和一个 OBJ。检查两个文件是否生成，再把完整路径发给我。

![立方体示例的实际渲染](docs/img/cube.webp)

**如何确认真的执行了？** 查看 Codex 的工具调用记录。创建和导出会用到 `scene_command`，图片写入用 `render_png_file`。让 Codex 展示实际图片和文件路径。如果连接已断开，先让它重新导入上次保存的模型。MCP 进程退出会清空内存中的场景。

**试试另一个任务。** 在仓库目录里对 Codex 说“读取 examples/chair.json，在一个空的 headless_blender 会话里按顺序调用里面的工具，把椅子导出到当前项目的新目录，再检查 .blend 里是否有 10 个对象。”

## 911 MCP

**让 Codex 驱动 911** · [在官网复制提示词](https://bennix.github.io/headlessBlender/#car-prompts)

在 Codex 中打开最新版仓库，在同一对话里逐条发送。这个示例用 Node.js 20+ 运行仓库内的 MCP 客户端。请先完成上面的连接步骤。

1. **红色车漆 · 4K** — 用 headless_blender 和仓库里的 examples/911.mjs 创建一辆红色保时捷 911。保留金属轮毂和玻璃，用摄影棚模式渲染前侧视角，输出 3840 × 2160 PNG。保存到新目录并展示图片。

2. **银灰色 · 低机位** — 保持同一款车和轮毂，把车漆换成银灰色金属漆。降低镜头，从左前方再拍一张 4K 图，另存到新目录，和红色版本对比。

3. **导出并检查** — 把银灰色版本导出为带材质的 .blend 和 OBJ。如果已导出就复用文件。用 inspect_blend 核对对象和材质数量，确认 OBJ 包含顶点和面，给我文件路径。

| 红色 · 前侧视角 | 银灰色 · 低机位 |
| --- | --- |
| ![红色 · 前侧视角](docs/img/911-red.webp) | ![银灰色 · 低机位](docs/img/911-silver.webp) |

也可以从仓库根目录直接复现。使用 main 分支的最新 [911 客户端](examples/911.mjs)，旧版 DMG 内的脚本没有换色和独立高度参数。下方以源码构建的程序为例，使用 DMG 时请把 HB 换成复制后的程序绝对路径。

```sh
export HB="$PWD/target/release/headless-blender"
WIDTH=3840 HEIGHT=2160 SS=1 AO=8 PAINT=red VIEWS=front PREVIEW=1 node examples/911.mjs output/red
WIDTH=3840 HEIGHT=2160 SS=1 AO=8 PAINT=silver VIEWS=low node examples/911.mjs output/silver
```

第一条渲染命令只生成红色预览。第二条生成银色预览、911.blend 和 911.obj。每次运行会通过 MCP 重建同一套几何体。4K 使用 SS=1 以满足采样上限。网页图片为缩小的预览。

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

[MITNC-1.0](LICENSE) · [Independent work by bennix only / 仅限 bennix 可独立授权的原创内容](LICENSING.md)
