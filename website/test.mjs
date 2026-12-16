import test from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { join, posix } from 'node:path'
import { execFileSync } from 'node:child_process'
import { programs, digest, sourcePath } from './src/programs.mjs'
import runEidosExample from './src/runner.cjs'
import './src/build.mjs'
import { demos, snapshot, recordTanks } from './src/demo-data.mjs'
import { unzipSync } from 'fflate'
const root = join(import.meta.dirname, '..')
const read = (path) => readFileSync(join(root, path), 'utf8').replaceAll('\r\n', '\n')
const dist = 'website/dist/'
const html = read(dist + 'index.html')
const english = read(dist + 'en/index.html')

test('The Chinese and English guides link to local resources', () => {
  for (const file of ['README.md', 'README.en.md', 'website/README.md']) {
    const content = read(file)
    const links = content.matchAll(/(?:\]\(|(?:href|src|srcset)=")([^)\s"]+)/g)
    for (const [, target] of links) {
      if (/^https?:/.test(target)) continue
      const [name, fragment] = target.split('#')
      const path = posix.join(posix.dirname(file), name)
      assert.ok(existsSync(join(root, path)), file + ' → ' + path)
      if (fragment) {
        const anchors = Array.from(read(path).matchAll(/^#+ (.+)$/gm), (m) =>
          m[1].toLowerCase().replaceAll(' ', '-'),
        )
        assert.ok(anchors.includes(fragment), file + ' → ' + target)
      }
    }
    if (file !== 'website/README.md')
      assert.ok(content.includes(read('examples/calibrate.eidos').trim()), file)
  }
})
test('Each page, source link, fragment and image resolves under a deployment subpath', () => {
  const pages = readdirSync(join(root, dist), { recursive: true })
    .filter((x) => x.endsWith('.html'))
    .map((x) => x.replaceAll('\\', '/'))
  const urls = new Map()
  for (const p of pages) {
    const text = read(dist + p)
    assert.doesNotMatch(text, /\.codex[\\/]|AGENTS\.md/)
    urls.set(p, new Set(Array.from(text.matchAll(/\sid="([^"]+)"/g), (m) => m[1])))
  }
  for (const file of pages) {
    const text = read(dist + file)
    for (const [, href] of text.matchAll(/(?:href|src)="([^"]+)"/g)) {
      if (/^https?:/.test(href)) continue
      const [name, fragment] = decodeURIComponent(href).split('#')
      const target = name ? posix.join(posix.dirname(file), name) : file
      assert.ok(!target.startsWith('../') && existsSync(join(root, dist, target)), file + ' → ' + target)
      if (fragment) assert.ok(urls.get(target)?.has(fragment), file + ' → ' + target + '#' + fragment)
    }
  }
  // The .NET installer owns docs/index.md and the guides under docs/eidosup.
  assert.match(read('docs/index.md'), /eidosup\/toolchain-management\.md/)
  assert.deepEqual(
    pages.filter((p) => p.startsWith('docs/')).sort(),
    readdirSync(join(root, 'docs'))
      .filter((p) => p.endsWith('.md') && p !== 'index.md')
      .map((p) => 'docs/' + p.replace('.md', '.html'))
      .sort(),
  )
})
const examples = [read(dist + 'examples.html'), read(dist + 'en/examples.html')]
test('Both homepages introduce the language through visual demos', () => {
  for (const page of [html, english]) {
    const hero = page.split('<section class="hero">')[1].split('</section>')[0]
    assert.match(hero, /<h1>Eidos<\/h1>/)
    assert.match(hero, /href="#valley"/)
    assert.match(hero, /href="#code"/)
    assert.match(page, /href="examples.html"/)
    assert.equal(page.match(/role="tab"/g)?.length, programs.length)
    assert.equal(page.match(/role="tabpanel"/g)?.length, programs.length)
    assert.doesNotMatch(hero, /<code>|role="tab"|EIDOSC\s+\d/)
    assert.doesNotMatch(page, /cargo build|PowerShell|Build from source|从源码构建/)
    for (const name of demos) assert.ok(page.includes('id="' + name + '"'))
    assert.doesNotMatch(page, /id="(?:weather|memory)"|class="(?:temperatures|allocations)"/)
    assert.match(page, /@noalloc/)
    assert.match(page, /@ring/)
  }
  for (const page of examples) {
    assert.equal(page.match(/data-file="/g)?.length, files.length)
    assert.equal(page.match(/ download="[^"]+\.eidos"/g)?.length, files.length)
  }
})
const compiler = join(root, 'target/release', process.platform === 'win32' ? 'eidosc.exe' : 'eidosc')
function run(...args) {
  return execFileSync(compiler, args, { cwd: root, encoding: 'utf8' }).trim()
}
test('Ion Relay pages use the native demo, original game sources and locked TUI package', () => {
  const guide = read(dist + 'docs/game-tui.html')
  const recording = read('website/data/tanks.txt')
  assert.equal(recordTanks(compiler), recording)
  const frames = recording.slice(recording.indexOf('\n') + 1).trimEnd()
  for (const page of [html, english]) assert.match(page, /href="(?:\.\.\/)?docs\/game-tui\.html"/)
  for (const page of [...examples, guide]) {
    assert.ok(page.includes('<template>' + frames + '</template>'))
    assert.match(page, /download="ion-relay\.zip"/)
    assert.match(page, /href="(?:\.\.\/)?source\/examples\/tanks\/main\.eidos\.html"/)
  }
  const files = unzipSync(readFileSync(join(root, dist, 'examples/ion-relay.zip')))
  for (const path of [
    'examples/tanks/main.eidos',
    'examples/tanks/arena.eidos',
    'examples/tanks/Eidos.lock',
    'examples/tanks/Eidos.toml',
    'examples/tanks/play.ps1',
    'packages/game-tui/tui.eidos',
    'packages/game-tui/terminal.c',
    'packages/game-tui/Eidos.toml',
    'docs/game-tui.md',
    'tests/game_tui.rs',
  ]) {
    assert.equal(new TextDecoder().decode(files['ion-relay/' + path]), read(path))
  }
  const normalize = (text) => text.replace(/^ +/gm, '').trim()
  const source = normalize(read('examples/tanks/main.eidos') + '\n' + read('packages/game-tui/tui.eidos'))
  const snippets = [...read('docs/game-tui.md').matchAll(/```eidos\n([\s\S]*?)```/g)]
  assert.ok(snippets.length > 0)
  for (const [, block] of snippets) assert.ok(source.includes(normalize(block)), block)
})
test('The compiler, both READMEs and the website agree on the calibration type', () => {
  const type = run('type', 'examples/calibrate.eidos', '--entry', 'calibrate')
  for (const file of ['README.md', 'README.en.md']) assert.ok(read(file).includes(type))
  for (const page of examples) assert.ok(page.includes(type.replaceAll('>', '&gt;')))
})
const files = [
  'examples/calibrate.eidos',
  ...readdirSync(join(root, 'website/examples'))
    .filter((f) => f.endsWith('.eidos'))
    .map((f) => 'website/examples/' + f),
]
for (const file of files) {
  test(file + ' matches the downloads, the listings and both backends', () => {
    const output = run('interpret', file)
    assert.equal(run('run', file), output)
    const name = posix.basename(file)
    assert.equal(read(dist + 'examples/' + name), read(file))
    for (const page of examples) {
      const panel = page.split(`data-file="${name}"`)[1].split('</figure>')[0]
      const base = page.includes(' lang="en"') ? '../' : ''
      assert.ok(panel.includes(`href="${base}examples/${name}" download="${name}"`))
      assert.ok(panel.includes('<samp>' + output + '</samp>'), file)
      const source = panel
        .split('<code>')[1]
        .split('</code>')[0]
        .replace(/<[^>]*>/g, '')
        .replaceAll('&gt;', '>')
        .replaceAll('&lt;', '<')
        .replaceAll('&amp;', '&')
      assert.equal(source, read(file))
    }
  })
}

for (const name of demos) {
  test(name + ' visual data and excerpts agree with both Eidos backends', () => {
    const file = `website/demos/${name}.eidos`
    const output = run('interpret', file)
    assert.equal(run('run', file), output)
    assert.equal(snapshot(name, output), read(`website/data/${name}.txt`))
    assert.equal(read(dist + `demos/${name}.eidos`), read(file))
    for (const page of [html, english]) {
      const section = page.split(`id="${name}"`)[1].split('</section>')[0]
      assert.doesNotMatch(section, /<p\b/)
      assert.ok(section.includes(`download="${name}.eidos"`))
      const code = section
        .split('<pre><code>')[1]
        .split('</code>')[0]
        .replace(/<[^>]*>/g, '')
        .replaceAll('&gt;', '>')
        .replaceAll('&lt;', '<')
        .replaceAll('&amp;', '&')
      assert.ok(code.length > 0 && read(file).includes(code))
    }
  })
}
test('Every selectable frame is available in the static site', () => {
  for (const [name, first, last] of [
    ['valley', 14, 20],
    ['chords', 2, 12],
  ]) {
    for (const page of [html, english])
      assert.ok(page.includes(`id="set-${name}" type="range" min="${first}" max="${last}"`))
    const unique = new Set()
    for (let i = first; i <= last; i++) {
      const frame = read(`${dist}demos/${name}-${i}.svg`)
      assert.match(frame, /<path /)
      assert.doesNotMatch(frame, /undefined|NaN/)
      unique.add(frame)
    }
    assert.equal(unique.size, last - first + 1)
  }
})
const compiled = JSON.parse(read('website/data/programs.json'))
test('The compiler folds the triangle search before execution', () => {
  assert.ok(compiled.triples.expansion.includes(compiled.triples.output))
  assert.doesNotMatch(compiled.triples.expansion, /triangles\(|fold\(/)
})
test('The native brightness example rejects scalar code generation', () => {
  assert.throws(
    () => execFileSync(compiler, ['run', sourcePath('brighten'), '--scalar'], { cwd: root, stdio: 'pipe' }),
    (error) => /E602/.test(error.stderr?.toString()),
  )
})
for (const { file, comment, title } of programs) {
  test(file + ' runs in WebAssembly and has the same source in both homepage panels', async () => {
    const path = sourcePath(file)
    const source = read(path)
    const { sha256, wasm } = compiled[file]
    assert.equal(sha256, digest(source))
    if (compiled[file].expansion) {
      const expanded = run('expand', path).replaceAll('\r\n', '\n')
      assert.ok(expanded.split('\n\n').includes(compiled[file].expansion))
      for (const page of examples) {
        const section = page.split(`id="${file}"`)[1].split('</section>')[0]
        const shown = section
          .split('<details class="expanded">')[1]
          .split('<pre><code>')[1]
          .split('</code>')[0]
          .replace(/<[^>]*>/g, '')
          .replaceAll('&gt;', '>')
          .replaceAll('&lt;', '<')
          .replaceAll('&amp;', '&')
        assert.equal(shown, compiled[file].expansion)
      }
    }
    const output = run('interpret', path)
    assert.equal(await runEidosExample(wasm), output)
    assert.equal(await runEidosExample(wasm), output)
    for (const [i, page] of [html, english].entries()) {
      const tab = page.split(`id="tab-${file}"`)[1].split('</a>')[0]
      assert.ok(tab.includes(`aria-controls="code-${file}"`))
      assert.ok(tab.endsWith('>' + title[i]))
      const panel = page.split(`id="code-${file}"`)[1].split('</pre>')[0]
      assert.ok(panel.includes(`data-wasm="${wasm}"`))
      assert.ok(panel.includes(`aria-labelledby="tab-${file}"`))
      assert.equal(panel.includes(' inert'), file !== programs[0].file)
      const annotated = panel
        .split('<code>')[1]
        .split('</code>')[0]
        .replace(/<[^>]*>/g, '')
        .replaceAll('&gt;', '>')
        .replaceAll('&lt;', '<')
        .replaceAll('&amp;', '&')
      assert.equal(annotated, source.trimEnd() + (file === 'triples' ? ' // ' + comment[i] : ''))
      assert.equal(annotated.match(/\/\//g)?.length ?? 0, file === 'triples' ? 1 : 0)
    }
  })
}
