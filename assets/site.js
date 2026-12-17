const el = (selector) => document.querySelector(selector)
const en = document.documentElement.lang === 'en'
const theme = el('#theme')
theme.onclick = () => {
  const root = document.documentElement
  root.dataset.theme = root.dataset.theme === 'dark' ? 'light' : 'dark'
  try {
    localStorage.setItem('eidos-theme', root.dataset.theme)
  } catch {}
}
function navigation(button) {
  const menu = document.getElementById(button.getAttribute('aria-controls'))
  const set = (open) => {
    button.setAttribute('aria-expanded', String(open))
    menu.classList.toggle('open', open)
  }
  button.onclick = () => set(!menu.classList.contains('open'))
  document.addEventListener('click', (e) => {
    if (!button.contains(e.target)) set(false)
  })
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && menu.classList.contains('open')) {
      set(false)
      button.focus()
    }
  })
}
navigation(el('#menu'))
if (el('#contents')) navigation(el('#contents'))

// File URLs may have distinct opaque origins, so browsers can ignore the download attribute.
if (location.protocol === 'file:') {
  document.querySelectorAll('a[download$=".eidos"]').forEach((link) => {
    const code = link.nextElementSibling?.content ?? link.closest('.listing').querySelector('code')
    link.href = URL.createObjectURL(new Blob([code.textContent], { type: 'text/plain;charset=utf-8' }))
  })
}

let timer
document.querySelectorAll('.copy').forEach((button) => {
  button.onclick = async () => {
    const code = button.closest('.listing,.command').querySelector('code')
    const notify = el('#notice')
    try {
      await navigator.clipboard.writeText(code.textContent.trimEnd())
      button.classList.add('copied')
      notify.textContent = en ? 'Copied to clipboard' : '代码已经复制到剪贴板。'
      setTimeout(() => button.classList.remove('copied'), 1600)
    } catch {
      const selection = window.getSelection()
      selection.selectAllChildren(code)
      notify.textContent = en
        ? 'Code selected. Use Ctrl+C or ⌘C.'
        : '代码已经选中，你可以按 Ctrl+C 或 ⌘C 复制。'
    }
    clearTimeout(timer)
    timer = setTimeout(() => (notify.textContent = ''), 2200)
  }
})

const links = Array.from(document.querySelectorAll('.index nav a'))
if (links.length) {
  const sections = links.map((link) => document.getElementById(link.hash.slice(1)))
  const language = el('.language')
  let current = -1
  const updateIndex = () => {
    const bottom = Math.ceil(scrollY + innerHeight) >= document.documentElement.scrollHeight
    const index = bottom
      ? sections.length - 1
      : Math.max(
          0,
          sections.findLastIndex((section) => section.getBoundingClientRect().top <= 150),
        )
    // A sticky header can scroll the page when its language link gets focus.
    // Keep an explicitly selected example while its heading is still in view.
    const selected = sections.find((section) => '#' + section.id === location.hash)
    const heading = selected?.querySelector('h2').getBoundingClientRect()
    language.hash =
      heading && heading.top < innerHeight && heading.bottom > 0
        ? location.hash
        : index || location.hash
          ? links[index].hash
          : ''
    if (index === current) return
    links[current]?.removeAttribute('aria-current')
    current = index
    links[index].setAttribute('aria-current', 'location')
  }
  window.addEventListener('scroll', updateIndex, { passive: true })
  window.addEventListener('resize', updateIndex)
  window.addEventListener('pageshow', updateIndex)
  window.addEventListener('hashchange', updateIndex)
  updateIndex()
}

