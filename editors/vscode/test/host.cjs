// Run through VS Code's --extensionTestsPath with an isolated user-data-dir.
const vs = require('vscode')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const { execFileSync } = require('node:child_process')
const path = require('node:path')
const execute = vs.commands.executeCommand
const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

exports.run = async function () {
    const extension = vs.extensions.getExtension('dlqw.eidos-ide')
    assert(extension)
    const folder = fs.mkdtempSync(path.join(process.env.TEMP || require('node:os').tmpdir(), 'eidos-host-'))
    const file = path.join(folder, 'scratch.eidos')
    const library = path.join(folder, 'library.eidos')
    const project = path.join(folder, 'helloworld')
    const sdk = path.join(extension.extensionPath, 'dist', 'sdk')
    const exe = path.join(sdk, 'bin', process.platform === 'win32' ? 'eidosc.exe' : 'eidosc')
    fs.writeFileSync(library, 'main :: () => (Array.get(Array.reverse([42]), 0), Some(42));')
    fs.writeFileSync(file, '// 中文 🌙\r\ninc :: (x) => x + 1;\r\nmain :: () {inc(41)}')
    try {
        const doc = await vs.workspace.openTextDocument(file)
        assert.equal(doc.languageId, 'eidos')
        const editor = await vs.window.showTextDocument(doc)
        await extension.activate()
        const uri = doc.uri
        const at = new vs.Position(2, 14)
        const completion = await execute('vscode.executeCompletionItemProvider', uri, at)
        assert(
            completion.items.some((c) => c.label === 'inc'),
            'completion',
        )
        const defs = await execute('vscode.executeDefinitionProvider', uri, at)
        assert.equal(defs[0].range.start.line, 1)
        execFileSync(exe, ['new', project, '--with-tests'], { cwd: folder, windowsHide: true })
        const hello = await vs.workspace.openTextDocument(path.join(project, 'src', 'main.eidos'))
        const example = await vs.workspace.openTextDocument(library)
        for (const [document, word, source] of [
            [hello, 'Console', 'stdlib/system.eidos'],
            [hello, 'writeText', 'stdlib/system.eidos'],
            [example, 'reverse', 'stdlib/array.eidos'],
            [example, 'get', 'src/builtins.txt'],
            [example, 'Some', 'src/prelude.eidos'],
        ]) {
            const pos = document.positionAt(document.getText().indexOf(word) + 1)
            const locations = await execute('vscode.executeDefinitionProvider', document.uri, pos)
            assert.equal(locations.length, 1, word)
            const { uri: target, range } = locations[0]
            assert.equal(target.scheme, 'file')
            const expected = path.join(process.env.EIDOS_TEST_LIBRARY || sdk, source)
            assert.equal(fs.realpathSync.native(target.fsPath), fs.realpathSync.native(expected))
            const line = fs.readFileSync(expected, 'utf8').split(/\r?\n/)[range.start.line]
            assert.equal(line.slice(range.start.character, range.end.character), word)
        }
        const hover = await execute('vscode.executeHoverProvider', uri, at)
        assert(hover.length)
        const format = await execute('vscode.executeFormatDocumentProvider', uri, {
            tabSize: 4,
            insertSpaces: true,
        })
        assert(format.length)
        let formatted = doc.getText()
        for (const edit of format.sort((a, b) => b.range.start.compareTo(a.range.start))) {
            formatted =
                formatted.slice(0, doc.offsetAt(edit.range.start)) +
                edit.newText +
                formatted.slice(doc.offsetAt(edit.range.end))
        }
        assert.match(formatted, /\{\s+inc\(41\)\s+\}/)
        const semantic = await execute('vscode.provideDocumentSemanticTokens', uri)
        assert(semantic.data.length > 0)
        const hints = await execute(
            'vscode.executeInlayHintProvider',
            uri,
            new vs.Range(new vs.Position(0, 0), doc.lineAt(2).range.end),
        )
        assert(hints.length)
        const rename = await execute('vscode.executeDocumentRenameProvider', uri, at, 'increment')
        assert.equal(rename.get(uri).length, 2)
        async function taskResult(action) {
            let timer, listener
            try {
                return await new Promise((resolve, reject) => {
                    timer = setTimeout(() => reject(Error('Eidos ' + action + ' did not finish')), 25000)
                    listener = vs.tasks.onDidEndTaskProcess((event) => {
                        const { source, definition } = event.execution.task
                        if (source === 'Eidos' && definition.action === action) resolve(event.exitCode)
                    })
                    // The shared compiler returns a status without starting a task process.
                    execute('eidos.' + action).then((status) => {
                        if (Number.isInteger(status)) resolve(status)
                    }, reject)
                })
            } finally {
                clearTimeout(timer)
                listener?.dispose()
            }
        }
        assert.equal(await taskResult('check'), 0)
        await vs.window.showTextDocument(doc)
        await execute('eidos.tree')
        await delay(900)
        assert(vs.window.tabGroups.all.some((g) => g.tabs.some((t) => t.label.includes('Syntax'))))
        await editor.edit((e) => e.delete(new vs.Range(2, 19, 2, 20)))
        async function waitFor(predicate) {
            for (let i = 0; i < 100; i++) {
                if (predicate()) return
                await delay(100)
            }
            assert.fail('Timed out with diagnostics ' + JSON.stringify(vs.languages.getDiagnostics(uri)))
        }
        await waitFor(() => vs.languages.getDiagnostics(uri).some((d) => d.source === 'eidosc'))
        const actions = await execute(
            'vscode.executeCodeActionProvider',
            uri,
            doc.lineAt(2).range,
            'quickfix',
        )
        assert(
            actions.some((a) => a.edit),
            'quick fix',
        )
        await execute('eidos.fix')
        await waitFor(() => doc.getText().endsWith('}'))
        await waitFor(() => vs.languages.getDiagnostics(uri).length === 0)
        await execute('eidos.restart')
        assert((await execute('vscode.executeDefinitionProvider', uri, at)).length)
        // Exercise VS Code's real snippet parser, including linked tab stops,
        // then pass the default expansion through the bundled Eidos parser.
        const root = extension.extensionPath
        const snippets = JSON.parse(fs.readFileSync(path.join(root, 'snippets.json'), 'utf8'))
        const template = path.join(folder, 'template.eidos')
        try {
            for (const snippet of Object.values(snippets)) {
                const all = new vs.Range(0, 0, doc.lineCount, 0)
                await editor.insertSnippet(
                    new vs.SnippetString(snippet.body.join('\n')),
                    doc.validateRange(all),
                )
                let text = doc.getText()
                if (['let', 'bind'].includes(snippet.prefix)) text = 'main :: () { ' + text + ' value }'
                if (['fn', 'do'].includes(snippet.prefix)) text = 'main :: () { ' + text + ' }'
                fs.writeFileSync(template, text)
                execFileSync(exe, ['fmt', template, '--stdout'])
            }
        } finally {
            if (fs.existsSync(template)) fs.unlinkSync(template)
        }
        await execute('workbench.action.revertAndCloseActiveEditor')
        await vs.window.showTextDocument(hello)
        assert.equal(await taskResult('test'), 0)
        for (const [name, source] of [
            ['Console.writeText', 'stdlib/system.eidos'],
            ['Array.get', 'src/builtins.txt'],
            ['Some', 'src/prelude.eidos'],
        ]) {
            const location = await execute('eidos.library', name)
            assert(location, name)
            const expected = path.join(process.env.EIDOS_TEST_LIBRARY || sdk, source)
            assert.equal(fs.realpathSync.native(location.uri.fsPath), fs.realpathSync.native(expected))
            const opened = vs.window.activeTextEditor
            assert.equal(opened.document.getText(opened.selection), name.split('.').pop())
        }
        for (const [command, name] of [
            ['eidos.repl', 'Eidos Playground'],
            ['eidos.learn', 'Learn Eidos'],
        ]) {
            await execute(command)
            await waitFor(() => vs.window.terminals.some((t) => t.name === name))
            const terminal = vs.window.terminals.find((t) => t.name === name)
            assert(await terminal.processId)
            terminal.sendText(':quit')
            await waitFor(() => terminal.exitStatus !== undefined)
            assert.equal(terminal.exitStatus.code, 0)
        }
        console.log('Eidos extension host checks passed')
    } finally {
        fs.rmSync(project, { recursive: true, force: true })
        fs.unlinkSync(library)
        fs.unlinkSync(file)
        fs.rmdirSync(folder)
    }
}
