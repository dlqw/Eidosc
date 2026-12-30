import fs from 'node:fs'
import { join, posix } from 'node:path'
import { drawFrames } from './art.mjs'
import { demos } from './demo-data.mjs'
import { programs, digest, sourcePath } from './programs.mjs'
import MarkdownIt from 'markdown-it'
import { zipSync } from 'fflate'
const root = join(import.meta.dirname, '../..')
const read = (path) => fs.readFileSync(join(root, path), 'utf8').replaceAll('\r\n', '\n')
// Keep repository-only material out of the offline user manual.
const release = process.argv.includes('--release')
const output = join(root, 'website', release ? 'dist-release' : 'dist')
const editorGuide = (en) => (en ? 'editors/vscode/README.md' : 'editors/vscode/README.zh-CN.md')
const isEditorGuide = (file) => file === editorGuide(true) || file === editorGuide(false)
const publicSource = /^(?:examples|packages|stdlib|runtime)\//
const repositorySource =
  /^(?:(?:src|compiler|scripts\/bootstrap|tests|benchmarks)\/|design\/(?:language|sugar|experience\/language-1\.3)\.md$|CONTRIBUTING\.md$)/
const version = read('compiler/Eidos.toml').match(/^version = "([^"]+)"/m)[1]
// The website package tracks the published SDK, even on a development branch.
const siteVersion = JSON.parse(read('website/package.json')).version
const versionLabel = (en) =>
  version === siteVersion ? version : version + (en ? ' development' : ' 开发版')
const playgroundVersion = JSON.parse(read('website/data/interpreter.json')).version
const siteRoot = 'https://rdququ.top/Eidosc/'
const canonical = (path) => new URL(path.replace(/(^|\/)index\.html$/, '$1'), siteRoot).href
const sitemap = []
function write(path, content) {
  if (path.endsWith('.html') && !/^(en\/)?source\//.test(path)) {
    sitemap.push('  <url><loc>' + esc(canonical(path)) + '</loc></url>')
  }
  const file = join(output, path)
  fs.mkdirSync(join(file, '..'), { recursive: true })
  fs.writeFileSync(file, content)
}

const github = 'https://github.com/dlqw/Eidosc'
const drawings = {
  code: 'm8 5-7 7 7 7m8-14 7 7-7 7',
  play: 'M5 3 21 12 5 21Z',
  out: 'M6 18 18 6M7 6h11v11',
  book: 'M12 6C9 4 5 4 2 5v14c3-1 7-1 10 1 3-2 7-2 10-1V5c-3-1-7-1-10 1v14',
  copy: 'M9 9h12v12H9zM5 15H3V3h12v2',
  menu: 'M3 6h18M3 12h18M3 18h18',
  close: 'm5 5 14 14M19 5 5 19',
  sun: 'M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.5 1.5m11 11L19 19M5 19l1.5-1.5m11-11L19 5',
  moon: 'M20.6 14.3A9 9 0 0 1 9.7 3.4a9 9 0 1 0 10.9 10.9Z',
  angle: 'M9 6 15 12 9 18',
  done: 'm4 12 5 5L20 6',
  download: 'M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4',
}
function icon(id) {
  const attrs = 'width="20" height="20" aria-hidden="true"'
  if (id === 'github')
    return `<svg ${attrs} viewBox="0 0 16 16" fill="currentColor"><path d="M8 0a8 8 0 0 0-2.53 15.59c.4.07.55-.17.55-.38v-1.49c-2.23.48-2.7-.96-2.7-.96-.36-.92-.89-1.16-.89-1.16-.73-.5.06-.49.06-.49.8.06 1.22.83 1.22.83.72 1.23 1.88.87 2.34.67.07-.52.28-.87.51-1.07-1.78-.2-3.65-.89-3.65-3.95 0-.88.31-1.59.83-2.15-.08-.2-.36-1.02.08-2.12 0 0 .68-.22 2.2.82A7.75 7.75 0 0 1 8 3.87c.68 0 1.36.09 2 .27 1.52-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.52.56.83 1.27.83 2.15 0 3.07-1.88 3.75-3.67 3.95.29.25.55.74.55 1.49v2.18c0 .21.14.46.55.38A8 8 0 0 0 8 0Z"/></svg>`
  return `<svg ${attrs} viewBox="0 0 24 24" class="i-${id}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="${drawings[id]}"/></svg>`
}

const esc = (s) =>
  s.replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;')