function tankRenderer(figure) {
  const canvas = figure.querySelector('canvas')
  const ctx = canvas.getContext('2d')
  const frames = figure.querySelector('template').content.textContent.split('\n')
  const rgb = [0, 95, 135, 175, 215, 255]
  const palette = Array.from({ length: 256 }, (_, n) => {
    const i = n - 16
    const gray = 8 + 10 * (n - 232)
    return n >= 232
      ? `rgb(${gray} ${gray} ${gray})`
      : `rgb(${rgb[Math.floor(i / 36)]} ${rgb[Math.floor(i / 6) % 6]} ${rgb[i % 6]})`
  })
  ctx.font = 'bold 28px Consolas, monospace'
  ctx.textAlign = 'center'
  ctx.textBaseline = 'middle'
  let current = -1
  return (target) => {
    if (target < current) current = -1
    while (current < target) {
      const frame = frames[++current]
      // Each update contains a three-digit cell index and a six-digit u24 cell.
      for (let i = 0; i < frame.length; i += 9) {
        const index = parseInt(frame.slice(i, i + 3), 16)
        const cell = parseInt(frame.slice(i + 3, i + 9), 16)
        const x = (index % 80) * 18
        const y = Math.floor(index / 80) * 32
        ctx.fillStyle = palette[cell >> 16]
        ctx.fillRect(x, y, 18, 32)
        if ((cell & 255) !== 32) {
          ctx.fillStyle = palette[(cell >> 8) & 255]
          ctx.fillText(String.fromCharCode(cell & 255), x + 9, y + 16)
        }
      }
    }
  }
}

for (const input of document.querySelectorAll('.illustration input')) {
  const figure = input.closest('figure')
  const img = figure.querySelector('img')
  const output = figure.querySelector('output')
  const playback = figure.querySelector('.playback')
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)')
  const draw = figure.classList.contains('tanks') ? tankRenderer(figure) : null
  const period = Number(input.dataset.ms) || 1500
  const subject = {
    'set-valley': en ? 'sky animation' : '山景动画',
    'set-chords': en ? 'chord animation' : '圆周连线动画',
    'set-tanks': en ? 'game replay' : '对局回放',
  }[input.id]
  let paused = reducedMotion.matches
  let inView = false
  let pointer = null
  let direction = 1
  let resumeAt = 0
  let timeout

  function render() {
    if (draw) {
      draw(input.valueAsNumber)
      output.value = `${input.valueAsNumber + 1} / ${Number(input.max) + 1}`
    } else {
      const name = img.getAttribute('src').replace(/-\d+\.svg$/, `-${input.value}.svg`)
      if (name !== img.getAttribute('src')) img.src = name
      output.value = input.value + input.dataset.suffix
    }
    input.style.setProperty(
      '--position',
      ((input.valueAsNumber - input.min) / (input.max - input.min)) * 100 + '%',
    )
    input.setAttribute('aria-valuetext', output.value)
  }

  function schedule() {
    clearTimeout(timeout)
    if (paused || !inView || document.hidden || pointer !== null) return
    const last = input.value === input.max
    const delay = resumeAt ? Math.max(0, resumeAt - performance.now()) : draw && last ? 3000 : period
    timeout = setTimeout(() => {
      resumeAt = 0
      if (draw && last) input.value = input.min
      else {
        if (last) direction = -1
        if (input.value === input.min) direction = 1
        input.valueAsNumber += direction
      }
      render()
      schedule()
    }, delay)
  }

  function manualChange() {
    resumeAt = performance.now() + 5000
    render()
    schedule()
  }
  input.addEventListener('pointerdown', (event) => {
    if (!event.isPrimary) return
    pointer = event.pointerId
    clearTimeout(timeout)
  })
  function release(event) {
    if (event.pointerId !== pointer) return
    pointer = null
    manualChange()
  }
  window.addEventListener('pointerup', release)
  window.addEventListener('pointercancel', release)
  input.addEventListener('click', manualChange)
  input.addEventListener('input', manualChange)
  input.addEventListener('change', manualChange)

  function setPaused(value) {
    paused = value
    playback.dataset.paused = String(paused)
    const action = en ? (paused ? 'Play ' : 'Pause ') : paused ? '播放' : '暂停'
    playback.title = playback.ariaLabel = action + subject
    schedule()
  }
  playback.onclick = () => {
    resumeAt = 0
    setPaused(!paused)
  }
  reducedMotion.addEventListener('change', () => setPaused(reducedMotion.matches))
  document.addEventListener('visibilitychange', schedule)
  new IntersectionObserver((entries) => {
    inView = entries.at(-1).isIntersecting
    schedule()
  }).observe(figure)
  setPaused(paused)
  figure.hidden = false
  playback.hidden = false
  render()
}

