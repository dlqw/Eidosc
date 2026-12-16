import * as vs from 'vscode'
import { randomBytes } from 'node:crypto'
import { basename } from 'node:path'
import { Snapshot } from './generate'

export class Inspector implements vs.Disposable {
    private panel?: vs.WebviewPanel
    private doc?: vs.TextDocument
    private current?: Snapshot
    private timer?: NodeJS.Timeout
    private serial = 0
    private readonly subscriptions: vs.Disposable[] = []

    constructor(
        private root: vs.Uri,
        private inspect: (doc: vs.TextDocument) => Promise<Snapshot>,
    ) {
        this.subscriptions.push(
            vs.workspace.onDidChangeTextDocument((e) => {
                if (e.document === this.doc) this.refresh()
            }),
            vs.workspace.onDidCloseTextDocument((d) => {
                if (this.doc === d) this.panel?.dispose()
            }),
            vs.window.onDidChangeTextEditorSelection((e) => {
                if (e.textEditor.document === this.doc) this.follow(e.textEditor)
            }),
            vs.window.onDidChangeActiveTextEditor((e) => {
                if (
                    this.panel &&
                    e?.document.languageId === 'eidos' &&
                    e.document.uri.scheme === 'file' &&
                    e.document !== this.doc
                ) {
                    this.track(e.document)
                }
            }),
        )
    }

    private follow(editor: vs.TextEditor) {
        void this.panel?.webview.postMessage({ cursor: editor.document.offsetAt(editor.selection.active) })
    }
    private track(doc: vs.TextDocument) {
        this.doc = doc
        this.current = undefined
        this.panel!.title = 'Syntax · ' + basename(doc.fileName)
        this.refresh()
    }
    open(editor: vs.TextEditor) {
        if (this.panel) {
            this.panel.reveal(vs.ViewColumn.Beside, true)
            this.track(editor.document)
            return
        }
        const media = vs.Uri.joinPath(this.root, 'media')
        const panel = (this.panel = vs.window.createWebviewPanel(
            'eidos.tree',
            'Eidos Syntax',
            { viewColumn: vs.ViewColumn.Beside, preserveFocus: true },
            { enableScripts: true, localResourceRoots: [media], retainContextWhenHidden: true },
        ))
        const view = panel.webview
        const uri = (name: string) => view.asWebviewUri(vs.Uri.joinPath(media, name))
        const nonce = randomBytes(18).toString('hex')
        panel.onDidDispose(() => {
            clearTimeout(this.timer)
            this.serial++
            this.panel = this.doc = this.current = undefined
        })
        view.onDidReceiveMessage(async (message) => {
            if (message?.ready) return this.refresh()
            const doc = this.doc
            const snap = this.current
            if (
                !doc ||
                !snap ||
                doc.version !== snap.version ||
                message?.serial !== this.serial ||
                !Number.isInteger(message.id)
            )
                return
            const node = snap.nodes[message.id]
            if (!node) return
            const target =
                vs.window.visibleTextEditors.find((e) => e.document === doc) ??
                (await vs.window.showTextDocument(doc, {
                    viewColumn: vs.ViewColumn.One,
                    preserveFocus: true,
                }))
            if (this.doc !== doc || doc.version !== snap.version) return
            target.selection = new vs.Selection(doc.positionAt(node.start), doc.positionAt(node.end))
            target.revealRange(target.selection, vs.TextEditorRevealType.InCenterIfOutsideViewport)
        })
        view.html = `<!doctype html><html lang="en"><head>
<meta charset="UTF-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src ${view.cspSource}; script-src 'nonce-${nonce}'">
<link rel="stylesheet" href="${uri('tree.css')}"></head><body>
<header>
<div class="top"><svg width="22" height="24" viewBox="0 0 22 24" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><path d="M5 6v13h6M5 11h10"/><circle cx="5" cy="4" r="2"/><circle cx="17" cy="11" r="2"/><circle cx="13" cy="19" r="2"/></svg>
<strong>Syntax tree</strong><span id="count" role="status">Parsing…</span></div>
<nav><input id="filter" type="search" aria-label="Filter syntax tree" placeholder="Find a kind or name">
<button id="expand">Expand</button><button id="collapse">Fold</button><button id="follow" aria-pressed="true">Follow</button></nav>
</header>
<main id="tree" aria-label="Syntax nodes"></main>
<footer id="detail">Select a node to reveal its source.</footer>
<script nonce="${nonce}" src="${uri('tree.js')}"></script></body></html>`
        this.track(editor.document)
    }

    refresh() {
        if (!this.doc) return
        const doc = this.doc
        const serial = ++this.serial
        clearTimeout(this.timer)
        this.timer = setTimeout(async () => {
            try {
                const snapshot = await this.inspect(doc)
                if (serial !== this.serial) return
                this.current = snapshot
                await this.panel?.webview.postMessage({ snapshot, serial, file: basename(doc.fileName) })
                const editor = vs.window.visibleTextEditors.find((e) => e.document === doc)
                if (editor) this.follow(editor)
            } catch (error) {
                if (serial === this.serial) void this.panel?.webview.postMessage({ error: String(error) })
            }
        }, 180)
    }

    dispose() {
        this.panel?.dispose()
        this.subscriptions.forEach((s) => s.dispose())
    }
}
