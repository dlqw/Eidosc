'use strict'
const vscode = acquireVsCodeApi()
const get = (id) => document.getElementById(id)
const tree = get('tree')
const filter = get('filter')
let nodes = [],
    children = [],
    active = -1,
    serial,
    previousFile
let follow = true
const folded = new Set()
const rows = new Map()

function element(tag, className, text) {
    const el = document.createElement(tag)
    el.className = className
    el.textContent = text
    return el
}

function select(id, scroll) {
    rows.get(active)?.classList.remove('active')
    active = id
    const row = rows.get(id)
    if (!row) return
    row.classList.add('active')
    const n = nodes[id]
    get('detail').textContent = [n.kind, n.label, 'Ln ' + n.line, 'UTF-16 ' + n.start + '…' + n.end]
        .filter(Boolean)
        .join('   ·   ')
    if (scroll) row.scrollIntoView({ block: 'center', inline: 'nearest' })
}

function render() {
    rows.clear()
    const fragment = document.createDocumentFragment()
    const query = filter.value.toLowerCase().trim()
    const matches = new Set()
    if (query) {
        for (let i = nodes.length - 1; i >= 0; i--) {
            if ((nodes[i].kind + ' ' + nodes[i].label).toLowerCase().includes(query)) matches.add(i)
            if (matches.has(i)) matches.add(nodes[i].parent)
        }
    }
    const stack = [[0, 0]]
    while (stack.length && nodes.length) {
        const [id, depth] = stack.pop()
        if (query && !matches.has(id)) continue
        const n = nodes[id]
        const row = element('div', 'row', '')
        const indent = element('span', 'indent', '')
        indent.style.width = Math.min(depth, 40) * 17 + 'px'
        row.append(indent)
        const open = query || !folded.has(id)
        if (children[id].length) {
            const fold = element('button', 'fold', open ? '⌄' : '›')
            fold.setAttribute('aria-label', (open ? 'Collapse ' : 'Expand ') + n.kind + ' ' + n.label)
            fold.setAttribute('aria-expanded', String(Boolean(open)))
            fold.disabled = Boolean(query)
            fold.onclick = () => {
                if (open) folded.add(id)
                else folded.delete(id)
                render()
                rows.get(id)?.querySelector('button')?.focus({ preventScroll: true })
            }
            row.append(fold)
            if (open)
                for (let j = children[id].length - 1; j >= 0; j--) stack.push([children[id][j], depth + 1])
        } else row.append(element('span', 'fold', ''))
        const jump = element('button', 'jump', '')
        jump.append(
            element('span', 'kind ' + n.kind, n.kind),
            element('span', 'name', n.label),
            element('span', 'line', n.line),
        )
        jump.onclick = () => {
            select(id, false)
            vscode.postMessage({ id, serial })
        }
        row.append(jump)
        rows.set(id, row)
        fragment.append(row)
    }
    if (!rows.size) fragment.append(element('p', '', 'No matching nodes'))
    tree.replaceChildren(fragment)
    select(active, false)
}

filter.oninput = render
get('expand').onclick = () => {
    filter.value = ''
    folded.clear()
    render()
}
get('collapse').onclick = () => {
    filter.value = ''
    children[0]?.forEach((id) => folded.add(id))
    render()
}
get('follow').onclick = () => {
    follow = !follow
    get('follow').setAttribute('aria-pressed', String(follow))
}

window.addEventListener('message', ({ data }) => {
    if (data.error) {
        tree.textContent = data.error
        get('count').textContent = 'Unavailable'
        nodes = []
    } else if (data.snapshot) {
        if (previousFile !== data.file) {
            folded.clear()
            filter.value = ''
        }
        previousFile = data.file
        serial = data.serial
        nodes = data.snapshot.nodes
        nodes[0].label = data.file
        active = -1
        children = nodes.map(() => [])
        nodes.forEach((n, i) => {
            if (i) children[n.parent].push(i)
        })
        children.forEach((list) => list.sort((a, b) => nodes[a].start - nodes[b].start))
        const errors = data.snapshot.errors
        get('count').textContent =
            nodes.length +
            (nodes.length === 1 ? ' node' : ' nodes') +
            (errors ? ' · ' + errors + (errors === 1 ? ' error' : ' errors') : '')
        get('count').classList.toggle('error', errors > 0)
        get('detail').textContent = data.file + '   ·   v' + data.snapshot.version
        render()
    } else if (follow && data.cursor !== undefined && nodes.length && !filter.value) {
        let best = 0
        nodes.forEach((n, i) => {
            if (n.start <= data.cursor && (!best || n.start >= nodes[best].start)) best = i
        })
        if (!rows.has(best)) {
            for (let i = nodes[best].parent; i; i = nodes[i].parent) folded.delete(i)
            folded.delete(0)
            render()
        }
        if (best !== active) select(best, true)
    }
})
vscode.postMessage({ ready: true })
