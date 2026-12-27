import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, writeFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { programs, digest, sourcePath } from './programs.mjs'
import runEidosExample from './runner.cjs'

const root = join(import.meta.dirname, '..', '..')
const compiler = process.env.EIDOSC || join(root, 'target/release', process.platform === 'win32' ? 'eidosc.exe' : 'eidosc')
const buildDir = mkdtempSync(join(tmpdir(), 'eidos-site-'))
const exec = (bin, ...args) => execFileSync(bin, args, { cwd: root, encoding: 'utf8' }).trim()

// Only for the five self-contained, single-threaded examples on the site.
// Eidos stores an i64 array capacity in the header's link field. Reserve
// eight bytes even with wasm32 pointers so it cannot overwrite the destructor.
async function compile({ file: name, expanded }) {
  const file = sourcePath(name)
  const ll = join(buildDir, name + '.ll')
  const binary = join(buildDir, name + '.wasm')
  exec(compiler, 'build', file, '--emit', 'llvm', '-o', ll)
  const ir = readFileSync(ll, 'utf8')
  const header = '%header = type { i64, ptr, ptr }'
  if (!ir.includes(header)) throw Error('Review the Eidos runtime header before rebuilding ' + file)
  writeFileSync(ll, ir.replace(header, '%header = type { i64, [2 x ptr], ptr }'))
  exec(
    process.env.CLANG || 'clang',
    '--target=wasm32-unknown-unknown',
    '-Wno-override-module',
    '-Oz',
    '-nostdlib',
    '-Wl,--strip-all,--no-entry,--export=eidos_main,--export=__heap_base,--allow-undefined',
    ll,
    '-o',
    binary,
  )
  const wasm = readFileSync(binary).toString('base64')
  const output = await runEidosExample(wasm)
  if (output !== exec(compiler, 'interpret', file) || output !== exec(compiler, 'run', file, '--standalone'))
    throw Error('Inconsistent output from ' + file)
  console.log(file, output)
  let expansion
  if (expanded) {
    const text = exec(compiler, 'expand', file).replaceAll('\r\n', '\n')
    expansion = text.split('\n\n').find((def) => def.startsWith(expanded + ' ::'))
    if (!expansion) throw Error('Missing expansion for ' + expanded)
  }
  return { sha256: digest(readFileSync(join(root, file), 'utf8')), wasm, output, expansion }
}

try {
  const files = {}
  for (const program of programs) files[program.file] = await compile(program)
  writeFileSync(join(root, 'website/data/programs.json'), JSON.stringify(files, null, 2) + '\n')
} finally {
  rmSync(buildDir, { recursive: true, force: true })
}
