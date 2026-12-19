import * as vs from 'vscode'
import * as path from 'node:path'
import { existsSync } from 'node:fs'
import { LanguageClient, State } from 'vscode-languageclient/node'
import { generators, Snapshot } from './generate'
import { Inspector } from './inspector'
import snippets = require('../snippets.json')

let client: LanguageClient | undefined
let queue = Promise.resolve()

function compiler(context: vs.ExtensionContext) {
    const configured = vs.workspace.getConfiguration('eidos').get<string>('compilerPath')?.trim()
    if (configured) {
        if (!path.isAbsolute(configured) || !existsSync(configured))
            throw Error('Set eidos.compilerPath to an existing absolute executable path.')
        return { command: configured, env: undefined }
    }
    const sdk = context.asAbsolutePath('dist/sdk')
    const bundled = path.join(sdk, 'bin', process.platform === 'win32' ? 'eidosc.exe' : 'eidosc')
    if (existsSync(bundled))
        return { command: bundled, env: { EIDOS_SYSROOT: sdk, EIDOS_RUNTIME_ROOT: sdk } }
    return { command: 'eidosc', env: undefined }
}

function project(file: string) {
    for (let dir = path.dirname(file); ; dir = path.dirname(dir)) {
        const manifest = path.join(dir, 'Eidos.toml')
        if (existsSync(manifest)) return manifest
        if (dir === path.dirname(dir)) return file
    }
}

async function task(context: vs.ExtensionContext, doc: vs.TextDocument, action: string) {
    const target = project(doc.fileName)
    const cwd = path.dirname(target)
    const dirty = vs.workspace.textDocuments.filter(
        (d) =>
            d.isDirty &&
            d.uri.scheme === 'file' &&
            (d.fileName === target || (d.languageId === 'eidos' && project(d.fileName) === target)),
    )
    if (dirty.length) {
        const choice = await vs.window.showWarningMessage(
            'Save modified Eidos project files before running ' + action + '?',
            'Save and continue',
        )
        if (!choice || !(await Promise.all(dirty.map((d) => d.save()))).every(Boolean)) return
    }
    const { command, env } = compiler(context)
    const args = [action, target]
    if (action === 'build') {
        const output = await vs.window.showSaveDialog({
            defaultUri: vs.Uri.file(
                path.join(
                    cwd,
                    path.parse(doc.fileName).name + (process.platform === 'win32' ? '.exe' : '.out'),
                ),
            ),
        })
        if (!output) return
        if (env) args.push('--standalone')
        args.push('-o', output.fsPath)
    }
    // Empty windows only allow the default terminal directory. The compiler
    // target and native output are absolute paths in both modes.
    const options = { cwd: vs.workspace.workspaceFolders?.length ? cwd : '${userHome}', env }
    const execution = new vs.ProcessExecution(command, args, options)
    const scope = vs.workspace.getWorkspaceFolder(doc.uri) ?? vs.TaskScope.Workspace
    await vs.tasks.executeTask(
        new vs.Task({ type: 'eidos', action, target }, scope, action, 'Eidos', execution),
    )
}

export async function activate(context: vs.ExtensionContext) {
    const output = vs.window.createOutputChannel('Eidos')
    const status = vs.languages.createLanguageStatusItem('eidos.server', {
        language: 'eidos',
        scheme: 'file',
    })
    status.name = 'Eidos'
    status.command = { command: 'eidos.logs', title: 'Server output' }
    const watcher = vs.workspace.createFileSystemWatcher('**/{*.eidos,Eidos.toml,Eidos.lock}')
    const inspect = async (doc: vs.TextDocument) => {
        await queue
        if (!client?.isRunning())
            throw Error('Language server is unavailable. Check the Eidos output channel.')
        const snapshot = await client.sendRequest<Snapshot>('eidos/syntaxTree', {
            textDocument: { uri: doc.uri.toString() },
        })
        if (snapshot.version !== doc.version) throw Error('The source changed during analysis.')
        return snapshot
    }
    const inspector = new Inspector(context.extensionUri, inspect)
    context.subscriptions.push(watcher, status, output, inspector)

    function restart() {
        queue = queue
            .then(async () => {
                await client?.dispose()
                client = undefined
                status.busy = true
                status.text = 'Starting eidosc'
                const { command, env } = compiler(context)
                const server = new LanguageClient(
                    'eidos',
                    'Eidos',
                    { command, args: ['lsp'], options: { env: { ...process.env, ...env } } },
                    {
                        documentSelector: [{ language: 'eidos', scheme: 'file' }],
                        outputChannel: output,
                        synchronize: { fileEvents: watcher },
                        middleware: {
                            provideInlayHints(doc, range, token, next) {
                                return vs.workspace.getConfiguration('eidos').get('inlayHints')
                                    ? next(doc, range, token)
                                    : []
                            },
                        },
                    },
                )
                client = server
                server.onDidChangeState(({ newState }) => {
                    status.busy = newState === State.Starting
                    status.text =
                        newState === State.Running
                            ? 'eidosc ready'
                            : status.busy
                              ? 'Starting eidosc'
                              : 'eidosc stopped'
                    status.severity =
                        newState === State.Stopped
                            ? vs.LanguageStatusSeverity.Error
                            : vs.LanguageStatusSeverity.Information
                })
                await server.start()
                inspector.refresh()
            })
            .catch((err) => {
                status.text = 'eidosc unavailable'
                status.severity = vs.LanguageStatusSeverity.Error
                status.busy = false
                output.appendLine(String(err))
                void vs.window
                    .showErrorMessage(
                        'Eidos failed to start. Check eidos.compilerPath and restart the server.',
                        'Show output',
                    )
                    .then((x) => {
                        if (x) output.show()
                    })
            })
        return queue
    }

    context.subscriptions.push(
        vs.workspace.onDidChangeConfiguration((e) => {
            if (e.affectsConfiguration('eidos')) void restart()
        }),
    )
    function register(id: string, fn: () => unknown) {
        context.subscriptions.push(
            vs.commands.registerCommand('eidos.' + id, async () => {
                try {
                    return await fn()
                } catch (err) {
                    void vs.window.showErrorMessage('Eidos · ' + String(err))
                }
            }),
        )
    }
    function editor() {
        const e = vs.window.activeTextEditor
        if (e?.document.languageId !== 'eidos' || e.document.uri.scheme !== 'file')
            throw Error('Open an Eidos file first.')
        return e
    }
    register('restart', restart)
    register('logs', () => output.show())
    register('tree', () => inspector.open(editor()))
    register('fix', () =>
        vs.commands.executeCommand('editor.action.codeAction', {
            kind: 'source.fixAll.eidos',
            apply: 'first',
        }),
    )
    register('generate', async () => {
        const e = editor()
        const snapshot = await inspect(e.document)
        const templates = Object.entries(snippets).map(([label, s]) => ({
            label,
            description: s.prefix,
            snippet: s.body.join('\n'),
        }))
        const chosen = await vs.window.showQuickPick([...generators(snapshot.nodes), ...templates], {
            title: 'Eidos · Generate at cursor',
            matchOnDescription: true,
        })
        if (!chosen) return
        if (e !== vs.window.activeTextEditor || snapshot.version !== e.document.version)
            throw Error('Source changed. Generate again.')
        await e.insertSnippet(new vs.SnippetString(chosen.snippet))
    })
    for (const id of ['interpret', 'check', 'build', 'ir', 'expand'])
        register(id, () => task(context, editor().document, id))
    await restart()
}

export async function deactivate() {
    await queue
    await client?.dispose()
}
