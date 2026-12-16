import { execFileSync } from 'node:child_process'
import { join } from 'node:path'
import { homedir } from 'node:os'
import { readFileSync, writeFileSync } from 'node:fs'
import { gzipSync } from 'node:zlib'
import { programs, sourcePath } from './programs.mjs'

const root = join(import.meta.dirname, '../..')
const target = 'wasm32-unknown-unknown'
const flags = [
  process.env.CARGO_ENCODED_RUSTFLAGS,
  '--remap-path-prefix=' + homedir() + '=/home',
  '--remap-path-prefix=' + root + '=/eidos',
  '-Cstrip=symbols',
]
  .filter(Boolean)
  .join('\x1f')
const cargo = (...args) =>
  execFileSync('cargo', args, {
    cwd: root,
    encoding: 'utf8',
    env: { ...process.env, CARGO_ENCODED_RUSTFLAGS: flags },
  })
const artifacts = JSON.parse(
  cargo('metadata', '--no-deps', '--format-version', '1', '--locked'),
).target_directory
cargo(
  'rustc',
  '--locked',
  '--lib',
  '--target',
  target,
  '--release',
  '--crate-type',
  'cdylib',
  '--',
  '-C',
  'link-arg=-zstack-size=16777216',
  '-C',
  'link-arg=--max-memory=268435456',
)
const wasm = readFileSync(join(artifacts, target, 'release/eidosc.wasm'))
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
writeFileSync(join(root, 'website/data/interpreter.wasm.gz'), gzipSync(wasm, { level: 9 }))
