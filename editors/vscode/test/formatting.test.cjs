const { test } = require('node:test')
const assert = require('node:assert/strict')
const { buildSync } = require('esbuild')
const { contributes } = require('../package.json')

const result = buildSync({
    entryPoints: [require.resolve('../src/formatting.ts')],
    bundle: true,
    format: 'cjs',
    write: false,
})
const mod = { exports: {} }
require('node:vm').runInNewContext(result.outputFiles[0].text, { module: mod })
const { formatEditor, formattingMiddleware, preferences } = mod.exports
const documentMethod = 'textDocument/formatting'
const rangeMethod = 'textDocument/rangeFormatting'
const onTypeMethod = 'textDocument/onTypeFormatting'

test('Eidos contributes document and selection commands without enabling format on save', () => {
    for (const command of ['eidos.formatDocument', 'eidos.formatSelection']) {
        const entry = contributes.commands.find((item) => item.command === command)
        assert.match(entry.enablement, /editorLangId == eidos/)
        assert.match(entry.enablement, /resourceScheme == file/)
        assert(contributes.menus['eidos.tools'].some((item) => item.command === command))
    }
    assert.equal(contributes.configurationDefaults['[eidos]']['editor.formatOnSave'], undefined)
    assert.equal(contributes.configurationDefaults['[eidos]']['editor.formatOnType'], undefined)
    for (const [key, value, min, max] of [
        ['align', true],
        ['maxPadding', 12, 0, 40],
        ['lineWidth', 100, 40, 240],
        ['indentWidth', 4, 1, 8],
    ]) {
        const setting = contributes.configuration.properties['eidos.format.' + key]
        assert.equal(setting.scope, 'language-overridable')
        assert.equal(setting.default, value)
        assert.equal(setting.minimum, min)
        assert.equal(setting.maximum, max)
    }
})

function settings(entries) {
    return {
        inspect(key) {
            return {
                defaultValue: contributes.configuration.properties['eidos.format.' + key].default,
                ...entries[key],
            }
        },
        get(key) {
            const {
                defaultValue,
                globalValue,
                workspaceValue,
                workspaceFolderValue,
                globalLanguageValue,
                workspaceLanguageValue,
                workspaceFolderLanguageValue,
            } = this.inspect(key)
            return (
                workspaceFolderLanguageValue ??
                workspaceLanguageValue ??
                globalLanguageValue ??
                workspaceFolderValue ??
                workspaceValue ??
                globalValue ??
                defaultValue
            )
        },
    }
}

test('only explicit, valid settings override the project, even at default values and boundaries', () => {
    const read = (entries) => ({ ...preferences(settings(entries)) })
    assert.deepEqual(read({}), {})
    assert.deepEqual(
        read({
            align: { globalValue: true, workspaceLanguageValue: false },
            maxPadding: { workspaceValue: 0 },
            lineWidth: { workspaceFolderValue: 120, workspaceFolderLanguageValue: 100 },
            indentWidth: { globalLanguageValue: 4 },
        }),
        { align: false, maxPadding: 0, lineWidth: 100, indentWidth: 4 },
    )
    for (const [key, min, max] of [
        ['maxPadding', 0, 40],
        ['lineWidth', 40, 240],
        ['indentWidth', 1, 8],
    ]) {
        for (const value of [min, max])
            assert.deepEqual(read({ [key]: { globalValue: value } }), { [key]: value })
        for (const value of [min - 1, max + 1, min + 0.5, String(max), NaN])
            assert.deepEqual(read({ [key]: { workspaceFolderValue: value } }), {})
    }
    assert.deepEqual(read({ align: { globalValue: 'false' } }), {})
})

test('client adds settings to all formatting requests without mutating standard options', async () => {
    const token = {}
    const options = Object.freeze({ tabSize: 2, insertSpaces: true, trimTrailingWhitespace: true })
    const range = { start: { line: 1, character: 2 }, end: { line: 3, character: 0 } }
    const { sendRequest } = formattingMiddleware(
        () => true,
        (uri) => (uri === 'file:///a.eidos' ? { align: false, maxPadding: 0 } : { indentWidth: 3 }),
    )
    for (const [type, uri, expected] of [
        [{ method: documentMethod }, 'file:///a.eidos', { align: false, maxPadding: 0 }],
        [rangeMethod, 'file:///b.eidos', { indentWidth: 3 }],
        [onTypeMethod, 'file:///b.eidos', { indentWidth: 3 }],
    ]) {
        const params = Object.freeze({
            textDocument: { uri },
            options,
            ...(type === rangeMethod ? { range } : {}),
            ...(type === onTypeMethod ? { position: range.start, ch: ';' } : {}),
        })
        const response = await sendRequest(type, params, token, async (method, sent, receivedToken) => {
            assert.equal(method, type)
            assert.equal(sent.textDocument, params.textDocument)
            assert.equal(sent.range, params.range)
            assert.equal(sent.position, params.position)
            assert.equal(sent.ch, params.ch)
            assert.equal(receivedToken, token)
            assert.deepEqual({ ...sent.options }, { ...options, eidos: expected })
            return 'ok'
        })
        assert.equal(response, 'ok')
    }
    assert.equal(options.eidos, undefined)
})

