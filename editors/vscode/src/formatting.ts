import type * as vs from 'vscode'
import type { LanguageClient, Middleware } from 'vscode-languageclient/node'

const documentMethod = 'textDocument/formatting'
const rangeMethod = 'textDocument/rangeFormatting'
const onTypeMethod = 'textDocument/onTypeFormatting'

interface Preferences {
    align?: boolean
    maxPadding?: number
    lineWidth?: number
    indentWidth?: number
}

// VS Code returns contributed defaults from get() even when the user has
// never set a value. Those defaults must not mask the project's eidosfmt.toml.
export function preferences(config: Pick<vs.WorkspaceConfiguration, 'get' | 'inspect'>): Preferences {
    function explicit(key: string) {
        const values = config.inspect(key)
        if (!values) return
        const configured = [
            values.globalValue,
            values.workspaceValue,
            values.workspaceFolderValue,
            values.globalLanguageValue,
            values.workspaceLanguageValue,
            values.workspaceFolderLanguageValue,
        ]
        if (configured.some((value) => value !== undefined)) return config.get<unknown>(key)
    }
    const result: Preferences = {}
    const align = explicit('align')
    if (typeof align === 'boolean') result.align = align
    for (const [key, min, max] of [
        ['maxPadding', 0, 40],
        ['lineWidth', 40, 240],
        ['indentWidth', 1, 8],
    ] as const) {
        const value = explicit(key)
        if (typeof value === 'number' && Number.isInteger(value) && value >= min && value <= max)
            result[key] = value
    }
    return result
}

function formattingParams(value: unknown): value is { textDocument: { uri: string }; options: object } {
    if (typeof value !== 'object' || !value || !('textDocument' in value) || !('options' in value))
        return false
    const { textDocument, options } = value
    return (
        typeof textDocument === 'object' &&
        textDocument !== null &&
        'uri' in textDocument &&
        typeof textDocument.uri === 'string' &&
        typeof options === 'object' &&
        options !== null
    )
}

// The language client's provider converter copies only standard VS Code
// options. Extend the resulting protocol request so save actions also use
// the document's folder and language settings.
export function formattingMiddleware(
    supportsOptions: () => boolean,
    read: (uri: string) => Preferences,
): Pick<Middleware, 'sendRequest'> {
    return {
        sendRequest(type, params, token, next) {
            const method = typeof type === 'string' ? type : type.method
            if (
                (method === documentMethod || method === rangeMethod || method === onTypeMethod) &&
                supportsOptions() &&
                formattingParams(params)
            ) {
                const eidos = read(params.textDocument.uri)
                if (Object.keys(eidos).length)
                    return next(type, { ...params, options: { ...params.options, eidos } }, token)
            }
            return next(type, params, token)
        },
    }
}

export async function formatEditor(
    server: LanguageClient,
    editor: vs.TextEditor,
    selectionOnly: boolean,
    token: vs.CancellationToken,
    current: () => boolean,
) {
    const { document, selection } = editor
    const options = {
        tabSize: typeof editor.options.tabSize === 'number' ? editor.options.tabSize : 4,
        insertSpaces: editor.options.insertSpaces !== false,
    }
    if (!current() || token.isCancellationRequested) return
    let edits: vs.TextEdit[] | null | undefined
    if (selectionOnly) {
        if (selection.isEmpty || editor.selections.length !== 1)
            throw Error('Select one range of Eidos source to format.')
        const provider = server.getFeature(rangeMethod).getProvider(document)
        if (!provider)
            throw Error('This language server cannot format a selection. Select the bundled SDK to continue.')
        edits = await provider.provideDocumentRangeFormattingEdits(document, selection, options, token)
        if (!current() || token.isCancellationRequested || !edits?.length) return
        // A partial selection may expand to the selected lines, including
        // their line endings. Refuse a whole-document fallback from a server.
        const last = selection.end.line - (selection.end.character === 0 ? 1 : 0)
        const end = document.lineAt(last).rangeIncludingLineBreak.end
        if (
            edits.some(
                ({ range }) =>
                    range.start.line < selection.start.line ||
                    range.start.line > last ||
                    range.end.isAfter(end),
            )
        )
            throw Error('The language server returned edits outside the selected lines.')
    } else {
        const provider = server.getFeature(documentMethod).getProvider(document)
        if (!provider) throw Error('This language server cannot format Eidos documents.')
        edits = await provider.provideDocumentFormattingEdits(document, options, token)
    }
    if (!edits?.length || !current() || token.isCancellationRequested) return
    const applied = await editor.edit((builder) => {
        for (const { range, newText } of edits) builder.replace(range, newText)
    })
    if (!applied) throw Error('The source changed during formatting. Format again.')
}
