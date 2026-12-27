import { join } from 'node:path'
import { readFileSync, writeFileSync } from 'node:fs'
import { gzipSync, gunzipSync } from 'node:zlib'
import { programs, sourcePath } from './programs.mjs'

const root = join(import.meta.dirname, '../..')
const bundle = join(root, 'website/data/interpreter.wasm.gz')
const manifest = join(root, 'website/data/interpreter.json')
const [path, version] = process.argv.slice(2)
if (path && !/^\d+\.\d+\.\d+$/.test(version || '')) throw Error('Expected a .wasm file and its version')
const wasm = path ? readFileSync(path) : gunzipSync(readFileSync(bundle))
const module = new WebAssembly.Module(wasm)
if (WebAssembly.Module.imports(module).length) throw Error('The playground must not import host functions')
for (const { file } of programs) {
  const code = readFileSync(join(root, sourcePath(file)))
  const api = new WebAssembly.Instance(module).exports
  const ptr = api.input_bytes(code.length)
  new Uint8Array(api.memory.buffer, ptr, code.length).set(code)
  const size = api.evaluate(0)
  const result = JSON.parse(Buffer.from(api.memory.buffer, api.output_bytes(), size).toString())
  if (!result.ok) throw Error(file + ': ' + result.text)
}
if (path) {
  writeFileSync(bundle, gzipSync(wasm, { level: 9 }))
  writeFileSync(manifest, JSON.stringify({ version }) + '\n')
}