function setupExamples(reader) {
  const tabs = [...reader.querySelectorAll('[role=tab]')]
  const list = reader.querySelector('[role=tablist]')
  const fadeEdges = () => {
    list.classList.toggle('more-left', list.scrollLeft > 1)
    list.classList.toggle('more-right', list.scrollLeft + list.clientWidth < list.scrollWidth - 1)
  }
  list.addEventListener('scroll', fadeEdges, { passive: true })
  new ResizeObserver(fadeEdges).observe(list)
  const detail = reader.querySelector('.details')
  const run = reader.querySelector('.run')
  const output = reader.querySelector('.stdout')
  const result = reader.querySelector('samp')
  const close = output.querySelector('button')
  const language = el('.language')
  let selected
  function hideOutput() {
    output.hidden = true
    result.textContent = ''
  }
  function select(tab, focus = false) {
    selected = tab
    for (const item of tabs) {
      const active = item === tab
      item.tabIndex = active ? 0 : -1
      item.setAttribute('aria-selected', String(active))
      document.getElementById(item.getAttribute('aria-controls')).inert = !active
    }
    detail.href = tab.href
    hideOutput()
    if (focus) {
      tab.focus({ preventScroll: true })
      const anchor = '#' + tab.getAttribute('aria-controls')
      history.replaceState(null, '', anchor)
      language.hash = anchor
    }
    const delta = tab.offsetLeft - (list.clientWidth - tab.offsetWidth) / 2
    list.scrollLeft = delta
  }
  function restore() {
    const tab = tabs.find((item) => '#' + item.getAttribute('aria-controls') === location.hash)
    if (tab) select(tab)
    language.hash = tab || location.hash === '#code' ? location.hash : ''
  }
  for (const [i, tab] of tabs.entries()) {
    tab.addEventListener('click', (event) => {
      if (event.ctrlKey || event.metaKey || event.altKey || event.shiftKey) return
      event.preventDefault()
      if (tab !== selected) select(tab, true)
    })
    tab.addEventListener('keydown', (event) => {
      const next = { ArrowLeft: i - 1, ArrowRight: i + 1, Home: 0, End: tabs.length - 1, ' ': i }[event.key]
      if (next === undefined) return
      event.preventDefault()
      select(tabs[(next + tabs.length) % tabs.length], true)
    })
  }
  run.onclick = async () => {
    const origin = selected
    if (run.getAttribute('aria-busy') === 'true') return
    run.setAttribute('aria-busy', 'true')
    try {
      const bytes = document.getElementById(origin.getAttribute('aria-controls')).dataset.wasm
      const text = await runEidosExample(bytes)
      if (origin !== selected) return
      result.textContent = text
    } catch {
      if (origin !== selected) return
      result.textContent = en
        ? 'WebAssembly could not run here. Open the example guide to see the output.'
        : '浏览器未能运行 WebAssembly。你可以打开示例详解查看输出。'
    } finally {
      run.removeAttribute('aria-busy')
    }
    output.hidden = false
    if (output.getBoundingClientRect().bottom > innerHeight) output.scrollIntoView({ block: 'nearest' })
  }
  close.onclick = () => {
    hideOutput()
    run.focus({ preventScroll: true })
  }
  select(tabs[0])
  restore()
  window.addEventListener('hashchange', restore)
}
if (el('.reader')) setupExamples(el('.reader'))

const passes = document.querySelectorAll('[data-pass]')
for (const choice of passes) {
  choice.onclick = () => {
    for (const item of passes) {
      item.setAttribute('aria-pressed', String(item === choice))
      document.getElementById('pass-' + item.dataset.pass).hidden = item !== choice
    }
  }
}
