import * as vs from 'vscode'
import * as path from 'node:path'
import { existsSync } from 'node:fs'
import { LanguageClient, State } from 'vscode-languageclient/node'
import { formatEditor, formattingMiddleware, preferences } from './formatting'
import { generators, Snapshot } from './generate'
import { Inspector } from './inspector'
import { browse } from './library'
import { projectTests } from './projectTests'
import * as service from './compilerService'
import { MacroPreview } from './macroPreview'
import { navigationServer, resolveToolchain, Selection, Toolchain, validate } from './toolchain'
import { compilerPath, describe, pickToolchain, quickSetup, remember, selectionKey } from './selectToolchain'
import snippets = require('../snippets.json')

let client: LanguageClient | undefined
let queue = Promise.resolve()

function project(file: string) {
    for (let dir = path.dirname(file); ; dir = path.dirname(dir)) {
        const manifest = path.join(dir, 'Eidos.toml')
        if (existsSync(manifest)) return manifest
        if (dir === path.dirname(dir)) return file
    }
}

async function saveProject(target: string, action: string) {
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
        if (!choice || !(await Promise.all(dirty.map((d) => d.save()))).every(Boolean)) return false
    }
    return true
}

async function task(
    channel: vs.OutputChannel,
    tool: Toolchain,
    doc: vs.TextDocument,
    action: string,
    changed = false,
) {
    const server = client
    const shared =
        tool.command === tool.server &&
        service.available(server) &&
        ['check', 'build', 'test'].includes(action)
    if (changed && !shared)
        throw Error('Run Changed Tests requires a compiler service from Eidos 1.10 or later.')
    const target = project(doc.fileName)
    const cwd = path.dirname(target)
    if (!(shared && action === 'check') && !(await saveProject(target, action))) return
    const { command, env } = tool
    const args = [action, target]
    if (changed) args.push('--changed')
    let destination: string | undefined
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
        destination = output.fsPath
    }
    if (server !== client) throw Error('The selected Eidos toolchain changed. Start the command again.')
    if (shared && server) {
        const selected = args.slice(2)
        if (action === 'build') selected.push('--adaptive')
        const reply = await vs.window.withProgress(
            { location: vs.ProgressLocation.Window, title: 'Eidos · ' + action },
            () => service.request(server, action, target, selected, destination),
        )
        if (reply) {
            service.show(channel, action, target, reply)
            // Shared requests finish here and never emit a task process event.
            return reply.status
        }
    }
    if (destination) args.push('-o', destination)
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
    const commands = vs.window.createOutputChannel('Eidos Tasks')
    const status = vs.languages.createLanguageStatusItem('eidos.server', {
        language: 'eidos',
        scheme: 'file',
    })
    status.name = 'Eidos'
    status.command = { command: 'eidos.logs', title: 'Server output' }
    const watcher = vs.workspace.createFileSystemWatcher('**/{*.eidos,Eidos.toml,Eidos.lock,eidosfmt.toml}')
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
    const preview = new MacroPreview()
    context.subscriptions.push(watcher, status, output, commands, inspector, preview)

    const bundled = context.asAbsolutePath('dist/sdk')
    const selector = vs.window.createStatusBarItem('eidos.toolchain', vs.StatusBarAlignment.Right, 80)
    selector.name = 'Eidos Toolchain'
    selector.command = 'eidos.selectToolchain'
    let active: Toolchain | undefined
    let tests: vs.Disposable | undefined
    context.subscriptions.push({ dispose: () => tests?.dispose() })

    function showSelector() {
        const doc = vs.window.activeTextEditor?.document
        if (doc?.languageId === 'eidos' && doc.uri.scheme === 'file') selector.show()
        else selector.hide()
    }
    context.subscriptions.push(selector, vs.window.onDidChangeActiveTextEditor(showSelector))
    showSelector()

    async function start(tool: Toolchain): Promise<Toolchain> {
        // A busy server can finish a document check before reading shutdown.
        // Once its providers are detached, a late shutdown reply must not
        // change the chosen compiler or library during the server switch.
        const previous = client
        try {
            await previous?.dispose(10000)
        } catch (err) {
            if (previous?.state !== State.Stopped) throw err
            output.appendLine('Previous language server stopped during shutdown. ' + String(err))
        }
        client = undefined
        tests?.dispose()
        tests = undefined
        active = undefined
        status.busy = true
        status.text = 'Starting eidosc'
        output.appendLine(describe(tool))
        const server: LanguageClient = new LanguageClient(
            'eidos',
            'Eidos',
            { command: tool.server, args: ['lsp'], options: { env: { ...process.env, ...tool.env } } },
            {
                documentSelector: [{ language: 'eidos', scheme: 'file' }],
                initializationOptions: { compilerService: vs.workspace.isTrusted },
                outputChannel: output,
                synchronize: { fileEvents: watcher },
                middleware: {
                    ...formattingMiddleware(
                        () => !!server.initializeResult?.capabilities.documentRangeFormattingProvider,
                        (uri) =>
                            preferences(
                                vs.workspace.getConfiguration('eidos.format', {
                                    uri: vs.Uri.parse(uri),
                                    languageId: 'eidos',
                                }),
                            ),
                    ),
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

        const compatible = navigationServer(tool, bundled, server.initializeResult?.capabilities.experimental)
        if (compatible !== tool) {
            output.appendLine(
                'This SDK lacks library navigation or search. Checking the bundled language server.',
            )
            try {
                await validate(compatible)
                return start(compatible)
            } catch (err) {
                output.appendLine(String(err))
                void vs.window.showWarningMessage(
                    'Eidos · This SDK cannot use bundled library navigation. Select a compatible SDK for F12.',
                )
            }
        }
        active = tool
        if (server.initializeResult?.capabilities.experimental?.eidosTestReport) {
            tests = projectTests(tool, project, (file) => saveProject(file, 'test'), watcher, server)
        }
        status.detail = tool.label
        selector.text = '$(package) Eidos · ' + tool.label
        selector.tooltip = describe(tool) + '\nClick to switch toolchains'
        inspector.refresh()
        return tool
    }

    function restart(selection?: Selection | 'auto') {
        queue = queue.then(async () => {
            const previous = active
            selector.text = '$(sync~spin) Eidos'
            try {
                const saved = context.workspaceState.get<Selection>(selectionKey)
                const choice = selection === 'auto' ? quickSetup() : (selection ?? saved ?? quickSetup())
                const next = resolveToolchain(choice, bundled, compilerPath())
                // Validate before stopping a working server or persisting a new choice.
                if (choice.kind === 'sdk' || choice.kind === 'library') await validate(next)
                const started = await start(next)
                if (selection) {
                    await remember(context, selection === 'auto' ? undefined : selection)
                    vs.window.setStatusBarMessage('Eidos · ' + started.label + ' ready', 4000)
                }
                return
            } catch (err) {
                output.appendLine(String(err))
                try {
                    if (!active && previous) await start(previous)
                    if (!active && existsSync(path.join(bundled, 'manifest.json')))
                        await start(resolveToolchain({ kind: 'bundled' }, bundled, ''))
                } catch (fallbackError) {
                    output.appendLine(String(fallbackError))
                }
                if (active) {
                    selector.text = '$(package) Eidos · ' + active.label
                } else {
                    selector.text = '$(warning) Eidos · Select Toolchain'
                    status.text = 'eidosc unavailable'
                    status.severity = vs.LanguageStatusSeverity.Error
                    status.busy = false
                }
                const message = active ? 'Using ' + active.label + '. ' : ''
                void vs.window
                    .showErrorMessage('Eidos · ' + message + String(err), 'Select Toolchain', 'Show output')
                    .then((action) => {
                        if (action === 'Select Toolchain')
                            void vs.commands.executeCommand('eidos.selectToolchain')
                        if (action === 'Show output') output.show()
                    })
            }
        })
        return queue
    }

    context.subscriptions.push(
        vs.workspace.onDidChangeConfiguration((e) => {
            if (e.affectsConfiguration('eidos.compilerPath')) void restart('auto')
            else if (e.affectsConfiguration('eidos.inlayHints')) void restart()
        }),
    )
    function register(id: string, fn: (argument?: unknown) => unknown) {
        context.subscriptions.push(
            vs.commands.registerCommand('eidos.' + id, async (argument?: unknown) => {
                try {
                    return await fn(argument)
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
    register('selectToolchain', async () => {
        const choice = await pickToolchain(context, active)
        if (choice) await restart(choice)
    })
    register('quickSetup', () => restart('auto'))
    register('useBundledSDK', () => restart({ kind: 'bundled' }))
    register('restart', () => restart())
    register('logs', () => output.show())
    register('library', async (argument) => {
        await queue
        const server = client
        if (!server?.isRunning()) throw Error('Select an Eidos toolchain first.')
        return browse(
            server,
            () => client === server && server.isRunning(),
            typeof argument === 'string' ? argument : undefined,
        )
    })
    // The language server binary supplies the interpreter commands even if
    // an older build compiler is selected. Keep the selected library root.
    async function interpreter() {
        await queue
        if (!active || !client?.initializeResult?.capabilities.experimental?.eidosLibrarySymbols)
            throw Error('Run Eidos: Use Bundled SDK to enable the interactive tools.')
        return { ...active, command: active.server }
    }
    register('test', async () => task(commands, await interpreter(), editor().document, 'test'))
    register('testChanged', async () => task(commands, await interpreter(), editor().document, 'test', true))
    register('trace', async () => {
        const source = editor()
        const target = project(source.document.fileName)
        await queue
        if (!active || !client?.initializeResult?.capabilities.experimental?.eidosExpansionTrace)
            throw Error('Select an Eidos SDK with macro step support.')
        if (await saveProject(target, 'macro expansion')) await preview.open(active, target, source)
    })
    for (const action of ['learn', 'repl']) {
        register(action, async () => {
            const tool = await interpreter()
            const terminal = vs.window.createTerminal({
                name: action === 'learn' ? 'Learn Eidos' : 'Eidos Playground',
                shellPath: tool.command,
                shellArgs: [action],
                env: tool.env,
                iconPath: new vs.ThemeIcon(action === 'learn' ? 'book' : 'terminal'),
            })
            terminal.show()
        })
    }
    register('tree', () => inspector.open(editor()))
    async function format(selectionOnly: boolean) {
        const source = editor()
        const { document, selection } = source
        const version = document.version
        await queue
        const server = client
        if (!server?.isRunning()) throw Error('Select an Eidos toolchain first.')
        const current = () =>
            client === server &&
            server.isRunning() &&
            source === vs.window.activeTextEditor &&
            document.version === version &&
            (!selectionOnly || (source.selections.length === 1 && selection.isEqual(source.selection)))
        await vs.window.withProgress(
            { location: vs.ProgressLocation.Window, title: 'Formatting Eidos' },
            (_, token) => formatEditor(server, source, selectionOnly, token, current),
        )
    }
    register('formatDocument', () => format(false))
    register('formatSelection', () => format(true))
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
        register(id, async () => {
            const doc = editor().document
            await queue
            if (!active) throw Error('Select an Eidos toolchain first.')
            return task(commands, active, doc, id)
        })
    await restart()
}

export async function deactivate() {
    await queue
    await client?.dispose()
}
