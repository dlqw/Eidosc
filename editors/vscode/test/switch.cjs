// Run with a clean Extension Development Host profile and the compiler checkout open.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const vs = require('vscode')

exports.run = async function () {
    const execute = vs.commands.executeCommand
    const extension = vs.extensions.getExtension('dlqw.eidos-ide')
    const checkout = vs.workspace.workspaceFolders[0].uri.fsPath
    const bundled = path.join(extension.extensionPath, 'dist', 'sdk')
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'eidos switch '))
    const file = path.join(folder, 'test.eidos')
    fs.writeFileSync(file, 'use Array.reverse as flip;\nmain :: () => flip([42]);')
    try {
        const doc = await vs.workspace.openTextDocument(file)
        await vs.window.showTextDocument(doc)
        await extension.activate()
        async function check(root) {
            const at = doc.positionAt(doc.getText().lastIndexOf('flip') + 1)
            const defs = await execute('vscode.executeDefinitionProvider', doc.uri, at)
            assert.equal(defs.length, 1)
            const expected = path.join(root, 'stdlib', 'array.eidos')
            assert.equal(fs.realpathSync.native(defs[0].uri.fsPath), fs.realpathSync.native(expected))
            const { start, end } = defs[0].range
            const line = fs.readFileSync(expected, 'utf8').split(/\r?\n/)[start.line]
            assert.equal(line.slice(start.character, end.character), 'reverse')
        }
        await check(checkout)
        await execute('eidos.useBundledSDK')
        await check(bundled)
        await execute('eidos.restart')
        await check(bundled)
        await execute('eidos.quickSetup')
        await check(checkout)
        console.log('Eidos toolchain switching checks passed')
    } finally {
        await execute('workbench.action.revertAndCloseActiveEditor')
        fs.unlinkSync(file)
        fs.rmdirSync(folder)
    }
}
