import * as path from 'node:path'
import * as vs from 'vscode'
import type { LanguageClient, Range } from 'vscode-languageclient/node'

type Symbol = {
    name: string
    kind: string
    signature: string
    path: string
    range: Range
}

const icons: Record<string, string> = {
    module: 'module',
    constructor: 'constructor',
    function: 'function',
    method: 'method',
    macro: 'snippet',
    type: 'class',
    protocol: 'interface',
    builtin: 'operator',
}

async function pick(items: Symbol[]) {
    const copy = { iconPath: new vs.ThemeIcon('copy'), tooltip: 'Copy qualified name' }
    const options = items.map((symbol) => ({
        label: symbol.name,
        description: symbol.signature,
        detail:
            symbol.kind + '  ·  ' + path.basename(symbol.path) + '  ·  line ' + (symbol.range.start.line + 1),
        iconPath: new vs.ThemeIcon('symbol-' + (icons[symbol.kind] ?? 'misc')),
        buttons: [copy],
        symbol,
    }))
    const picker = vs.window.createQuickPick<(typeof options)[number]>()
    picker.title = 'Eidos · Standard Library  /  ' + items.length + ' declarations'
    picker.placeholder = 'Search names, types or effects. Enter opens the definition.'
    picker.matchOnDescription = true
    picker.matchOnDetail = true
    picker.items = options
    try {
        return await new Promise<Symbol | undefined>((resolve) => {
            picker.onDidAccept(() => resolve(picker.selectedItems[0]?.symbol))
            picker.onDidHide(() => resolve(undefined))
            picker.onDidTriggerItemButton(async ({ item }) => {
                await vs.env.clipboard.writeText(item.symbol.name)
                vs.window.setStatusBarMessage('Eidos · Copied ' + item.symbol.name, 2000)
            })
            picker.show()
        })
    } finally {
        picker.dispose()
    }
}

export async function browse(client: LanguageClient, current: () => boolean, name?: string) {
    const capabilities = client.initializeResult?.capabilities.experimental
    if (!capabilities?.eidosLibrarySymbols)
        throw Error('This server cannot browse library sources. Run Eidos: Use Bundled SDK.')
    const symbols = await client.sendRequest<Symbol[]>('eidos/librarySymbols', {})
    if (!current()) return
    const selected = name ? symbols.find((s) => s.name === name) : await pick(symbols)
    if (!selected || !current()) return
    if (!path.isAbsolute(selected.path)) throw Error('Expected an absolute SDK source path.')
    const doc = await vs.workspace.openTextDocument(vs.Uri.file(selected.path))
    const { start, end } = selected.range
    const range = new vs.Range(start.line, start.character, end.line, end.character)
    if (doc.getText(range) !== selected.name.split('.').pop())
        throw Error('The library source changed. Search again to refresh the index.')
    if (!current()) return
    await vs.window.showTextDocument(doc, { selection: range, preview: true })
    return new vs.Location(doc.uri, range)
}
