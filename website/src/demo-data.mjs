import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'

const root = join(import.meta.dirname, '../..')
export const demos = ['valley', 'chords']

// Keep the static build independent of the host compiler and linker.
export function snapshot(name, result) {
  if (name === 'valley') {
    return (
      JSON.parse(result)
        .map((rows) => rows.map((row) => row.map((index) => index.toString(18)).join('')).join('\n'))
        .join('\n\n') + '\n'
    )
  }
  if (name === 'chords') {
    const frames = JSON.parse(result.replaceAll('(', '[').replaceAll(')', ']'))
    return (
      frames
        .map((frame) =>
          frame
            .map(([i, to], index) => {
              if (i !== index) throw Error('Expected a line from every point')
              return to
            })
            .join(' '),
        )
        .join('\n') + '\n'
    )
  }
  throw Error('Unknown demo ' + name)
}

function runCompiler(...args) {
  const runtime = process.env.EIDOS_RUNTIME_ROOT || join(root, 'target/eidos-sdk')
  const exe = process.platform === 'win32' ? 'eidosc.exe' : 'eidosc'
  const rebuilt = join(root, 'target/release', exe)
  const bundled = join(runtime, 'bin', exe)
  const compiler = process.env.EIDOSC || [rebuilt, bundled].find(existsSync) || exe
  return execFileSync(compiler, args, {
    cwd: root,
    encoding: 'utf8',
    env: { ...process.env, EIDOS_RUNTIME_ROOT: runtime },
  })
}

export { runCompiler as runTanksCompiler }

export function recordTanks() {
  const dir = mkdtempSync(join(tmpdir(), 'ion-relay-'))
  const obj = join(dir, 'record.o')
  const game = join(dir, process.platform === 'win32' ? 'tanks.exe' : 'tanks')
  const exec = (bin, ...args) => execFileSync(bin, args, { cwd: root, encoding: 'utf8' })
  try {
    const build = ['build', 'examples/tanks', '--locked', '--offline']
    const adapter = 'website/src/record-tanks.c'
    if (process.platform === 'linux') {
      // The game object can contain absolute relocations.
      const lib = join(dir, 'tanks.a')
      runCompiler(...build, '--entry', 'main', '--emit', 'lib', '-o', lib)
      exec(process.env.CLANG || 'cc', '-std=c11', '-O2', '-no-pie', adapter, lib, '-o', game)
    } else {
      exec(process.env.CLANG || 'clang', '-std=c11', '-c', adapter, '-o', obj)
      runCompiler(...build, '--link', obj, '-o', game)
    }
    const replay = exec(game, '--demo').replaceAll('\r\n', '\n')
    const [header, ...frames] = replay.trimEnd().split('\n')
    if (header !== '80 24 75' || frames[0]?.length !== 80 * 24 * 9 || frames.length >= 1000)
      throw Error('Expected a complete 80 × 24 Ion Relay demo')
    const screen = Array(80 * 24).fill(' ')
    for (const frame of frames) {
      if (frame.length % 9) throw Error('Incomplete terminal update')
      for (let i = 0; i < frame.length; i += 9)
        screen[parseInt(frame.slice(i, i + 3), 16)] = String.fromCharCode(
          parseInt(frame.slice(i + 7, i + 9), 16),
        )
    }
    const result = exec(game, '--replay', 'demo').split(/\r?\n/)
    // The live demo replaces the keyboard legend on row 22.
    if (
      !screen.join('').includes('RELAY SECURED') ||
      !result.slice(0, 22).every((line, y) => line === screen.slice(y * 80, (y + 1) * 80).join(''))
    )
      throw Error('Recording differs from the game replay')
    return replay
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  for (const name of demos) {
    const result = runCompiler('run', 'website/demos/' + name + '.eidos').trim()
    writeFileSync(join(root, 'website/data/' + name + '.txt'), snapshot(name, result))
  }
  writeFileSync(join(root, 'website/data/tanks.txt'), recordTanks())
}
