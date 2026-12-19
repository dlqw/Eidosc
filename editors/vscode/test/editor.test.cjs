const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const { JSDOM } = require('jsdom')
const { Registry, INITIAL } = require('vscode-textmate')
const onig = require('vscode-oniguruma')
const { buildSync } = require('esbuild')

test('TextMate handles macro names, escapes, operators and comments inside strings', async () => {
    await onig.loadWASM(fs.readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm')))
    const registry = new Registry({
        onigLib: Promise.resolve(onig),
        loadGrammar: async () => require('../eidos.tmLanguage.json'),
    })
    const grammar = await registry.loadGrammar('source.eidos')
    const line = 'name :: (x) => @emit("a//b\\n", 1e-3); // end'
    const { tokens } = grammar.tokenizeLine(line, INITIAL)
    function scope(word) {
        const at = line.indexOf(word)
        return tokens.find((t) => t.startIndex <= at && t.endIndex > at).scopes.at(-1)
    }
    assert.match(scope('name'), /entity.name.function/)
    assert.match(scope('::'), /keyword.operator/)
    assert.match(scope('@emit'), /macro/)
    assert.match(scope('//b'), /string/)
    assert.match(scope('\\n'), /escape/)
    assert.match(scope('1e-3'), /numeric/)
    assert.match(scope('// end'), /comment/)

    function highlight(text, word) {
        const offset = text.indexOf(word)
        return grammar.tokenizeLine(text, INITIAL).tokens
            .find(t => t.startIndex <= offset && offset < t.endIndex).scopes
    }
    assert.match(highlight('Item :: alias(a) Option(a);', 'alias').at(-1), /storage.type.alias/)
    assert.match(highlight('alias :: (x) => x;', 'alias').at(-1), /entity.name.function/)
    assert.match(highlight('f"温度 {{室内}} {42}"', '{{').at(-1), /escape/)
    assert.match(highlight('f"温度 {{室内}} {42}"', '42').at(-1), /numeric/)
    assert.match(highlight('f"nested {f"inner {7}"}"', '7').at(-1), /numeric/)
    assert.match(highlight('(0 | 3) => true', '|').at(-1), /keyword.operator/)
    registry.dispose()
})

const nodes = [
    { parent: 0, kind: 'Program', label: '', start: 0, line: 1 },
    { parent: 0, kind: 'Union', label: 'Color', start: 0, line: 1 },
    { parent: 1, kind: 'Constructor', label: 'Red', arity: 0, start: 17, line: 1 },
    { parent: 1, kind: 'Constructor', label: 'Pair', arity: 2, start: 22, line: 1 },
    { parent: 0, kind: 'Module', label: 'Geo', start: 40, line: 2 },
    { parent: 4, kind: 'Protocol', label: 'Metric', start: 63, line: 3 },
    { parent: 5, kind: 'Method', label: 'distance', arity: 2, start: 96, line: 4 },
    { parent: 0, kind: 'Error', label: '<img src=x>', start: 120, line: 5 },
]

test('templates preserve constructor arity, nullary patterns, method names and module scope', () => {
    const result = buildSync({
        entryPoints: [require.resolve('../src/generate.ts')],
        bundle: true,
        format: 'cjs',
        write: false,
    })
    const mod = { exports: {} }
    require('node:vm').runInNewContext(result.outputFiles[0].text, { module: mod })
    const choices = mod.exports.generators(nodes)
    assert.equal(choices.length, 2)
    assert.match(choices[0].snippet, /\(Red\) => /)
    assert.match(choices[0].snippet, /\(Pair\(x1, x2\)\) => /)
    assert.match(choices[1].snippet, /impl Geo.Metric/)
    assert.match(choices[1].snippet, /distance :: \(x1, x2\) => /)
})

test('webview follows the cursor, folds, filters, escapes and jumps using snapshot IDs', () => {
    const dom = new JSDOM(
        '<span id="count"></span><input id="filter"><button id="expand"></button><button id="collapse"></button><button id="follow"></button><main id="tree"></main><footer id="detail"></footer>',
        { runScripts: 'outside-only' },
    )
    const { window } = dom
    const { document } = window
    const sent = []
    window.acquireVsCodeApi = () => ({ postMessage: (message) => sent.push(message) })
    window.HTMLElement.prototype.scrollIntoView = () => {}
    window.eval(fs.readFileSync(require.resolve('../media/tree.js'), 'utf8'))
    const send = (data) => window.dispatchEvent(new window.MessageEvent('message', { data }))
    send({ snapshot: { nodes, errors: 1, version: 1 }, file: 'sample.eidos', serial: 19 })
    const rows = () => document.querySelectorAll('.row')
    assert.equal(rows().length, nodes.length)
    assert(!document.querySelector('img'))
    assert.match(document.querySelector('#count').textContent, /1 errors?/)
    document.querySelector('#collapse').click()
    assert.equal(rows().length, 4)
    send({ cursor: 23 })
    assert.match(document.querySelector('.active').textContent, /Pair/)
    const input = document.querySelector('#filter')
    input.value = 'distance'
    input.dispatchEvent(new window.Event('input'))
    assert.equal(rows().length, 4)
    rows()[3].querySelector('.jump').click()
    assert.equal(sent.at(-1).serial, 19)
    assert.equal(sent.at(-1).id, 6)
    dom.window.close()
})
