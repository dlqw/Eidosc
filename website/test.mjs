import test from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, posix } from 'node:path'
import { execFileSync } from 'node:child_process'
import { programs, digest, sourcePath } from './src/programs.mjs'
import runEidosExample from './src/runner.cjs'
import './src/build.mjs'
import { demos, snapshot, recordTanks, runTanksCompiler } from './src/demo-data.mjs'
import { gunzipSync, unzipSync } from 'fflate'
import MarkdownIt from 'markdown-it'
const root = join(import.meta.dirname, '..')
const read = (path) => readFileSync(join(root, path), 'utf8').replaceAll('\r\n', '\n')
const dist = 'website/dist/'
const html = read(dist + 'index.html')
const english = read(dist + 'en/index.html')

test('Sitemap lists canonical pages with reciprocal language links', () => {
  const base = 'https://rdququ.top/Eidosc/'
  const urls = [...read(dist + 'sitemap.xml').matchAll(/<loc>([^<]+)<\/loc>/g)].map(m => m[1])
  const expected = ['', 'en/'].flatMap(prefix => [
    '', 'playground.html', 'examples.html',
    ...readdirSync(join(root, dist, prefix, 'docs')).filter(f => f.endsWith('.html')).map(f => 'docs/' + f),
  ].map(path => base + prefix + path))
  assert.deepEqual(urls.sort(), expected.sort())
  const load = url => read(dist + url.slice(base.length) + (url.endsWith('/') ? 'index.html' : ''))
  for (const url of urls) {
    const body = load(url)
    assert.ok(body.includes(`<link rel="canonical" href="${url}">`), url)
    const links = body.match(/<link rel="alternate" hreflang="[^"]+" href="[^"]+">/g) || []
    if (!links.length && url.includes('/docs/')) continue
    assert.equal(links.length, 2)
    for (const link of links) {
      const target = link.match(/href="([^"]+)"/)[1]
      assert.ok(urls.includes(target))
      for (const peer of links) assert.ok(load(target).includes(peer), target)
    }
  }
})

