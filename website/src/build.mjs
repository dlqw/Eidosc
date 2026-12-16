import fs from 'node:fs'
import { join, posix } from 'node:path'
import { drawFrames } from './art.mjs'
import { demos } from './demo-data.mjs'
import { programs, digest, sourcePath } from './programs.mjs'
import MarkdownIt from 'markdown-it'
import { zipSync } from 'fflate'
const root = join(import.meta.dirname, '../..')
const read = (path) => fs.readFileSync(join(root, path), 'utf8').replaceAll('\r\n', '\n')
const version = read('Cargo.toml').match(/^version = "([^"]+)"/m)[1]
function write(path, content) {
  const file = join(root, 'website/dist', path)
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

function page({ en = false, base = '', title, description, body, alternate, doc = false }) {
  const t = (zh, eng) => (en ? eng : zh)
  const home = base + (en ? 'en/' : '') + 'index.html'
  const site = base + 'assets/'
  const nav = [
    [base + (en ? 'en/' : '') + 'examples.html', t('示例', 'Examples')],
    [base + 'docs/compiler.html', t('文档', 'Documentation')],
    [base + 'docs/api.html', t('标准库', 'Standard library')],
  ]
  const brand = `<a class="brand" href="${home}" aria-label="Eidos"><img class="day" alt="Eidos" src="${site}eidos-lockup.svg"><img class="night" alt="Eidos" src="${site}eidos-lockup-dark.svg"></a>`
  return `<!doctype html>
<html data-theme="dark" lang="${en ? 'en' : 'zh-CN'}"><head>
<meta charset="UTF-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)}</title><meta name="description" content="${esc(description)}">
<link rel="icon" href="${site}eidos.svg" type="image/svg+xml">
<link rel="icon" href="${site}eidos-dark.svg" type="image/svg+xml" media="(prefers-color-scheme:dark)">
${alternate ? `<link rel="alternate" hreflang="${en ? 'zh-CN' : 'en'}" href="${alternate}">` : ''}
<script>try{const t=localStorage.getItem('eidos-theme');if(t==='light')document.documentElement.dataset.theme='light'}catch{}</script>
<link rel="stylesheet" href="${site}style.css">${doc ? '' : `<script defer src="${site}runner.js"></script>`}<script defer src="${site}site.js"></script>${doc ? '' : `<script defer src="${site}flow.js"></script>`}
</head><body${doc ? ' class="docs"' : ''}>
<a class="skip" href="#main">${t('跳到正文', 'Skip to content')}</a>
<header><div class="wrap navbar">
  ${brand}
  <nav id="nav" aria-label="${t('主导航', 'Main navigation')}">${nav.map(([href, label]) => `<a href="${href}">${label}</a>`).join('')}</nav>
  <div class="tools">
    <a class="language" href="${alternate || base + 'en/index.html'}" aria-label="${t('English', '简体中文')}">${t('EN', '中文')}</a>
    <button id="theme" aria-label="${t('切换深浅主题', 'Toggle color theme')}">${icon('sun')}${icon('moon')}</button>
    <a class="repo" href="${github}" aria-label="GitHub">${icon('github')}</a>
    <button id="menu" aria-controls="nav" aria-expanded="false" aria-label="${t('导航菜单', 'Menu')}">${icon('menu')}${icon('close')}</button>
  </div>
</div></header>
${body}
<footer><div class="wrap">${brand}<span>eidosc ${version}</span><a href="${github}/issues">${t('反馈问题', 'Report an issue')}${icon('out')}</a><a href="#main">${t('回到顶部', 'Back to top')}</a></div></footer>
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
    <figcaption><a href="${src}" download="${name}" title="${title}" aria-label="${title}">${name}${icon('download')}</a>${copyButton(en)}</figcaption>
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
  'tests/game_tui.rs',
]
const tankReplay = read('website/data/tanks.txt').trimEnd().split('\n')
const [cols, rows, ms] = tankReplay.shift().split(' ').map(Number)

function gamePreview(en, guide = false) {
  const base = guide || en ? '../' : ''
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
    ${guide ? '' : `<a href="${base}docs/game-tui.html">${en ? 'Game tutorial (Chinese)' : '阅读游戏教程'}${icon('angle')}</a>`}
    <a href="${base}source/examples/tanks/main.eidos.html">${en ? 'View main.eidos' : '查看 main.eidos'}</a>
    <a href="${base}examples/ion-relay.zip" download="ion-relay.zip">${icon('download')}${en ? 'Download game and TUI source' : '下载游戏和框架源码'}</a>
  </div>`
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
    en,
    doc: true,
    base: en ? '../' : '',
    alternate: en ? '../examples.html' : 'en/examples.html',
    title: title + ' · Eidos',
    description: en
      ? 'Complete Eidos programs with source files and output.'
      : '你可以在这里阅读和下载完整的 Eidos 程序，并查看每个程序的输出。',
    body: `<main id="main" class="wrap collection">
      <div class="index"><h1>${title}</h1><nav aria-label="${title}"><a href="#tanks">${en ? 'Terminal game' : '终端坦克大战'}</a>${links}</nav></div>
      <div class="chapters">${game}${chapters}</div>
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
  const guides = [
    ['compiler', '入门指南', 'Getting started'],
    ['game-tui', '终端坦克大战', 'Terminal tank game'],
    ['protocols', '协议与约束', 'Protocols and constraints'],
    ['projects', '项目与依赖', 'Projects and dependencies'],
    ['api', '标准库参考', 'Standard library'],
    ['macros', '宏和反射', 'Macros and reflection'],
    ['control-flow', 'LLVM 后端', 'LLVM backend'],
    ['parallel', '并行计算', 'Parallelism'],
    ['benchmarks', '性能实验', 'Benchmarks'],
  ]
  const resources = `<section class="wrap spread resources"><h2>${t('文档', 'Guides in Chinese')}</h2>
  <nav aria-label="${t('文档索引', 'Guides')}">${guides.map(([path, z, e]) => `<a href="${base}docs/${path}.html">${t(z, e)}</a>`).join('')}</nav></section>`
  return page({
    en,
    base,
    title: t('Eidos 编程语言', 'The Eidos programming language'),
    description,
    alternate: en ? '../index.html' : 'en/index.html',
    body: `<main id="main">${hero}${valley}${chords}${codeExamples(en)}${resources}</main>`,
  })
}

const topics = {
  入门: { compiler: '编译器与命令行', 'game-tui': '终端坦克大战', projects: '项目与依赖' },
  语言: { protocols: '协议与约束', macros: '宏与局部语法', arithmetic: '数值运算', parallel: '并行计算' },
  标准库: {
    api: '接口参考',
    text: 'UTF-8 文本',
    arrays: '数组',
    lists: '链表',
    files: '文件读写',
    parsers: '解析组合子',
    containers: '容器',
    json: 'JSON',
    system: '系统与进程',
    time: '日期与时间',
  },
  原生开发: {
    'control-flow': 'LLVM 后端',
    callbacks: 'C 回调',
    freestanding: '独立环境',
    'cross-linux': '交叉编译',
    benchmarks: '性能实验',
  },
}
const guides = Object.assign({}, ...Object.values(topics))
const linkedSources = new Set()

function article(id) {
  const md = new MarkdownIt()
  const toc = []
  const seen = new Set()
  const tokens = md.parse(read(`docs/${id}.md`), {})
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
    for (const child of tok.children || []) {
      if (child.type !== 'link_open') continue
      const href = child.attrGet('href')
      if (/^(?:https?:|#)/.test(href)) continue
      const [path, anchor] = href.split('#')
      const src = posix.normalize('docs/' + decodeURIComponent(path))
      const slug = src.slice(5, -3)
      if (src === `docs/${slug}.md` && Object.hasOwn(guides, slug)) {
        child.attrSet('href', slug + '.html' + (anchor ? '#' + anchor : ''))
        continue
      }
      if (
        !/^(?:(?:src|examples|packages|tests|runtime|stdlib|benchmarks|design)\/|(?:build\.rs|Cargo\.lock|tasklist\.md)$)/.test(
          src,
        )
      )
        throw Error('Unknown source ' + src)
      linkedSources.add(src)
      child.attrSet('href', '../source/' + src + '.html' + (anchor ? '#' + anchor : ''))
    }
  }
  md.renderer.rules.fence = (items, i) => {
    const { info, content } = items[i]
    const body = info === 'eidos' ? syntax(content) : esc(content)
    return `<div class="command">${copyButton(false)}<pre><code>${body}</code></pre></div>`
  }
  let content = md.renderer
    .render(tokens, md.options, {})
    .replaceAll('<table>', '<div class="table"><table>')
    .replaceAll('</table>', '</table></div>')
  if (id === 'game-tui') content = content.replace('</p>', () => '</p>' + gamePreview(false, true))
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
      <aside><button id="contents" aria-expanded="false" aria-controls="sidenav">${icon('book')}文档目录${icon('angle')}</button>
      <nav id="sidenav" aria-label="文档目录">${nav}</nav></aside>
      <article><div class="crumb">Eidos ${version} ${icon('angle')} ${guides[id]}</div>${content}</article>
      <aside class="outline"><strong>本页目录</strong>${toc.join('')}</aside>
    </main>`
  return page({
    base: '../',
    title: guides[id] + ' · Eidos',
    description: 'Eidos 编程语言文档 · ' + guides[id],
    body,
    doc: true,
  })
}

function sourcePage(file) {
  const base = '../'.repeat(file.split('/').length)
  const lines = esc(read(file))
    .split('\n')
    .map((s, i) => `<span id="L${i + 1}">${s}</span>`)
    .join('\n')
  const body = `<main class="wrap source" id="main"><h1>${esc(file)}</h1><div class="command">${copyButton(false)}<pre><code>${lines}</code></pre></div></main>`
  return page({ base, title: file + ' · Eidos', description: 'Eidos · ' + file, body, doc: true })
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

function build() {
  write('assets/threads.svg', threads())
  const assets = {
    'website/src/flow.js': 'flow.js',
    'website/src/site.js': 'site.js',
    'website/src/runner.cjs': 'runner.js',
    'website/src/style.css': 'style.css',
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
  for (const id of Object.keys(guides)) write('docs/' + id + '.html', article(id))
  for (const file of linkedSources) write('source/' + file + '.html', sourcePage(file))
  write('.nojekyll', '')
  console.log(
    `Eidos ${version}: 2 homepages, 2 example pages, ${Object.keys(guides).length} guides, ${linkedSources.size} source listings.`,
  )
}
build()
