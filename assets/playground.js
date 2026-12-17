;(() => {
  const $ = (id) => document.getElementById(id)
  const en = document.documentElement.lang === 'en'
  const t = (z, e) => (en ? e : z)
  const examples = JSON.parse($('sources').textContent)
  const editor = $('source')
  const output = $('output')
  const preset = $('preset')
  const drafts = new Map()
  let worker, timer, current
  function workerMain() {
    self.onmessage = async ({ data: { source, mode, packed } }) => {
      try {
        const bytes = Uint8Array.from(atob(packed), (c) => c.charCodeAt(0))
        const stream = new Blob([bytes]).stream().pipeThrough(new DecompressionStream('gzip'))
        const { instance } = await WebAssembly.instantiate(await new Response(stream).arrayBuffer())
        const api = instance.exports
        const code = new TextEncoder().encode(source)
        const input = api.input_bytes(code.length)
        new Uint8Array(api.memory.buffer, input, code.length).set(code)
        const n = api.evaluate(mode)
        if (n > 1024 * 1024) return postMessage({ large: true })
        const text = new TextDecoder().decode(new Uint8Array(api.memory.buffer, api.output_bytes(), n))
        postMessage(JSON.parse(text))
      } catch {
        postMessage({ failed: true })
      }
    }
  }
  const runner = URL.createObjectURL(
    new Blob(['(' + workerMain.toString() + ')()'], { type: 'text/javascript' }),
  )
  function stop() {
    worker?.terminate()
    worker = null
    clearTimeout(timer)
    $('execute').textContent = t('运行', 'Run')
    $('execute').classList.remove('busy')
    $('type').disabled = $('format').disabled = false
  }
  function result(text, error = false) {
    output.textContent = text
    output.classList.toggle('failed', error)
    $('status').textContent = error ? t('错误', 'Error') : ''
  }
  function run(mode) {
    if (worker) {
      stop()
      result(t('运行已停止。', 'Stopped.'))
      return
    }
    if (editor.value.length > 65536)
      return result(t('源码超过了长度限制。', 'Source exceeds the length limit.'), true)
    const task = (worker = new Worker(runner))
    $('execute').textContent = t('停止', 'Stop')
    $('execute').classList.add('busy')
    $('type').disabled = $('format').disabled = true
    $('status').textContent = t('正在处理…', 'Working…')
    const failed = () => {
      if (worker !== task) return
      stop()
      result(
        t(
          '浏览器无法完成这次计算。请检查递归深度和内存用量。',
          'The browser could not finish this operation. Check recursion depth and memory use.',
        ),
        true,
      )
    }
    task.onerror = failed
    task.onmessage = ({ data }) => {
      if (worker !== task) return
      if (data.failed) return failed()
      stop()
      if (data.large) return result(t('输出超过了 1 MiB。', 'Output exceeds 1 MiB.'), true)
      if (data.ok && mode === 1) {
        editor.value = data.text
        paint()
        result(t('代码已格式化。', 'Formatted.'))
      } else result(data.text.trimEnd(), !data.ok)
    }
    timer = setTimeout(() => {
      stop()
      result(t('程序运行超过了 10 秒，浏览器已停止执行。', 'Execution stopped after 10 seconds.'), true)
    }, 10000)
    task.postMessage({ mode, source: editor.value, packed: window.eidosInterpreter })
  }

  function sync() {
    $('paint').scrollTop = $('lines').scrollTop = editor.scrollTop
    $('paint').scrollLeft = editor.scrollLeft
  }
  function paint() {
    const src = editor.value
    $('lines').textContent = src
      .split('\n')
      .map((_, i) => i + 1)
      .join('\n')
    const tokens =
      /\/\/[^\n]*|"(?:\\.|[^"\\])*"|@\w+|\b(?:if|else|fn|match|union|orelse|pub|true|false|macro|quote)\b|\b\d+(?:\.\d+)?\b|\b\w+(?=\s*(?:\(|::))|::|:=|=>|->|<-/g
    const parts = []
    let end = 0
    for (const match of src.matchAll(tokens)) {
      parts.push(src.slice(end, match.index))
      const span = document.createElement('span')
      const token = match[0]
      span.className = /^\/\//.test(token)
        ? 'comment'
        : /^["0-9]/.test(token)
          ? 'value'
          : /^[@]|^(?:if|else|fn|match|union|orelse|pub|true|false|macro|quote)$/.test(token)
            ? 'key'
            : /^\w/.test(token)
              ? 'fn'
              : 'op'
      span.textContent = token
      parts.push(span)
      end = match.index + token.length
    }
    parts.push(src.slice(end) + '\n')
    $('paint').replaceChildren(...parts)
    sync()
  }
  function select(name, shared) {
    stop()
    if (current) drafts.set(current, editor.value)
    if (shared !== undefined) drafts.set('main', shared)
    current = preset.value = name
    editor.value = drafts.get(name) ?? examples[name]
    $('filename').textContent = name + '.eidos'
    editor.scrollTop = editor.scrollLeft = 0
    paint()
    result('')
    const language = document.querySelector('.language')
    language.hash = location.hash
  }
  function openHash() {
    const key = location.hash.slice(1)
    if (key.startsWith('source=')) {
      try {
        const shared = decodeURIComponent(key.slice(7))
        if (shared.length <= 65536) return select('main', shared)
      } catch {}
      select('main')
      return result(t('链接中的代码无效或过长。', 'Invalid or oversized source link.'), true)
    }
    select(Object.hasOwn(examples, key) ? key : 'main')
  }
  editor.oninput = () => {
    stop()
    paint()
    result('')
    document.querySelector('.language').hash = 'source=' + encodeURIComponent(editor.value)
  }
  editor.onscroll = sync
  editor.onkeydown = (e) => {
    if ((e.ctrlKey || e.metaKey) && e.key === 'Enter') {
      e.preventDefault()
      run(0)
    }
    if (e.key === 'Tab' && !e.shiftKey) {
      e.preventDefault()
      editor.setRangeText('    ', editor.selectionStart, editor.selectionEnd, 'end')
      editor.oninput()
    }
  }
  preset.onchange = () => {
    location.hash = preset.value
  }
  $('execute').onclick = () => run(0)
  $('type').onclick = () => run(2)
  $('format').onclick = () => run(1)
  $('reset').onclick = () => {
    if (
      editor.value !== examples[current] &&
      !confirm(t('要恢复原始示例吗？当前修改会丢失。', 'Reset this example and discard changes?'))
    )
      return
    editor.value = examples[current]
    editor.oninput()
  }
  $('share').onclick = async () => {
    const url = new URL(location.href)
    url.hash = 'source=' + encodeURIComponent(editor.value)
    try {
      await navigator.clipboard.writeText(url.href)
      $('status').textContent = t('已复制链接', 'Link copied')
    } catch {
      prompt(t('复制链接', 'Copy link'), url.href)
    }
  }
  $('save').onclick = () => {
    const link = document.createElement('a')
    link.href = URL.createObjectURL(new Blob([editor.value], { type: 'text/plain;charset=utf-8' }))
    link.download = current + '.eidos'
    link.click()
    setTimeout(() => URL.revokeObjectURL(link.href), 1000)
  }
  addEventListener('hashchange', openHash)
  openHash()
})()