test('Local links in the READMEs and website guides resolve', () => {
  for (const file of ['README.md', 'README.zh-CN.md', 'website/README.md', 'website/README.en.md']) {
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
  }
})
test('English README links stay in English, including links inside guides', () => {
  const md = new MarkdownIt({ html: true })
  const pending = new Set(['README.md'])
  for (const file of pending) {
    const page = md.render(read(file)).replace('<a href="README.zh-CN.md">简体中文</a>', '')
    const prose = page.replace(/<code\b[^>]*>[\s\S]*?<\/code>/g, '')
    assert.doesNotMatch(prose, /\p{Script=Han}/u, file)
    for (const [, href] of page.matchAll(/href="([^"]+)"/g)) {
      if (/^https?:/.test(href)) continue
      const [name, fragment] = href.split('#')
      const path = name ? posix.join(posix.dirname(file), name) : file
      assert.ok(existsSync(join(root, path)), file + ' → ' + path)
      if (!path.endsWith('.md')) continue
      pending.add(path)
      if (fragment) {
        const slugs = [...read(path).matchAll(/^#+ (.+)$/gm)].map(([, title]) =>
          title.toLowerCase().replace(/[^a-z0-9 _-]/g, '').replaceAll(' ', '-'),
        )
        assert.ok(slugs.includes(fragment), file + ' → ' + href)
      }
    }
  }
})
test('English guides use the same signatures and examples as the originals', () => {
  const md = new MarkdownIt()
  const blocks = (file) => md.parse(read(file), {}).filter((t) => t.type === 'fence').map((t) => t.content)
  for (const name of readdirSync(join(root, 'docs/en')).filter((name) => name.endsWith('.md'))) {
    const original = name === 'language.md' ? 'design/language.md' : 'docs/' + name
    assert.deepEqual(blocks('docs/en/' + name), blocks(original), name)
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
  for (const en of [false, true]) {
    const dir = en ? 'en/docs/' : 'docs/'
    const expected = readdirSync(join(root, en ? 'docs/en' : 'docs'))
      .filter((p) => p.endsWith('.md') && p !== 'index.md')
      .map((p) => p.slice(0, -3))
    if (!en) expected.push('language')
    expected.push('cornell', 'triangle')
    assert.deepEqual(pages.filter((p) => p.startsWith(dir)).sort(), expected.map((id) => dir + id + '.html').sort())
  }
})
test('English documentation keeps local navigation and offers the matching Chinese page', () => {
  const names = readdirSync(join(root, dist, 'en/docs')).map((file) => 'docs/' + file)
  for (const file of ['index.html', 'examples.html', 'playground.html', ...names]) {
    const body = read(dist + 'en/' + file)
    assert.match(body, /<html [^>]*lang="en"/)
    const alternate = body.match(/class="language" href="([^"]+)"/)[1]
    assert.equal(posix.join('en', posix.dirname(file), alternate), file)
    for (const [, url] of body.matchAll(/<a [^>]*href="([^"#]+\.html)(?:#[^"]*)?"/g)) {
      if (url === alternate || /^https?:/.test(url)) continue
      const target = posix.join('en', posix.dirname(file), url)
      assert.ok(target.startsWith('en/'), file + ' → ' + target)
    }
  }
})
test('Both site builds link to the localized VS Code instructions and their translation', () => {
  execFileSync(process.execPath, ['src/build.mjs', '--release'], { cwd: import.meta.dirname })
  const version = read('compiler/Eidos.toml').match(/^version = "([^"]+)"/m)[1]
  const development = version !== JSON.parse(read('website/package.json')).version
  const zh = 'source/editors/vscode/README.zh-CN.md.html'
  const english = 'en/source/editors/vscode/README.md.html'
  for (const folder of [dist, 'website/dist-release/']) {
    for (const en of [false, true]) {
      const page = en ? 'en/docs/projects.html' : 'docs/projects.html'
      const guide = read(folder + page)
      const label = development ? version + (en ? ' development' : ' 开发版') : version
      assert.ok(guide.includes(`class="crumb">Eidos ${label} `))
      assert.ok(guide.includes(`<span>eidosc ${label}</span>`))
      const target = en ? english : zh
      const paragraphs = guide.match(/<p>[\s\S]*?<\/p>/g) ?? []
      const actions = ['F12', 'Eidos: Format Selection']
      for (const action of actions) {
        const paragraph = paragraphs.find((text) => text.includes(action))
        const link = paragraph?.match(/<a href="([^"]+)">[^<]*VS Code[^<]*<\/a>/)?.[1]
        assert.ok(link, folder + page + ' → ' + action)
        assert.equal(posix.join(posix.dirname(page), link), target)
      }
      const listing = read(folder + target)
      for (const action of actions) assert.ok(listing.includes(action), folder + target + ' → ' + action)
      assert.ok(listing.includes(en ? 'lang="en"' : 'lang="zh-CN"'))
      const alternate = listing.match(/class="language" href="([^"]+)"/)[1]
      assert.equal(posix.join(posix.dirname(target), alternate), en ? zh : english)
    }
  }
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
  assert.equal(recordTanks(), recording)
  const frames = recording.slice(recording.indexOf('\n') + 1).trimEnd()
  for (const page of [html, english]) assert.match(page, /href="(?:\.\.\/)?docs\/game-tui\.html"/)
  for (const page of [...examples, guide, read(dist + 'en/docs/game-tui.html')]) {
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
    'docs/en/game-tui.md',
  ]) {
    assert.equal(new TextDecoder().decode(files['ion-relay/' + path]), read(path))
  }
  const normalize = (text) => text.replace(/^ +/gm, '').trim()
  const source = normalize(read('examples/tanks/main.eidos') + '\n' + read('packages/game-tui/tui.eidos'))
  for (const guide of ['docs/game-tui.md', 'docs/en/game-tui.md']) {
    const snippets = [...read(guide).matchAll(/```eidos\n([\s\S]*?)```/g)]
    assert.ok(snippets.length > 0)
    for (const [, block] of snippets) assert.ok(source.includes(normalize(block)), block)
  }
})
test('The compiler and the website agree on the calibration type', () => {
  const type = run('type', 'examples/calibrate.eidos', '--entry', 'calibrate')
  for (const page of examples) assert.ok(page.includes(type.replaceAll('>', '&gt;')))
})
test('Both READMEs show the inferred type and a runnable Eidos program', () => {
  const pages = ['README.md', 'README.zh-CN.md'].map(read)
  assert.ok(pages[0].includes('<a href="README.zh-CN.md">简体中文</a>'))
  assert.ok(pages[1].includes('<a href="README.md">English</a>'))
  const blocks = pages.map((page) => [...page.matchAll(/```eidos\n([\s\S]*?)```/g)].map((m) => m[1]))
  assert.equal(blocks[0].length, 1)
  assert.deepEqual(blocks[0], blocks[1])
  const dir = mkdtempSync(join(tmpdir(), 'eidos-readme-'))
  try {
    const file = join(dir, 'main.eidos')
    writeFileSync(file, blocks[0][0])
    const type = run('type', file, '--entry', 'double')
    for (const page of pages) assert.ok(page.includes('`' + type + '`'))
    const expected = '(Branch(Leaf(2), Leaf(4)), [2, 4])'
    assert.equal(run('interpret', file), expected)
    assert.equal(run('run', file), expected)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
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

test('Playground executes edited code and reports compiler errors in a host-free instance', () => {
  const module = new WebAssembly.Module(
    gunzipSync(readFileSync(join(root, 'website/data/interpreter.wasm.gz'))),
  )
  assert.deepEqual(WebAssembly.Module.imports(module), [])
  function evaluate(source, mode = 0) {
    const api = new WebAssembly.Instance(module).exports
    const code = Buffer.from(source)
    const addr = api.input_bytes(code.length)
    new Uint8Array(api.memory.buffer, addr, code.length).set(code)
    const n = api.evaluate(mode)
    return JSON.parse(Buffer.from(api.memory.buffer, api.output_bytes(), n).toString())
  }
  for (const page of ['playground.html', 'en/playground.html']) {
    const body = read(dist + page)
    const sources = JSON.parse(
      body.match(/<script id="sources" type="application\/json">([^<]*)<\/script>/)[1],
    )
    for (const [name, source] of Object.entries(sources)) {
      const result = evaluate(source)
      assert.ok(result.ok, name + ': ' + result.text)
    }
  }
  assert.equal(evaluate('main :: () => 33 + 9;').text.trim(), '42')
  assert.equal(evaluate('main :: () => 3; ', 2).text, '() -> i32')
  assert.match(evaluate('main::()=>4;', 1).text, /main :: /)
  assert.match(evaluate('main :: () => missing;').text, /E200/)
  assert.equal(evaluate('main :: () => Random.systemSeed();').ok, false)
})

test('The Eidos-only replay reaches the same final screen without a terminal adapter', () => {
  const text = JSON.parse(runTanksCompiler('interpret', 'examples/tanks', '--locked', '--offline', '--entry', 'replay'))
  assert.match(text, /RELAY SECURED/)
  assert.match(text, / 1200 /)
  assert.equal(text.split('\n').length, 24)
})

test('The graphics projects have downloadable source and three native raster passes', () => {
  for (const name of ['triangle', 'cornell']) {
    const bundle = unzipSync(readFileSync(join(root, dist, 'examples', name + '.zip')))
    assert.ok(bundle[name + '/README.en.md'])
    for (const file of Object.keys(bundle))
      assert.equal(new TextDecoder().decode(bundle[file]), read('examples/' + file))
    for (const page of examples) assert.ok(page.includes('id="' + name + '"'))
  }
  const dir = mkdtempSync(join(tmpdir(), 'eidos-cornell-'))
  try {
    const exe = join(dir, process.platform === 'win32' ? 'box.exe' : 'box')
    run('build', 'examples/cornell/main.eidos', '-o', exe)
    for (const mode of ['light', 'wire', 'depth']) {
      const out = join(dir, mode + '.ppm')
      execFileSync(exe, [out, 'preview', mode])
      const bytes = readFileSync(out)
      const header = 'P6\n160 160\n255\n'
      assert.equal(bytes.subarray(0, header.length).toString(), header)
      assert.equal(bytes.length, header.length + 160 * 160 * 3)
      const at = (x, y) => [
        ...bytes.subarray(header.length + (y * 160 + x) * 3, header.length + (y * 160 + x) * 3 + 3),
      ]
      if (mode === 'light') {
        assert.ok(at(12, 85)[0] > at(12, 85)[1])
        assert.ok(at(147, 85)[1] > at(147, 85)[0])
      } else if (mode === 'depth') {
        assert.ok(at(59, 119)[0] > at(70, 47)[0])
      } else {
        assert.deepEqual(at(68, 75), [13, 22, 31])
        assert.ok(bytes.subarray(header.length).includes(238))
      }
    }
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})

test(
  'Direct3D 11 renders the triangle into the swap chain with WARP',
  { skip: process.platform !== 'win32' },
  () => {
    const dir = mkdtempSync(join(tmpdir(), 'eidos-d3d-'))
    try {
      const exe = join(dir, 'triangle.exe')
      execFileSync(
        'powershell.exe',
        ['-NoProfile', '-File', join(root, 'examples/triangle/run.ps1'), '-Compiler', compiler,
          '-Capture', '-OutputDirectory', dir],
        { cwd: dir, timeout: 30000 },
      )
      const imports = execFileSync(process.env.LLVM_READOBJ || 'llvm-readobj',
        ['--coff-imports', exe], { encoding: 'utf8' })
      assert.deepEqual([...imports.matchAll(/Name: (\S+\.dll)/gi)].map(m => m[1].toLowerCase()).sort(),
        ['d3d11.dll', 'd3dcompiler_47.dll', 'kernel32.dll', 'shell32.dll', 'user32.dll'])
      const frame = readFileSync(join(dir, 'triangle.ppm'))
      const header = 'P6\n800 520\n255\n'
      assert.equal(frame.length, header.length + 800 * 520 * 3)
      // CREATE_NEW must report ERROR_FILE_EXISTS after unmapping and releasing
      // the device. A cleanup error, crash or timeout must fail this check.
      assert.throws(() => execFileSync(exe, ['--capture'], { cwd: dir, timeout: 15000 }),
        { status: 80 })
      assert.deepEqual(readFileSync(join(dir, 'triangle.ppm')), frame)
      assert.equal(frame.subarray(0, header.length).toString(), header)
      const pixel = (x, y) => header.length + (y * 800 + x) * 3
      assert.ok(frame[pixel(400, 90)] > 200)
      assert.ok(frame[pixel(205, 438) + 2] > 200)
      assert.ok(frame[pixel(595, 438) + 1] > 200)
      assert.ok(frame[pixel(0, 0)] < 20)
    } finally {
      rmSync(dir, { recursive: true, force: true })
    }
  },
)