test('older servers, other methods, and unconfigured documents keep their original requests', async () => {
    const params = {
        textDocument: { uri: 'file:///file.eidos' },
        options: { tabSize: 4, insertSpaces: true },
    }
    const next = async (_, sent) => sent
    const unexpected = () => assert.fail('No preferences expected')
    const legacy = formattingMiddleware(() => false, unexpected)
    const client = formattingMiddleware(() => true, unexpected)
    const plain = formattingMiddleware(
        () => true,
        () => ({}),
    )
    assert.equal(await legacy.sendRequest(documentMethod, params, undefined, next), params)
    assert.equal(await client.sendRequest('textDocument/hover', params, undefined, next), params)
    assert.equal(await client.sendRequest('shutdown', undefined, undefined, next), undefined)
    assert.equal(await plain.sendRequest(rangeMethod, params, undefined, next), params)
})

function position(line, character) {
    return {
        line,
        character,
        isAfter(other) {
            return line > other.line || (line === other.line && character > other.character)
        },
    }
}

function fixture() {
    const selection = { isEmpty: false, start: position(1, 2), end: position(3, 0) }
    const document = { lineAt: (line) => ({ rangeIncludingLineBreak: { end: position(line + 1, 0) } }) }
    const applied = []
    const token = { isCancellationRequested: false }
    const editor = {
        document,
        selection,
        selections: [selection],
        options: { tabSize: 2, insertSpaces: true },
        async edit(callback) {
            callback({ replace: (range, newText) => applied.push({ range, newText }) })
            return true
        },
    }
    const edit = { range: { start: position(1, 0), end: position(3, 0) }, newText: 'formatted\r\n' }
    const provider = {
        provideDocumentRangeFormattingEdits(doc, range, options, cancellation) {
            assert.equal(doc, document)
            assert.equal(range, selection)
            assert.equal(cancellation, token)
            assert.deepEqual({ ...options }, editor.options)
            return [edit]
        },
        provideDocumentFormattingEdits(doc, options, cancellation) {
            assert.equal(doc, document)
            assert.equal(cancellation, token)
            assert.deepEqual({ ...options }, editor.options)
            return [edit]
        },
    }
    const requested = []
    const server = {
        getFeature(method) {
            requested.push(method)
            return { getProvider: () => provider }
        },
    }
    const run = (selectionOnly = true, current = () => true) =>
        formatEditor(server, editor, selectionOnly, token, current)
    return { run, requested, provider, editor, server, edit, applied, token }
}

test('commands use the chosen Eidos provider and accept edits up to the final selected line break', async () => {
    const { run, requested, applied, edit } = fixture()
    await run()
    await run(false)
    assert.deepEqual(requested, [rangeMethod, documentMethod])
    assert.deepEqual(applied, [edit, edit])
})

test('selection formatting never falls back to the whole file or writes outside selected lines', async () => {
    const { run, server, editor, edit, applied } = fixture()
    edit.range.start = position(0, 0)
    await assert.rejects(run(), /outside the selected lines/)
    edit.range.start = position(1, 0)
    edit.range.end = position(3, 1)
    await assert.rejects(run(), /outside the selected lines/)
    server.getFeature = () => ({ getProvider: () => undefined })
    await assert.rejects(run(), /cannot format a selection/)
    editor.selection.isEmpty = true
    await assert.rejects(run(), /Select one range/)
    editor.selection.isEmpty = false
    editor.selections.push(editor.selection)
    await assert.rejects(run(), /Select one range/)
    assert.deepEqual(applied, [])
})

test('late or cancelled formatting responses leave the current buffer untouched', async () => {
    const { run, provider, applied, edit, token } = fixture()
    let current = true
    provider.provideDocumentFormattingEdits = async () => {
        current = false
        return [edit]
    }
    await run(false, () => current)
    provider.provideDocumentRangeFormattingEdits = async () => {
        token.isCancellationRequested = true
        return [edit]
    }
    await run()
    assert.deepEqual(applied, [])
})