function syntax(code) {
  return code
    .split(/(\/\/[^\n]*|"(?:[^"\\]|\\.)*"|@\w+|\b\w+\b|::|:=|=>|->|<-)/g)
    .map((s, i) => {
      if (!(i % 2)) return esc(s)
      let token = 'name'
      if (s.startsWith('//')) token = 'comment'
      else if (/^(?:match|union|fn|module|protocol|if|else|pub|impl|macro|quote|forall|orelse)$|^@/.test(s))
        token = 'key'
      else if (/^[A-Z]|^[iu]\d+$/.test(s)) token = 'type'
      else if (/^\d|^"/.test(s)) token = 'value'
      else if (code.includes(s + ' ::') || /^(?:map|checkedMul|saturatingMul)$/.test(s)) token = 'fn'
      else if (/^[:=<-]/.test(s)) token = 'op'
      return token === 'name' ? esc(s) : `<b class="${token}">${esc(s)}</b>`
    })
    .join('')
}
function copyButton(en) {
  const title = en ? 'Copy code' : '复制代码'
  return `<button class="copy" aria-label="${title}" title="${title}">${icon('copy')}${icon('done')}</button>`
}

function page({ path, en = false, base = '', title, description, body, alternate, doc = false }) {
  const t = (zh, eng) => (en ? eng : zh)
  const local = base + (en ? 'en/' : '')
  const home = local + 'index.html'
  const site = base + 'assets/'
  const nav = [
    [local + 'playground.html', 'Playground'],
    [local + 'examples.html', t('示例', 'Examples')],
    [local + 'docs/compiler.html', t('文档', 'Documentation')],
    [local + 'docs/api.html', t('标准库', 'Standard library')],
  ]
  const url = canonical((en ? 'en/' : '') + path)
  const otherUrl = alternate && canonical(new URL(alternate, url).href)
  const brand = `<a class="brand" href="${home}" aria-label="Eidos"><img class="day" alt="Eidos" src="${site}eidos-lockup.svg"><img class="night" alt="Eidos" src="${site}eidos-lockup-dark.svg"></a>`
  return `<!doctype html>
<html data-theme="dark" lang="${en ? 'en' : 'zh-CN'}"><head>
<meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title><meta name="description" content="${esc(description)}">
<link rel="icon" href="${site}eidos.svg" type="image/svg+xml">
<link rel="icon" href="${site}eidos-dark.svg" type="image/svg+xml" media="(prefers-color-scheme:dark)">
<link rel="canonical" href="${esc(url)}">
${alternate ? `<link rel="alternate" hreflang="zh-CN" href="${esc(en ? otherUrl : url)}">
<link rel="alternate" hreflang="en" href="${esc(en ? url : otherUrl)}">` : ''}
<script>try{const t=localStorage.getItem('eidos-theme');if(t==='light')document.documentElement.dataset.theme='light'}catch{}</script>
<link rel="stylesheet" href="${site}style.css">${doc ? '' : `<script defer src="${site}runner.js"></script>`}<script defer src="${site}site.js"></script>${doc ? '' : `<script defer src="${site}flow.js"></script>`}
</head><body${doc ? ' class="docs"' : ''}>
<a class="skip" href="#main">${t('跳到正文', 'Skip to content')}</a>
<header><div class="wrap navbar">
  ${brand}
  <nav id="nav" aria-label="${t('主导航', 'Main navigation')}">${nav.map(([href, label]) => `<a href="${href}">${label}</a>`).join('')}</nav>
  <div class="tools">
    <a class="language" href="${alternate || base + (en ? 'index.html' : 'en/index.html')}" aria-label="${t('English', '简体中文')}">${t('EN', '中文')}</a>
    <button id="theme" aria-label="${t('切换深浅主题', 'Toggle color theme')}">${icon('sun')}${icon('moon')}</button>
    <a class="repo" href="${github}" aria-label="GitHub">${icon('github')}</a>
    <button id="menu" aria-controls="nav" aria-expanded="false" aria-label="${t('导航菜单', 'Menu')}">${icon('menu')}${icon('close')}</button>
  </div>
</div></header>
${body}
<footer><div class="wrap">${brand}<span>eidosc ${versionLabel(en)}</span><a href="${github}/issues">${t('反馈问题', 'Report an issue')}${icon('out')}</a><a href="#main">${t('回到顶部', 'Back to top')}</a></div></footer>
<div id="notice" role="status" aria-live="polite"></div>
</body></html>`
}

const compiled = JSON.parse(read('website/data/programs.json'))
const samples = [
  ...programs.map((program) => ({ ...program, ...compiled[program.file] })),
  {
    file: 'compose',
    title: ['函数组合', 'Function composition'],
    note: [
      '<code>compose(f, g)</code> 会返回一个新函数。它先把参数交给 <code>g</code>，再把结果交给 <code>f</code>。',
      '<code>compose(f, g)</code> returns a function that applies <code>g</code> first, then passes the result to <code>f</code>.',
    ],
    output: '[4, 6, 8]',
  },
  {
    file: 'curry',
    title: ['部分应用', 'Partial application'],
    note: [
      '<code>add</code> 接收到第一个参数后会返回一个函数。这里的 <code>inc</code> 已经记住了第一个参数 <code>1</code>，所以 <code>map</code> 只需要把数组中的元素作为第二个参数传给它。',
      'Supplying just the first argument to <code>add</code> gives you a new function. The value <code>inc</code> remembers the first argument, so <code>map</code> supplies only the second.',
    ],
    output: '[2, 3, 4]',
  },
  {
    file: 'calibrate',
    title: ['高阶函数', 'Higher-order functions'],
    note: [
      '<code>map</code> 会接收 <code>add(offset)</code> 返回的函数。因为可选值和数组都实现了 <code>Functor</code>，所以同一个 <code>adjust</code> 可以处理这两种输入。',
      '<code>map</code> takes the function returned by <code>add(offset)</code>. Both optional values and arrays implement <code>Functor</code>, so the same <code>adjust</code> works on either.',
    ],
    inferred: 'a -> f(a) -> f(a) where Functor(f), Num(a)',
    output: '(Some(42), [42, 43, 44])',
  },
  {
    file: 'share',
    title: ['共享不可变数据', 'Sharing immutable data'],
    note: [
      '<code>Parallel.join</code> 会等待两个纯计算完成。第一个分支会计算数组元素的和，第二个分支会先把元素加倍再求和。两个分支都使用了 <code>xs</code>，它的内容仍然是 <code>[1, 2, 3]</code>。',
      'Both branches of <code>Parallel.join</code> read the same array. One sums its elements and the other sums their doubles. The third value in the result is the original array, unchanged.',
    ],
    output: '(6, 12, [1, 2, 3])',
  },
]

function exampleSource(file) {
  return read(sourcePath(file))
}

function listing(sample, en) {
  const name = sample.file + '.eidos'
  const src = (en ? '../' : '') + 'examples/' + name
  const title = en ? 'Download ' + name : '下载 ' + name
  return `<figure class="listing" data-file="${name}">
    <figcaption><a href="${src}" download="${name}" title="${title}" aria-label="${title}">${name}${icon('download')}</a><a href="playground.html#${sample.file}">Playground</a>${copyButton(en)}</figcaption>
    <pre><code>${syntax(exampleSource(sample.file))}</code></pre>
    <div class="result"><span>${en ? 'Output' : '输出'}</span><samp>${esc(sample.output)}</samp></div>
  </figure>`
}

const tankFiles = [
  'examples/tanks/Eidos.toml',
  'examples/tanks/Eidos.lock',
  'examples/tanks/play.ps1',
  'examples/tanks/main.eidos',
  'examples/tanks/arena.eidos',
  'packages/game-tui/Eidos.toml',
  'packages/game-tui/tui.eidos',
  'packages/game-tui/terminal.c',
  'docs/game-tui.md',
  'docs/en/game-tui.md',
]
const tankReplay = read('website/data/tanks.txt').trimEnd().split('\n')
const [cols, rows, ms] = tankReplay.shift().split(' ').map(Number)

function gamePreview(en, guide = false) {
  const base = (guide ? '../' : '') + (en ? '../' : '')
  const local = guide ? '../' : ''
  const title = en
    ? 'Ion Relay, a replay of all three levels in the terminal'
    : '终端坦克大战《Ion Relay》的三关回放'
  return `<figure class="illustration tanks" hidden>
    <canvas width="${cols * 18}" height="${(rows - 2) * 32}" role="img" aria-label="${title}"></canvas>
    <figcaption>
      <label for="set-tanks">${en ? 'Replay' : '对局回放'}</label>
      <input id="set-tanks" type="range" min="0" max="${tankReplay.length - 1}" value="0" data-ms="${ms}">
      <output for="set-tanks" aria-live="off"></output>
      <button class="playback" type="button" hidden><span></span></button>
    </figcaption>
    <template>${tankReplay.join('\n')}</template>
  </figure>
  <div class="game-links">
    ${guide ? '' : `<a href="docs/game-tui.html">${en ? 'Game tutorial' : '阅读游戏教程'}${icon('angle')}</a>`}
    <a href="${local}source/examples/tanks/main.eidos.html">${en ? 'View main.eidos' : '查看 main.eidos'}</a>
    <a href="${base}examples/ion-relay.zip" download="ion-relay.zip">${icon('download')}${en ? 'Download game and TUI source' : '下载游戏和框架源码'}</a>
  </div>`
}

const exhibits = {
  triangle: ['main.eidos', 'run.ps1', 'README.md', 'README.en.md'],
  cornell: ['main.eidos', 'README.md', 'README.en.md'],
}

function graphics(en) {
  const t = (zh, eng) => (en ? eng : zh)
  const base = en ? '../' : ''
  const links = (name) => `<div class="game-links">
    <a href="docs/${name}.html">${t('运行说明', 'Run locally')}${icon('angle')}</a>
    <a href="source/examples/${name}/main.eidos.html">${icon('code')}${t('查看源码', 'View source')}</a>
    <a href="${base}examples/${name}.zip" download="${name}.zip">${icon('download')}${t('下载项目', 'Download project')}</a>
  </div>`
  const image = (name, alt) =>
    `<a class="render" href="${base}demos/${name}.png"><img src="${base}demos/${name}.png" width="800" height="${name === 'triangle' ? 520 : 800}" loading="lazy" alt="${alt}"></a>`
  const modes = [
    ['light', t('光照', 'Shaded')],
    ['wire', t('线框', 'Wireframe')],
    ['depth', t('深度', 'Depth')],
  ]
  return `<section id="triangle">
  <h2><a href="#triangle">Win32 · Direct3D 11</a></h2>
  <p>${t('Eidos 调用了 <code>CreateWindowExW</code> 和 <code>D3D11CreateDeviceAndSwapChain</code>。Direct3D 11 会在三个顶点之间插值颜色，DXGI 负责显示画面。', 'Eidos calls <code>CreateWindowExW</code> and <code>D3D11CreateDeviceAndSwapChain</code>. Direct3D 11 interpolates the three vertex colors. DXGI presents the frame.')}</p>
  ${image('triangle', t('程序从 DXGI 交换链读回了三角形的画面。', 'The triangle read back from the DXGI swap chain.'))}
  ${links('triangle')}
  </section><section id="cornell">
  <h2><a href="#cornell">Cornell Box</a></h2>
  <p>${t('这个房间由 32 个三角形组成。Eidos 程序在 CPU 上完成了投影、深度测试和着色。深度图中越亮的地方离相机越近。', 'An Eidos software rasterizer projects, depth-tests and shades 32 triangles on the CPU. Brighter surfaces in the depth view are closer to the camera.')}</p>
  <div class="render-modes" role="group" aria-label="${t('渲染模式', 'Render pass')}">
    ${modes.map(([mode, title], i) => `<button data-pass="${mode}" aria-pressed="${!i}">${title}</button>`).join('')}
  </div>
  ${modes.map(([mode, title], i) => `<div id="pass-${mode}"${i ? ' hidden' : ''}>${image('cornell-' + mode, 'Cornell Box · ' + title)}</div>`).join('')}
  ${links('cornell')}
  </section>`
}

function examplePage(en) {
  const i = Number(en)
  const title = en ? 'Examples' : '代码示例'
  const game = `<section id="tanks">
    <h2><a href="#tanks">${en ? 'Ion Relay' : '终端坦克大战《Ion Relay》'}</a></h2>
    <p>${en ? 'Watch a three-level replay from the Eidos terminal game. Run the demo in your terminal and press Enter to take over the current game.' : '这段回放记录了游戏里的三关。你在本地终端运行演示时，可以随时按下回车键接手当前对局。'}</p>
    ${gamePreview(en)}
  </section>`
  const links = samples.map((s) => `<a href="#${s.file}">${s.title[i]}</a>`).join('')
  const chapters = samples
    .map(
      (s) => `<section id="${s.file}">
    <h2><a href="#${s.file}">${s.title[i]}</a></h2>
    <p>${s.note[i]}</p>
    ${listing(s, en)}
    ${s.expansion ? `<details class="expanded"><summary>${en ? 'Show compiler expansion' : '查看编译器展开结果'} · <code>${esc(s.expanded)}</code></summary><pre><code>${syntax(s.expansion)}</code></pre></details>` : ''}
    ${s.inferred ? `<p>${en ? 'The compiler infers this type for <code>calibrate</code>.' : '编译器为 <code>calibrate</code> 推断出了以下类型。'}</p><pre class="inferred"><code>${esc(s.inferred)}</code></pre>` : ''}
  </section>`,
    )
    .join('')
  return page({
    path: 'examples.html',
    en,
    doc: true,
    base: en ? '../' : '',
    alternate: en ? '../examples.html' : 'en/examples.html',
    title: title + ' · Eidos',
    description: en
      ? 'Complete Eidos programs with source files and output.'
      : '你可以在这里阅读和下载完整的 Eidos 程序，并查看每个程序的输出。',
    body: `<main id="main" class="wrap collection">
      <div class="index"><h1>${title}</h1><nav aria-label="${title}"><a href="#tanks">${en ? 'Terminal game' : '终端坦克大战'}</a>${links}<a href="#triangle">Direct3D 11</a><a href="#cornell">Cornell Box</a></nav></div>
      <div class="chapters">${game}${chapters}${graphics(en)}</div>
    </main>`,
  })
}

function programCode({ file, comment }, en) {
  const source = exampleSource(file)
  if (digest(source) !== compiled[file].sha256)
    throw Error(`Source changed for ${file}. Run npm run programs.`)
  const suffix = comment ? ` <b class="comment">// ${esc(comment[Number(en)])}</b>` : ''
  return `<pre><code>${syntax(source.trimEnd())}${suffix}</code></pre>`
}

function codeExamples(en) {
  const t = (zh, eng) => (en ? eng : zh)
  const tabs = programs
    .map(
      ({ file, title }, i) =>
        `<a href="examples.html#${file}" id="tab-${file}" role="tab" aria-selected="${i === 0}" aria-controls="code-${file}" tabindex="${i === 0 ? 0 : -1}">${title[Number(en)]}</a>`,
    )
    .join('')
  const panels = programs
    .map(
      (program, i) =>
        `<div role="tabpanel" id="code-${program.file}" aria-labelledby="tab-${program.file}" tabindex="0" ${i ? 'inert' : ''} data-wasm="${compiled[program.file].wasm}">${programCode(program, en)}</div>`,
    )
    .join('')
  return `<section id="code" aria-labelledby="code-title">
    <div class="wrap">
      <div class="examples-heading">
        <h2 id="code-title">${t('完整示例', 'Eidos by example')}</h2>
        <a href="examples.html">${t('全部示例', 'All examples')}${icon('angle')}</a>
      </div>
      <div class="reader">
        <div class="reader-bar">
          <div role="tablist" aria-labelledby="code-title">${tabs}</div>
          <div class="reader-actions">
            <a class="details" href="examples.html#${programs[0].file}">${icon('code')}${t('示例详解', 'Example guide')}</a>
            <button class="run" aria-controls="run-result">${icon('play')}${t('运行', 'Run')}</button>
          </div>
        </div>
        <div class="programs">${panels}</div>
        <div class="stdout" hidden>
          <span>${t('运行结果', 'Output')}</span>
          <samp id="run-result" role="status" aria-live="polite"></samp>
          <button aria-label="${t('收起运行结果', 'Close output')}">${icon('close')}</button>
        </div>
      </div>
    </div>
  </section>`
}

function homepage(en) {
  const base = en ? '../' : ''
  const t = (zh, english) => (en ? english : zh)
  const description = t(
    'Eidos 是一门静态类型的函数式编程语言。编译器会推断类型、检查副作用，并通过 LLVM 生成原生代码。',
    'A functional language that compiles to native code. Eidos infers types and checks effects before your program runs.',
  )
  const hero = `<section class="hero">
    <canvas id="flow" aria-hidden="true"></canvas>
    <div class="wrap intro">
      <h1>Eidos</h1>
      <p>${description}</p>
      <div class="actions">
        <a href="#valley">${t('体验演示', 'Explore demos')}</a>
        <a href="#code">${t('阅读代码', 'Explore code')}</a>
      </div>
    </div>
    <button id="motion" aria-label="${t('暂停动效', 'Pause animation')}"><span></span></button>
  </section>`

  const control = (file, label, min, max, initial, alt) => {
    const unit = file === 'valley' ? ':00' : ''
    return `<figure class="illustration ${file}">
      <img src="${base}demos/${file}-${initial}.svg" alt="${alt}" width="${file === 'valley' ? 192 : 400}" height="${file === 'valley' ? 108 : 400}">
      <figcaption>
        <label for="set-${file}">${label}</label>
        <input id="set-${file}" type="range" min="${min}" max="${max}" value="${initial}" data-suffix="${unit}">
        <output for="set-${file}" aria-live="off">${initial}${unit}</output>
        <button class="playback" type="button" hidden><span></span></button>
      </figcaption>
    </figure>`
  }
  const demo = (name, title, start, end, picture) => {
    const source = read('website/demos/' + name + '.eidos')
    const excerpt = source.slice(source.indexOf(start), source.indexOf(end)).trim()
    return `<section class="wrap spread demo" id="${name}">
      <div class="prose">
        <h2>${title}</h2>
        <pre><code>${syntax(excerpt)}</code></pre>
        <a href="${base}demos/${name}.eidos" download="${name}.eidos">${icon('download')}${t('下载完整源码', 'Download source')}</a>
        <template>${esc(source)}</template>
      </div>
      ${picture}
    </section>`
  }
  const valley = demo(
    'valley',
    t('用模式匹配绘制夜空', 'Painting the sky with pattern matching'),
    'sun ::',
    '// The result',
    control(
      'valley',
      t('时间', 'Time'),
      14,
      20,
      17,
      t('群山和湖面上方的天空会随时间变色。', 'Pixel art of the changing sky over a mountain lake.'),
    ),
  )
  const chords = demo(
    'chords',
    t('用宏定义连线规则', 'A macro for drawing chords'),
    'ring ::',
    'main ::',
    control(
      'chords',
      t('倍数', 'Multiplier'),
      2,
      12,
      3,
      t(
        '圆周上的点相互连接，形成了弧形的轮廓。',
        'Straight lines between points on a circle form a curved envelope.',
      ),
    ),
  )
  const links = en
    ? Object.entries(manuals.en.titles)
    : [
        ['compiler', '入门指南'],
        ['game-tui', '终端坦克大战'],
        ['protocols', '协议与约束'],
        ['projects', '项目与依赖'],
        ['api', '标准库参考'],
        ['macros', '宏和反射'],
        ['records', '二进制编解码与数据验证'],
        ['control-flow', 'LLVM 后端'],
        ['parallel', '并行计算'],
        ...(release ? [] : [['benchmarks', '性能实验']]),
      ]
  const resources = `<section class="wrap spread resources"><h2>${t('文档', 'Guides')}</h2>
  <nav aria-label="${t('文档索引', 'Guides')}">${links.map(([path, title]) => `<a href="docs/${path}.html">${title}</a>`).join('')}</nav></section>`
  return page({
    path: 'index.html',
    en,
    base,
    title: t('Eidos 编程语言', 'The Eidos programming language'),
    description,
    alternate: en ? '../index.html' : 'en/index.html',
    body: `<main id="main">${hero}${valley}${chords}${codeExamples(en)}${resources}</main>`,
  })
}

const chineseTopics = {
  入门: { compiler: '编译器与命令行', 'game-tui': '终端坦克大战', projects: '项目与依赖' },
  示例: { triangle: 'Direct3D 11', cornell: 'Cornell Box' },
  语言: { language: '函数、类型与模块', protocols: '协议与约束', macros: '宏与局部语法', arithmetic: '数值运算', parallel: '并行计算' },
  标准库: {
    api: '接口参考',
    text: 'UTF-8 文本',
    arrays: '数组',
    lists: '链表',
    files: '文件读写',
    parsers: '解析组合子',
    containers: '容器',
    records: '二进制编解码与数据验证',
    json: 'JSON',
    system: '系统与进程',
    time: '日期与时间',
  },
  原生开发: {
    'control-flow': 'LLVM 后端',
    bindgen: '生成 C 绑定',
    callbacks: 'C 回调',
    freestanding: '独立环境',
    'cross-linux': '交叉编译',
    ...(release ? {} : { benchmarks: '性能实验' }),
  },
}
const englishTopics = {
  'Getting started': {
    compiler: 'Compiler guide',
    projects: 'Projects and dependencies',
    bindgen: 'Generate C bindings',
    'cross-linux': 'Cross-compile for Linux',
  },
  Language: {
    language: 'Functions, types and modules',
    macros: 'Macros and reflection',
    arithmetic: 'Integer types and arithmetic',
    api: 'Standard library',
    records: 'Binary codecs and validation',
  },
  Examples: { 'game-tui': 'Ion Relay', triangle: 'Direct3D 11', cornell: 'Cornell Box' },
}

function createManual(en, topics) {
  const titles = Object.assign({}, ...Object.values(topics))
  const files = {}
  for (const id of Object.keys(titles)) {
    if (Object.hasOwn(exhibits, id)) {
      files[id] = `examples/${id}/README${en ? '.en' : ''}.md`
    } else if (!en && id === 'language') files[id] = 'design/language.md'
    else files[id] = `docs/${en ? 'en/' : ''}${id}.md`
  }
  const routes = new Map(Object.entries(files).map(([id, file]) => [file, id]))
  return { en, topics, titles, files, routes, prefix: en ? 'en/' : '', sources: new Set() }
}

const manuals = { zh: createManual(false, chineseTopics), en: createManual(true, englishTopics) }

function article(id, manual) {
  const { en, titles, files, topics, routes, sources } = manual
  const md = new MarkdownIt()
  const toc = []
  const seen = new Set()
  const tokens = md.parse(read(files[id]), {})
  for (const [i, tok] of tokens.entries()) {
    if (tok.type === 'heading_open') {
      const title = tokens[i + 1].content.replaceAll('`', '')
      const slug = title
        .toLowerCase()
        .replace(/[^\p{L}\p{N}\s_-]/gu, '')
        .replace(/\s+/g, '-')
      let key = slug,
        n = 0
      while (seen.has(key)) key = slug + '-' + ++n
      seen.add(key)
      tok.attrSet('id', key)
      if (tok.tag === 'h2') toc.push(`<a href="#${key}">${esc(title)}</a>`)
    }
    let skipLink = false
    for (const child of tok.children || []) {
      if (child.type === 'link_close' && skipLink) {
        child.hidden = true
        skipLink = false
      }
      if (child.type !== 'link_open') continue
      const href = child.attrGet('href')
      if (/^(?:https?:|#)/.test(href)) continue
      const [path, anchor] = href.split('#')
      const src = posix.join(posix.dirname(files[id]), decodeURIComponent(path))
      const slug = routes.get(src)
      if (slug) {
        child.attrSet('href', slug + '.html' + (anchor ? '#' + anchor : ''))
        continue
      }
      if (!publicSource.test(src) && !isEditorGuide(src)) {
        if (release) {
          child.hidden = true
          skipLink = true
          continue
        }
        if (!repositorySource.test(src)) throw Error('Unknown source ' + src)
      }
      if (fs.statSync(join(root, src)).isDirectory()) {
        child.attrSet('href', github + '/tree/main/' + src)
        continue
      }
      sources.add(src)
      let fragment = anchor
      if (anchor && src.endsWith('.md')) {
        const id = decodeURIComponent(anchor)
        const line = read(src).split('\n').findIndex((s) => {
          if (s.includes(`id="${id}"`)) return true
          if (!s.startsWith('#')) return false
          const title = s.replace(/^#+\s+/, '').toLowerCase()
          return title.replace(/[^\p{L}\p{N}\s_-]/gu, '').replace(/\s+/g, '-') === id
        })
        if (line >= 0) fragment = 'L' + (line + 1)
      }
      child.attrSet('href', '../source/' + src + '.html' + (fragment ? '#' + fragment : ''))
    }
  }
  md.renderer.rules.fence = (items, i) => {
    const { info, content } = items[i]
    const body = info === 'eidos' ? syntax(content) : esc(content)
    return `<div class="command">${copyButton(en)}<pre><code>${body}</code></pre></div>`
  }
  let content = md.renderer
    .render(tokens, md.options, {})
    .replaceAll('<table>', '<div class="table"><table>')
    .replaceAll('</table>', '</table></div>')
  if (id === 'game-tui') content = content.replace('</p>', () => '</p>' + gamePreview(en, true))
  const contents = en ? 'Contents' : '文档目录'
  const nav = Object.entries(topics)
    .map(
      ([name, list]) =>
        `<div><strong>${name}</strong>${Object.entries(list)
          .map(
            ([key, title]) => `<a href="${key}.html" ${key === id ? 'aria-current="page"' : ''}>${title}</a>`,
          )
          .join('')}</div>`,
    )
    .join('')
  const body = `<main class="wrap manual" id="main">
      <aside><button id="contents" aria-expanded="false" aria-controls="sidenav">${icon('book')}${contents}${icon('angle')}</button>
      <nav id="sidenav" aria-label="${contents}">${nav}</nav></aside>
      <article><div class="crumb">Eidos ${versionLabel(en)} ${icon('angle')} ${titles[id]}</div>${content}</article>
      <aside class="outline"><strong>${en ? 'On this page' : '本页目录'}</strong>${toc.join('')}</aside>
    </main>`
  return page({
    path: 'docs/' + id + '.html',
    en,
    base: en ? '../../' : '../',
    alternate: en
      ? '../../docs/' + id + '.html'
      : manuals.en.files[id] && '../en/docs/' + id + '.html',
    title: titles[id] + ' · Eidos',
    description: (en ? 'Eidos documentation · ' : 'Eidos 编程语言文档 · ') + titles[id],
    body,
    doc: true,
  })
}

// Old listing URLs may still be reachable after a guide drops a link.
// Only remove pages generated for this exact source path.
function pruneListings(prefix, sources, folder = '') {
  const base = prefix + 'source/'
  const directory = join(output, base, folder)
  if (!fs.lstatSync(directory, { throwIfNoEntry: false })?.isDirectory()) return
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const name = folder + entry.name
    if (entry.isDirectory()) {
      pruneListings(prefix, sources, name + '/')
    } else if (entry.isFile() && name.endsWith('.html') && !sources.has(name.slice(0, -5))) {
      const path = join(directory, entry.name)
      const page = fs.readFileSync(path, 'utf8')
      if (page.includes('<link rel="canonical" href="' + esc(canonical(base + name)) + '">') &&
          page.includes(' · Eidos</title>')) fs.unlinkSync(path)
    }
  }
}

function sourcePage(file, en) {
  const base = '../'.repeat(file.split('/').length + Number(en))
  const other = en ? manuals.zh : manuals.en
  const translated = isEditorGuide(file) ? editorGuide(!en) : file
  const alternate = other.sources.has(translated)
    ? base + other.prefix + 'source/' + translated + '.html'
    : undefined
  const lines = esc(read(file))
    .split('\n')
    .map((s, i) => `<span id="L${i + 1}">${s}</span>`)
    .join('\n')
  const body = `<main class="wrap source" id="main"><h1>${esc(file)}</h1><div class="command">${copyButton(en)}<pre><code>${lines}</code></pre></div></main>`
  return page({ path: 'source/' + file + '.html', en, alternate, base, title: file + ' · Eidos', description: 'Eidos · ' + file, body, doc: true })
}

function threads() {
  const curves = Array.from({ length: 110 }, (_, i) => {
    const t = i / 109
    return `<path d="M-40 ${288 + t * 185} C170 ${532 - t * 36} 340 ${508 + t * 30} 570 ${403 + t * 55} S960 ${32 + t * 70} 1155 ${68 + t * 105} S1355 ${18 + t * 277} 1500 ${130 + t * 205}"/>`
  })
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1440 520" preserveAspectRatio="none">
  <defs><linearGradient id="a" x2=".2" y2="1"><stop stop-color="#5adabf"/><stop offset=".63" stop-color="#178da7"/><stop offset="1" stop-color="#454da5"/></linearGradient></defs>
  <g fill="none" stroke="url(#a)" stroke-opacity=".65" stroke-width=".9">${curves.join('')}</g></svg>`
}

function playground(en) {
  const t = (zh, eng) => (en ? eng : zh)
  const base = en ? '../' : ''
  const examples = {
    main: 'square :: (x) => x * x;\n\nmain :: () {\n    xs := range(1, 9);\n    xs.map(square)\n}\n',
  }
  for (const { file } of samples) examples[file] = exampleSource(file)
  const options = samples
    .map(({ file, title }) => `<option id="${file}" value="${file}">${esc(title[Number(en)])}</option>`)
    .join('')
  const description = t(
    '浏览器正在使用旧版解释器。开发者可以用本地编译器访问文件、网络和本机接口，并且可以检查 IO.Clock 等细分效应。开发者需要使用 1.10.0 或后续版本的工具包才能派生 Binary 和 Validate。',
    'Code runs in this browser with an older interpreter. Use the local compiler for files, networking, native calls and effects such as IO.Clock. To derive Binary and Validate, use Eidos 1.10.0 or later.',
  )
  const body = `<main id="main" class="play">
    <div class="toolbar"><h1>Playground</h1>
      <select id="preset" aria-label="${t('选择示例', 'Examples')}"><option value="main">${t('我的程序', 'My program')}</option>${options}</select>
      <div class="tools-row">
        <button id="format">${t('格式化', 'Format')}</button>
        <button id="type">${t('查看类型', 'Type')}</button>
        <button id="share">${t('复制链接', 'Copy link')}</button>
        <button id="execute" title="Ctrl + Enter">${t('运行', 'Run')}</button>
      </div>
    </div>
    <div class="panes">
      <section><div class="pane-title"><span id="filename"></span><button id="reset">${t('重置', 'Reset')}</button><button id="save">${t('下载源码', 'Download')}</button></div>
        <div class="input"><pre aria-hidden="true" id="lines"></pre><pre aria-hidden="true" id="paint"></pre>
          <textarea id="source" maxlength="65536" autocorrect="off" autocomplete="off" autocapitalize="off" spellcheck="false" wrap="off" aria-label="${t('Eidos 源码', 'Eidos source')}"></textarea></div>
      </section>
      <section><div class="pane-title">${t('输出', 'Output')}<span id="status" role="status"></span></div>
        <pre id="output" data-hint="Ctrl + Enter" aria-live="polite"></pre>
      </section>
    </div>
    <div class="footnote">${description} <span>eidosc ${playgroundVersion} · WebAssembly</span></div>
    <script id="sources" type="application/json">${JSON.stringify(examples).replaceAll('<', '\\u003c')}</script>
    <script defer src="${base}assets/interpreter.js"></script><script defer src="${base}assets/playground.js"></script>
  </main>`
  return page({
    path: 'playground.html',
    en,
    base,
    doc: true,
    title: 'Eidos Playground',
    description,
    body,
    alternate: en ? '../playground.html' : 'en/playground.html',
  })
}

function build() {
  const engine = fs.readFileSync(join(root, 'website/data/interpreter.wasm.gz'))
  write('assets/interpreter.js', 'window.eidosInterpreter = "' + engine.toString('base64') + '"')
  write('playground.html', playground(false))
  write('en/playground.html', playground(true))
  write('assets/style.css', read('website/src/style.css') + '\n' + read('website/src/playground.css'))
  write('assets/threads.svg', threads())
  const assets = {
    'website/src/flow.js': 'flow.js',
    'website/src/site.js': 'site.js',
    'website/src/runner.cjs': 'runner.js',
    'website/src/playground.js': 'playground.js',
    'website/node_modules/@fontsource-variable/source-serif-4/files/source-serif-4-latin-standard-normal.woff2':
      'serif.woff2',
    'website/node_modules/@fontsource-variable/source-serif-4/LICENSE': 'serif-LICENSE.txt',
    'website/node_modules/@fontsource-variable/source-sans-3/files/source-sans-3-latin-wght-normal.woff2':
      'sans.woff2',
    'website/node_modules/@fontsource-variable/source-sans-3/LICENSE': 'sans-LICENSE.txt',
    'website/node_modules/@fontsource/ibm-plex-mono/files/ibm-plex-mono-latin-400-normal.woff2': 'mono.woff2',
    'website/node_modules/@fontsource/ibm-plex-mono/LICENSE': 'mono-LICENSE.txt',
  }
  for (const logo of ['eidos', 'eidos-dark', 'eidos-lockup', 'eidos-lockup-dark'])
    assets[`docs/brand/${logo}.svg`] = logo + '.svg'
  for (const [src, dest] of Object.entries(assets)) write('assets/' + dest, fs.readFileSync(join(root, src)))
  for (const [name, files] of Object.entries(exhibits)) {
    const bundle = {}
    for (const file of files) {
      const path = 'examples/' + name + '/' + file
      if (file !== 'README.md') manuals.en.sources.add(path)
      if (file !== 'README.en.md') manuals.zh.sources.add(path)
      bundle[name + '/' + file] = Buffer.from(read(path))
    }
    write('examples/' + name + '.zip', zipSync(bundle, { mtime: new Date(2000, 0, 1) }))
  }
  for (const name of ['triangle', 'cornell-wire', 'cornell-depth', 'cornell-light']) {
    write('demos/' + name + '.png', fs.readFileSync(join(root, 'docs/showcase', name + '.png')))
  }
  drawFrames(read, write)
  const gameFiles = Object.fromEntries(
    tankFiles.map((path) => ['ion-relay/' + path, Buffer.from(read(path))]),
  )
  write('examples/ion-relay.zip', zipSync(gameFiles, { mtime: new Date(2000, 0, 1) }))
  for (const name of demos) write('demos/' + name + '.eidos', read('website/demos/' + name + '.eidos'))
  write('index.html', homepage(false))
  write('en/index.html', homepage(true))
  write('examples.html', examplePage(false))
  write('en/examples.html', examplePage(true))
  for (const sample of samples) write('examples/' + sample.file + '.eidos', exampleSource(sample.file))
  let articles = 0
  let listings = 0
  for (const manual of Object.values(manuals)) {
    for (const id of Object.keys(manual.files)) {
      write(manual.prefix + 'docs/' + id + '.html', article(id, manual))
      articles++
    }
  }
  for (const { sources, prefix, en } of Object.values(manuals)) {
    pruneListings(prefix, sources)
    for (const file of sources) {
      write(prefix + 'source/' + file + '.html', sourcePage(file, en))
      listings++
    }
  }
  write('sitemap.xml', [
    '<?xml version="1.0" encoding="UTF-8"?>',
    '<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">',
    ...sitemap,
    '</urlset>',
    '',
  ].join('\n'))
  // Public IndexNow ownership proof scoped to the Eidos site.
  const indexNowKey = 'c2363564629b4344b5fa30dfe7f6e3e1'
  write(indexNowKey + '.txt', indexNowKey)
  write('.nojekyll', '')
  console.log(
    `Eidos ${version}: 2 homepages, 2 example pages, ${articles} guides, ${listings} source listings.`,
  )
}
build()
