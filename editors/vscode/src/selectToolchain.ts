import * as vs from 'vscode'
import * as path from 'node:path'
import { automatic, checkouts, hasLibrary, hasSDK, Local, Selection, Toolchain } from './toolchain'

export const selectionKey = 'eidos.toolchain'
const recentKey = 'eidos.recentToolchains'

export function compilerPath() {
    return vs.workspace.getConfiguration('eidos').get<string>('compilerPath')?.trim() ?? ''
}

function roots() {
    const folders = vs.workspace.workspaceFolders ?? []
    return checkouts(folders.filter((f) => f.uri.scheme === 'file').map((f) => f.uri.fsPath))
}

export function quickSetup() {
    const doc = vs.window.activeTextEditor?.document
    const active = doc && vs.workspace.getWorkspaceFolder(doc.uri)?.uri.fsPath
    return automatic(compilerPath(), roots(), active)
}

export function describe(tool: Toolchain) {
    return [
        'Library · ' + (tool.env?.EIDOS_SYSROOT || process.env.EIDOS_SYSROOT || 'compiler default'),
        'Compiler · ' + tool.command,
        'Language server · ' + tool.server,
    ].join('\n')
}

export async function remember(context: vs.ExtensionContext, choice: Selection | undefined) {
    await context.workspaceState.update(selectionKey, choice)
    if (choice?.kind === 'sdk' || choice?.kind === 'library') {
        const others = context.globalState
            .get<Local[]>(recentKey, [])
            .filter((item) => item.kind !== choice.kind || item.root !== choice.root)
        await context.globalState.update(recentKey, [choice, ...others].slice(0, 5))
    }
}

type Item = vs.QuickPickItem & { choice: Selection | 'auto' | 'browseSDK' | 'browseLibrary' }

export async function pickToolchain(context: vs.ExtensionContext, active?: Toolchain) {
    const items: Item[] = [
        {
            label: '$(wand) Quick Setup',
            description: 'Follow compiler settings or workspace sources',
            choice: 'auto',
        },
        {
            label: '$(package) Bundled SDK',
            detail: context.asAbsolutePath('dist/sdk'),
            choice: { kind: 'bundled' },
        },
    ]
    const configured = compilerPath()
    if (configured)
        items.push({
            label: '$(settings-gear) Configured compiler',
            detail: configured,
            choice: { kind: 'configured' },
        })
    const seen = new Set<string>()
    function add(label: string, choice: Local) {
        const key = choice.kind + '/' + path.normalize(choice.root)
        if (seen.has(key)) return
        seen.add(key)
        items.push({ label, detail: choice.root, choice })
    }
    for (const root of roots())
        add('$(folder-opened) Workspace library · ' + path.basename(root), { kind: 'library', root })
    for (const root of [process.env.EIDOS_SYSROOT, process.env.EIDOS_SDK]) {
        if (!root || !hasLibrary(root)) continue
        add('$(book) Local library · ' + path.basename(root), { kind: 'library', root })
        if (hasSDK(root)) add('$(package) Local SDK · ' + path.basename(root), { kind: 'sdk', root })
    }
    for (const choice of context.globalState.get<Local[]>(recentKey, [])) {
        if (choice.kind === 'sdk' ? hasSDK(choice.root) : hasLibrary(choice.root))
            add(
                '$(history) Recent ' +
                    (choice.kind === 'sdk' ? 'SDK' : 'library') +
                    ' · ' +
                    path.basename(choice.root),
                choice,
            )
    }
    items.push(
        {
            label: '$(folder) Choose SDK folder…',
            description: 'Compiler, library and runtime',
            choice: 'browseSDK',
        },
        {
            label: '$(folder) Choose library source folder…',
            description: 'Use the bundled compiler',
            choice: 'browseLibrary',
        },
    )
    const picked = await vs.window.showQuickPick(items, {
        title: 'Eidos · Select Toolchain',
        placeHolder: active ? 'Current · ' + active.label : 'Choose an SDK or library for this workspace',
        matchOnDetail: true,
    })
    if (!picked) return
    const choice = picked.choice
    if (choice === 'auto' || typeof choice !== 'string') return choice
    const sdk = choice === 'browseSDK'
    const [folder] =
        (await vs.window.showOpenDialog({
            title: sdk
                ? 'Choose the SDK folder containing bin and manifest.json'
                : 'Choose the folder containing src and stdlib',
            canSelectFolders: true,
            canSelectFiles: false,
            canSelectMany: false,
            openLabel: sdk ? 'Use SDK' : 'Use Library',
        })) ?? []
    if (folder) return { kind: sdk ? 'sdk' : 'library', root: folder.fsPath } as Local
}
