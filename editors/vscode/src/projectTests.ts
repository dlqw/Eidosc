import * as vs from 'vscode'
import * as path from 'node:path'
import type { Toolchain } from './toolchain'
import { locations, report as invoke } from './report'
import type { LanguageClient } from 'vscode-languageclient/node'
import * as service from './compilerService'

// Only expose projects opened in this editor. Expanding a project asks the
// compiler to discover its own tests, with no execution of the test bodies.
export function projectTests(
    tool: Toolchain,
    project: (file: string) => string,
    save: (target: string) => Promise<boolean>,
    watcher: vs.FileSystemWatcher,
    server: LanguageClient,
) {
    async function invokeTests(target: string, selection: string[], signal: AbortSignal) {
        if (service.available(server)) {
            const reply = await service.request(server, 'test', target, selection, undefined, signal)
            if (reply) return service.testReport(reply)
        }
        signal.throwIfAborted()
        return invoke<service.TestReport>(tool, 'test', target, selection, signal)
    }
    const controller = vs.tests.createTestController('eidos', 'Eidos')
    const lifetime = new AbortController()
    const expanded = new WeakSet<vs.TestItem>()
    const pending = new Map<vs.TestItem, { request: AbortController; done: Promise<boolean> }>()
    function opened(doc: vs.TextDocument) {
        if (doc.languageId !== 'eidos' || doc.uri.scheme !== 'file') return
        if (tool.env && !vs.workspace.getWorkspaceFolder(doc.uri)) {
            const relative = path.relative(tool.env.EIDOS_SYSROOT, doc.fileName)
            if (!relative.startsWith('..') && !path.isAbsolute(relative)) return
        }
        const target = project(doc.fileName)
        if (controller.items.get(target)) return
        const label =
            path.basename(target) === 'Eidos.toml'
                ? path.basename(path.dirname(target))
                : path.basename(target)
        const item = controller.createTestItem(target, label, vs.Uri.file(target))
        item.canResolveChildren = true
        controller.items.add(item)
    }
    function discover(root: vs.TestItem) {
        if (lifetime.signal.aborted) return Promise.resolve(false)
        expanded.add(root)
        pending.get(root)?.request.abort()
        const request = new AbortController()
        const done = load(root, request.signal)
        pending.set(root, { request, done })
        return done
    }
    async function load(root: vs.TestItem, signal: AbortSignal): Promise<boolean> {
        root.busy = true
        root.error = undefined
        try {
            const report = await invokeTests(root.id, ['--offline', '--list'], signal)
            const locate = locations()
            const ranges = await Promise.all(report.tests.map(locate))
            if (signal.aborted) return false
            const children = report.tests.map((entry, index) => {
                const old = root.children.get(entry.name)
                const item =
                    old?.uri?.fsPath === entry.path
                        ? old
                        : controller.createTestItem(entry.name, entry.name, vs.Uri.file(entry.path))
                item.range = ranges[index]?.range
                return item
            })
            root.children.replace(children)
            root.error = report.diagnostics.map((d) => d.message).join('\n') || undefined
        } catch (err) {
            if (!signal.aborted) root.error = String(err)
        } finally {
            if (pending.get(root)?.request.signal === signal) {
                pending.delete(root)
                root.busy = false
            }
        }
        return !signal.aborted
    }
    controller.resolveHandler = async (item) => {
        if (!item) vs.workspace.textDocuments.forEach(opened)
        else if (!item.parent) await discover(item)
    }
    controller.refreshHandler = async (token) => {
        vs.workspace.textDocuments.forEach(opened)
        for (const [, root] of controller.items) {
            if (token.isCancellationRequested) break
            await discover(root)
        }
    }
    function changed(uri: vs.Uri) {
        const root = controller.items.get(project(uri.fsPath))
        if (root && expanded.has(root)) void discover(root)
    }
    function deleted(uri: vs.Uri) {
        const root = controller.items.get(uri.fsPath)
        if (!root) return changed(uri)
        pending.get(root)?.request.abort()
        controller.items.delete(root.id)
    }
    controller.createRunProfile(
        'Run Eidos tests',
        vs.TestRunProfileKind.Run,
        async (request, token) => {
            const run = controller.createTestRun(request)
            const abort = new AbortController()
            const cancel = () => abort.abort()
            lifetime.signal.addEventListener('abort', cancel)
            const subscription = token.onCancellationRequested(cancel)
            const roots = new Map<vs.TestItem, Set<string> | undefined>()
            for (const item of request.include ?? Array.from(controller.items, ([, root]) => root)) {
                const parent = item.parent
                if (!parent) roots.set(item, undefined)
                else if (!roots.has(parent)) roots.set(parent, new Set([item.id]))
                else roots.get(parent)?.add(item.id)
            }
            const excluded = new Set(request.exclude)
            try {
                for (const [root, selection] of roots) {
                    if (excluded.has(root) || token.isCancellationRequested || abort.signal.aborted) continue
                    const omitted = new Set(
                        [...excluded].filter((skip) => skip.parent === root).map((skip) => skip.id),
                    )
                    if (!(await save(root.id))) continue
                    // A save notification may supersede the discovery begun by this run.
                    // Wait for that snapshot before using the user's exact selection.
                    let ready = await discover(root)
                    while (!ready && pending.has(root) && !abort.signal.aborted)
                        ready = await pending.get(root)!.done
                    if (!ready) continue
                    if (abort.signal.aborted) break
                    if (root.error) {
                        run.errored(root, new vs.TestMessage(String(root.error)))
                        continue
                    }
                    const children = Array.from(root.children, ([, item]) => item)
                    const wanted = children.filter(
                        (item) => (!selection || selection.has(item.id)) && !omitted.has(item.id),
                    )
                    if (
                        selection &&
                        [...selection].some((id) => !omitted.has(id) && !root.children.get(id))
                    ) {
                        run.errored(root, new vs.TestMessage('A selected test disappeared. Refresh tests.'))
                        continue
                    }
                    // Never widen a partial run to a substring search or execute excluded tests.
                    const batches =
                        selection || wanted.length !== children.length
                            ? wanted.map((item) => [item])
                            : [wanted]
                    for (const batch of batches) {
                        if (!batch.length || abort.signal.aborted) break
                        batch.forEach((item) => run.started(item))
                        try {
                            const args = batch.length === 1 ? ['--exact', batch[0].id] : []
                            const report = await invokeTests(root.id, args, abort.signal)
                            const results = new Map(report.tests.map((entry) => [entry.name, entry]))
                            const locate = locations()
                            for (const item of batch) {
                                const result = results.get(item.id)
                                if (!result) {
                                    run.errored(
                                        item,
                                        new vs.TestMessage(
                                            report.diagnostics[0]?.message ||
                                                'Test disappeared. Refresh tests.',
                                        ),
                                    )
                                    continue
                                }
                                if (result.output)
                                    run.appendOutput(result.output.replace(/\r?\n/g, '\r\n'), undefined, item)
                                if (result.status === 'passed') run.passed(item)
                                else if (result.status === 'skipped') run.skipped(item)
                                else {
                                    const message = new vs.TestMessage(result.error?.message || 'Test failed')
                                    if (result.error) message.location = await locate(result.error)
                                    run.failed(item, message)
                                }
                            }
                        } catch (err) {
                            for (const item of batch) {
                                if (abort.signal.aborted) run.skipped(item)
                                else run.errored(item, new vs.TestMessage(String(err)))
                            }
                        }
                    }
                }
            } finally {
                lifetime.signal.removeEventListener('abort', cancel)
                subscription.dispose()
                run.end()
            }
        },
        true,
    )
    vs.workspace.textDocuments.forEach(opened)
    return vs.Disposable.from(
        vs.workspace.onDidOpenTextDocument(opened),
        watcher.onDidChange(changed),
        watcher.onDidCreate(changed),
        watcher.onDidDelete(deleted),
        new vs.Disposable(() => {
            lifetime.abort()
            pending.forEach(({ request }) => request.abort())
        }),
        controller,
    )
}
