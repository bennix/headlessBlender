// Run the same tool-call array as --run through an actual MCP stdio session.
// Node.js 20+ with no npm dependencies. Run only trusted local jobs.
import { spawn } from 'node:child_process'
import { readFile, mkdir } from 'node:fs/promises'
import { resolve } from 'node:path'
import { createInterface } from 'node:readline'

const [, , job, output] = process.argv
if (!job || !output) throw Error('Usage: node examples/mcp.mjs JOB.json OUTPUT_DIRECTORY')
const steps = JSON.parse(await readFile(job, 'utf8'))
if (!Array.isArray(steps)) throw Error('Expected an array of tool calls')
await mkdir(output, { recursive: true })
const server = spawn(process.env.HB ? resolve(process.env.HB) : 'headless-blender', ['--mcp'], {
  cwd: output,
  stdio: ['pipe', 'pipe', 'inherit']
})
server.on('error', error => {
  console.error('Set HB to the path of the headless-blender executable.', error.message)
  process.exitCode = 1
})
const replies = createInterface({ input: server.stdout })[Symbol.asyncIterator]()
let id = 0
function send(message) {
  server.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...message }) + '\n')
}
async function rpc(method, params) {
  send({ id: ++id, method, params })
  for (;;) {
    const line = await replies.next()
    if (line.done) throw Error('MCP server closed before replying to ' + method)
    const reply = JSON.parse(line.value)
    if (reply.id === undefined) continue
    if (reply.id !== id) throw Error('Unexpected response ID')
    if (reply.error) throw Error(reply.error.message)
    return reply.result
  }
}
try {
  const init = await rpc('initialize', {
    protocolVersion: '2025-11-25', capabilities: {},
    clientInfo: { name: 'headless-blender-examples', version: '1.0' }
  })
  send({ method: 'notifications/initialized' })
  const { tools } = await rpc('tools/list', {})
  console.error('MCP', init.protocolVersion, '·', tools.map(tool => tool.name).join(', '))
  for (const step of steps) {
    const result = await rpc('tools/call', step)
    if (result.isError) throw Error(step.name + ' — ' + result.content[0].text)
    console.log(JSON.stringify({ name: step.name, content: result.content }))
  }
} finally {
  server.stdin.end()
}
