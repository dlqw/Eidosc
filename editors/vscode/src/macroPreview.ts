import * as vs from 'vscode'
import * as path from 'node:path'
import { locations, report, type Span } from './report'
import type { Toolchain } from './toolchain'

type Step = { owner: string; name: string; call: Span; definition: Span | null; output: string }
type Expansion = {
    steps: Step[]
    diagnostics: (Partial<Span> & { message: string; severity: string })[]
}

const scheme = 'eidos-expansion'

// Preview the actual sequence, including steps completed before a type error.
// Only compiler source locations become links. Macro output is plain text.
export class MacroPreview implements vs.Disposable {
    private sequence = 0
    private documents = new Map<string, { text: string; links: vs.DocumentLink[] }>()
    private registration = vs.Disposable.from(
        vs.workspace.registerTextDocumentContentProvider(scheme, {
            provideTextDocumentContent: (uri) => this.documents.get(uri.toString())?.text,
        }),
        vs.languages.registerDocumentLinkProvider(
            { scheme },
            {
                provideDocumentLinks: (doc) => this.documents.get(doc.uri.toString())?.links,
            },
        ),
        vs.workspace.onDidCloseTextDocument((doc) => this.documents.delete(doc.uri.toString())),
    )

    dispose() {
        this.registration.dispose()
        this.documents.clear()
    }

    async open(tool: Toolchain, target: string, editor: vs.TextEditor) {
        const source = editor.document
        const version = source.version
        const cursor = editor.selection.active
        const result = await vs.window.withProgress(
            {
                location: vs.ProgressLocation.Notification,
                title: 'Expanding Eidos macros',
                cancellable: true,
            },
            async (_, token) => {
                const request = new AbortController()
                const cancel = token.onCancellationRequested(() => request.abort())
                try {
                    return await report<Expansion>(
                        tool,
                        'expand',
                        target,
                        ['--offline', '--step'],
                        request.signal,
                    )
                } catch (error) {
                    if (!token.isCancellationRequested) throw error
                } finally {
                    cancel.dispose()
                }
            },
        )
        if (!result) return
        if (version !== source.version) throw Error('Source changed. Preview the macro steps again.')
        const locate = locations()
        const lines: string[] = []
        const links: vs.DocumentLink[] = []
        let focus: vs.Position | undefined
        async function link(label: string, span: Partial<Span>) {
            const site = await locate(span)
            if (!site) return
            const { line, character } = site.range.start
            const text =
                label + '  ' + path.basename(site.uri.fsPath) + ':' + (line + 1) + ':' + (character + 1)
            links.push(
                new vs.DocumentLink(
                    new vs.Range(lines.length, 0, lines.length, text.length),
                    site.uri.with({ fragment: 'L' + (line + 1) + ',' + (character + 1) }),
                ),
            )
            lines.push(text)
            return site
        }
        for (const [index, step] of result.steps.entries()) {
            const heading = lines.length
            lines.push(String(index + 1) + '.  ' + step.owner + '  @' + step.name)
            const call = await link('Call', step.call)
            if (!focus && call?.uri.toString() === source.uri.toString() && call.range.contains(cursor))
                focus = new vs.Position(heading, 0)
            if (step.definition) await link('Template or declaration', step.definition)
            lines.push('', ...step.output.split(/\r\n|\r|\n/), '')
        }
        if (!result.steps.length) lines.push('No completed macro expansions.', '')
        for (const issue of result.diagnostics) {
            await link(issue.severity, issue)
            lines.push(issue.message, '')
        }
        const uri = vs.Uri.from({ scheme, path: '/Macro Steps ' + ++this.sequence })
        this.documents.set(uri.toString(), { text: lines.join('\n'), links })
        try {
            const doc = await vs.workspace.openTextDocument(uri)
            await vs.window.showTextDocument(doc, {
                viewColumn: vs.ViewColumn.Beside,
                selection: focus && new vs.Range(focus, focus),
            })
        } catch (error) {
            this.documents.delete(uri.toString())
            throw error
        }
    }
}
