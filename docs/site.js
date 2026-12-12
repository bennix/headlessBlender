const $ = selector => document.querySelector(selector)
const views = [['front','前侧视角'],['nose','车头特写'],['side','正侧视角'],['rear','车尾视角'],['wheel','轮毂特写']]
let index = 0
function turn(step) {
  index = (index + views.length + step) % views.length
  const [file, label] = views[index]
  const image = $('#car')
  image.src = 'img/' + file + '.webp'
  image.alt = '红色 911 ' + label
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
const tabs = document.querySelectorAll('[data-mode]')
for (const button of tabs) button.onclick = () => {
  for (const tab of tabs) tab.setAttribute('aria-pressed', tab === button)
  const json = button.dataset.mode === 'json'
  $('#install').textContent = json ? JSON.stringify(config, null, 2) : command
  $('#hint').textContent = json ? '将 command 换成已安装程序的绝对路径，再合并到客户端配置。' : hint
}
for (const [id,title] of [['chair','多部件椅子'],['vase','双层 UV 花瓶'],['icosphere','节点球体']]) {
  const article = document.createElement('article')
  article.innerHTML = `<img loading="lazy" src="img/${id}.png" alt="${title}的渲染预览">
    <h3>${title}<a href="https://github.com/bennix/headlessBlender/blob/main/examples/${id}.json">JSON ↗</a></h3>
    <div class="run"><code id="${id}">HB=./target/release/headless-blender node examples/mcp.mjs examples/${id}.json output/${id}</code>
    <button class="copy" data-copy="${id}">复制</button></div>`
  $('.cards').append(article)
}
for (const button of document.querySelectorAll('[data-copy]')) button.onclick = async () => {
  const target = document.getElementById(button.dataset.copy)
  try {
    await navigator.clipboard.writeText(target.textContent)
    button.textContent = '已复制'
  } catch {
    const selection = getSelection()
    selection.selectAllChildren(target)
    button.textContent = '请手动复制'
  }
  setTimeout(() => { button.textContent = '复制' }, 2000)
}
