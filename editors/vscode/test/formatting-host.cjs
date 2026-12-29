// Run with --extensionTestsPath in a fresh, empty, disposable workspace.
const vs = require('vscode')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')

exports.run = async function () {
    const folder = vs.workspace.workspaceFolders?.[0]?.uri.fsPath
    assert(folder && !fs.readdirSync(folder).length, 'Use an empty test folder.')
    const execute = vs.commands.executeCommand
    const extension = vs.extensions.getExtension('dlqw.eidos-ide')
    const file = path.join(folder, 'main.eidos')
    const original = [
        '// 中文 🌙',
        'inc::(x)=>x+1;',
        'main::(){',
        'x:=inc(41);',
        'longName:=x;',
        'longName',
        '}',
        'tail::()=>[1,2,3,4,5,6,7,8,9,10,11,12];',
        '',
    ]
    fs.writeFileSync(file, original.join('\r\n'))
    fs.writeFileSync(path.join(folder, 'eidosfmt.toml'), 'indent_width = 2\nmax_padding = 10\n')
    const doc = await vs.workspace.openTextDocument(file)
    const editor = await vs.window.showTextDocument(doc)
    await extension.activate()
    const set = (key, value) =>
        vs.workspace
            .getConfiguration(undefined, doc)
            .update(key, value, vs.ConfigurationTarget.Workspace, true)
    const options = { tabSize: 4, insertSpaces: true }
    const legacy = process.env.EIDOS_TEST_LEGACY_FORMAT === '1'
    const edits = await execute('vscode.executeFormatDocumentProvider', doc.uri, options)
    assert(edits.length, 'Document formatting edits')
    if (!legacy) {
        const selected = new vs.Selection(3, 0, 4, 0)
        const changes = await execute('vscode.executeFormatRangeProvider', doc.uri, selected, options)
        assert(changes.length, 'Range formatting edits')
        assert(changes.every(({ range }) => selected.contains(range)))
        const onType = () =>
            execute('vscode.executeFormatOnTypeProvider', doc.uri, doc.lineAt(3).range.end, ';', options)
        const applyOnLine = (changes) => {
            const line = doc.lineAt(3)
            let text = line.text
            for (const { range, newText } of [...changes].sort(
                (a, b) => b.range.start.character - a.range.start.character,
            )) {
                assert(line.range.contains(range))
                text = text.slice(0, range.start.character) + newText + text.slice(range.end.character)
            }
            return text
        }
        assert.equal(applyOnLine(await onType()), '  x        := inc(41);', 'Project settings on type')
        editor.selection = selected
        await execute('eidos.formatSelection')
        const expected = original.slice()
        expected[3] = '  x        := inc(41);'
        assert.equal(doc.getText(), expected.join('\r\n'), 'Respect project settings and the exclusive end')
        assert.equal(fs.readFileSync(file, 'utf8'), original.join('\r\n'), 'Formatting must not save')
        await set('eidos.format.align', false)
        await set('eidos.format.indentWidth', 3)
        assert.equal(applyOnLine(await onType()), '   x := inc(41);', 'Updated settings on type')
        editor.selection = new vs.Selection(3, 0, 4, 0)
        await execute('eidos.formatSelection')
        expected[3] = '   x := inc(41);'
        assert.equal(doc.getText(), expected.join('\r\n'), 'Range settings changed without a restart')
        await set('eidos.format.lineWidth', 40)
    }
    await execute('eidos.formatDocument')
    assert.match(doc.getText(), /main :: \(\) \{\r\n/)
    assert.match(doc.getText(), legacy ? /\r\n    x := inc\(41\);/ : /\r\n   x := inc\(41\);/)
    if (!legacy) assert.match(doc.getText(), /tail :: \(\) => \[\r\n   1,\r\n/)
    assert(doc.isDirty)
    await set('editor.defaultFormatter', 'dlqw.eidos-ide')
    await set('editor.formatOnSave', true)
    await set('eidos.format.indentWidth', 4)
    await set('eidos.format.align', undefined)
    await set('eidos.format.maxPadding', 0)
    const value = doc.positionAt(doc.getText().indexOf('x := inc(41);'))
    assert(
        await editor.edit((builder) => {
            builder.replace(doc.lineAt(0).range, '// 保存 🌙')
            builder.replace(doc.lineAt(value.line).range, 'x:=inc(41);')
        }),
    )
    // Wait for the provider to see the edited version. Only save applies the edits.
    const pending = await execute('vscode.executeFormatDocumentProvider', doc.uri, options)
    assert(pending?.length, 'Unformatted changes before save')
    assert(await doc.save())
    const saved = fs.readFileSync(file, 'utf8')
    assert.match(saved, /^\/\/ 保存 🌙\r\n/)
    assert.match(saved, /\r\n    x := inc\(41\);\r\n    longName := x;/)
    assert.equal(saved, doc.getText())
    const repeated = await execute('vscode.executeFormatDocumentProvider', doc.uri, options)
    if (!legacy) assert(!repeated?.length, 'The formatted file should need no further edits')
    console.log('Eidos formatting host checks passed' + (legacy ? ' (legacy)' : ''))
}
