const en = document.documentElement.lang === "en"
const local = (zh, english) => en ? english : zh
const $ = selector => document.querySelector(selector)
const views = en ? [['front','Front'],['nose','Headlights'],['side','Side'],['rear','Rear'],['wheel','Wheels']] : [['front','前侧视角'],['nose','车头特写'],['side','正侧视角'],['rear','车尾视角'],['wheel','轮毂特写']]
let index = 0
function turn(step) {
  index = (index + views.length + step) % views.length
  const [file, label] = views[index]
  const image = $('#car')
  image.src = 'img/' + file + '.webp'
  image.alt = local('红色 911 ', 'Red 911 · ') + label
  $('#view').textContent = label
  $('#number').textContent = '0' + (index + 1) + ' / 05'
  image.classList.remove('swap')
  void image.offsetWidth
  image.classList.add('swap')
}
$('#prev').onclick = () => turn(-1)
$('#next').onclick = () => turn(1)
$('figure').onkeydown = e => {
  if (e.key === 'ArrowLeft') turn(-1)
  if (e.key === 'ArrowRight') turn(1)
}
let startX
$('figure').ontouchstart = e => { startX = e.touches[0].clientX }
$('figure').ontouchend = e => {
  const diff = startX - e.changedTouches[0].clientX
  if (Math.abs(diff) > 45) turn(Math.sign(diff))
}
const command = $('#install').textContent
const hint = $('#hint').textContent
const config = { mcpServers: { headless_blender: {
  command: '/absolute/path/to/headless-blender', args: ['--mcp']
} } }
const modes = {
  mac: [command, hint],
  desktop: [`[mcp_servers.headless_blender]
command = "/absolute/path/to/headless-blender"
args = ["--mcp"]`, local('将路径替换为程序的绝对路径，合并到 ~/.codex/config.toml。已有同名配置时请修改原条目。','Use the absolute executable path in ~/.codex/config.toml. Update an existing entry instead of adding a duplicate.')],
  codex: [`git clone https://github.com/bennix/headlessBlender.git
cd headlessBlender
cargo build --release --locked
codex mcp add headless_blender -- "$PWD/target/release/headless-blender" --mcp
codex mcp get headless_blender`,local('在 macOS 或 Linux 上使用 Rust 和 Codex CLI。','For macOS or Linux with Rust and the Codex CLI.')],
  json: [JSON.stringify(config, null, 2),local('供其他 MCP 客户端使用。将 command 改为程序的绝对路径。','For other MCP clients. Set command to the absolute executable path.')]
}
const tabs = document.querySelectorAll('[data-mode]')
for (const button of tabs) button.onclick = () => {
  for (const tab of tabs) tab.setAttribute('aria-pressed', tab === button)
  const [code, message] = modes[button.dataset.mode]
  $('#install').textContent = code
  $('#hint').textContent = message
}
const titles = local(['多部件椅子','双层 UV 花瓶','节点球体'], ['Chair assembly','Dual UV vase','Icosphere'])
for (const [i,id] of ['chair','vase','icosphere'].entries()) {
  const title = titles[i]
  const article = document.createElement('article')
  article.innerHTML = `<img loading="lazy" src="img/${id}.png" alt="${title}${local('的渲染预览',' preview')}">
    <h3>${title}<a href="https://github.com/bennix/headlessBlender/blob/main/examples/${id}.json">JSON ↗</a></h3>
    <div class="run"><code id="${id}">HB=./target/release/headless-blender node examples/mcp.mjs examples/${id}.json output/${id}</code>
    <button class="copy" data-copy="${id}">${local('复制','Copy')}</button></div>`
  $('.cards').append(article)
}
for (const button of document.querySelectorAll('[data-copy]')) button.onclick = async () => {
  const target = document.getElementById(button.dataset.copy)
  try {
    await navigator.clipboard.writeText(target.textContent)
    button.textContent = local('已复制','Copied')
  } catch {
    const selection = getSelection()
    selection.selectAllChildren(target)
    button.textContent = local('请手动复制','Copy manually')
  }
  setTimeout(() => { button.textContent = local('复制','Copy') }, 2000)
}
