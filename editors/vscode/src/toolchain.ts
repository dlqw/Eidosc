import { execFile } from 'node:child_process'
import { existsSync, statSync } from 'node:fs'
import * as path from 'node:path'
import { promisify } from 'node:util'

const binary = process.platform === 'win32' ? 'eidosc.exe' : 'eidosc'

export type Local = { kind: 'library' | 'sdk'; root: string }
export type Selection = Local | { kind: 'bundled' | 'configured' }
export type Toolchain = {
    label: string
    command: string
    server: string
    env?: { EIDOS_SYSROOT: string; EIDOS_RUNTIME_ROOT: string }
}

function file(name: string) {
    return statSync(name, { throwIfNoEntry: false })?.isFile() === true
}

export function hasLibrary(root: string) {
    return (
        path.isAbsolute(root) &&
        ['src/prelude.eidos', 'src/builtins.txt', 'stdlib/collections.eidos'].every((relative) =>
            file(path.join(root, relative)),
        )
    )
}

export function hasSDK(root: string) {
    return hasLibrary(root) && file(path.join(root, 'manifest.json')) && file(path.join(root, 'bin', binary))
}

// Only offer sources from the workspace. Never run a binary discovered in
// an opened repository as part of automatic configuration.
export function checkouts(folders: string[]) {
    return folders.filter((dir) => file(path.join(dir, 'compiler', 'Eidos.toml')) && hasLibrary(dir))
}

export function automatic(configured: string, roots: string[], active?: string): Selection {
    if (configured) return { kind: 'configured' }
    const root = active && roots.includes(active) ? active : roots.length === 1 ? roots[0] : undefined
    return root ? { kind: 'library', root } : { kind: 'bundled' }
}

export function resolveToolchain(
    choice: Selection,
    bundled: string,
    configured: string,
    env: NodeJS.ProcessEnv = process.env,
): Toolchain {
    const server = path.join(bundled, 'bin', binary)
    if (choice.kind === 'configured') {
        if (!path.isAbsolute(configured) || !file(configured))
            throw Error('Set eidos.compilerPath to an existing absolute executable path.')
        const bin = path.dirname(configured)
        const sdk = path.dirname(bin)
        const standalone = path.basename(bin).toLowerCase() === 'bin' && hasSDK(sdk)
        return {
            label: 'Configured compiler',
            command: configured,
            server: configured,
            env: standalone
                ? {
                      EIDOS_SYSROOT: env.EIDOS_SYSROOT || sdk,
                      EIDOS_RUNTIME_ROOT: env.EIDOS_RUNTIME_ROOT || sdk,
                  }
                : undefined,
        }
    }
    if (choice.kind === 'bundled' && !existsSync(server))
        return { label: 'PATH', command: 'eidosc', server: 'eidosc' }
    if (!file(server)) throw Error('The bundled language server is missing. Reinstall Eidos IDE.')
    const root = choice.kind === 'library' || choice.kind === 'sdk' ? choice.root : bundled
    if (!hasLibrary(root))
        throw Error('No Eidos library found in ' + root + '. Select the folder containing src and stdlib.')
    if (choice.kind === 'sdk' && !hasSDK(root))
        throw Error('Select an unpacked SDK containing manifest.json and bin/' + binary + '.')
    const sdk = choice.kind === 'sdk' ? root : bundled
    const label =
        choice.kind === 'bundled'
            ? 'Bundled SDK'
            : (choice.kind === 'sdk' ? 'SDK · ' : 'Library · ') + path.basename(root)
    // The extension supplies the navigation-capable server even for an older
    // SDK. Both the selected build compiler and the server read the same files.
    return {
        label,
        command: path.join(sdk, 'bin', binary),
        server,
        env: { EIDOS_SYSROOT: root, EIDOS_RUNTIME_ROOT: sdk },
    }
}

// Early SDKs advertised definitionProvider for workspace symbols only.
// Preserve explicitly configured builds and environment overrides. A loose
// custom executable has no known SDK layout, so leave its server alone.
export function navigationServer(tool: Toolchain, bundled: string, experimental: unknown): Toolchain {
    if (tool.server !== tool.command || !tool.env) return tool
    const features = experimental as { eidosLibraryDefinitions?: boolean; eidosLibrarySymbols?: boolean }
    if (features?.eidosLibraryDefinitions && features.eidosLibrarySymbols) return tool
    const server = path.join(bundled, 'bin', binary)
    if (server === tool.server || !file(server)) return tool
    return { ...tool, label: tool.label + ' · Bundled LSP', server }
}

export async function validate(tool: Toolchain) {
    const options = { env: { ...process.env, ...tool.env }, windowsHide: true, timeout: 15000 }
    // --capabilities loads the library without opening or running a user program.
    for (const exe of new Set([tool.server, tool.command])) {
        try {
            await promisify(execFile)(exe, ['--capabilities'], options)
        } catch (err) {
            throw Error('Could not load the selected Eidos library. ' + (err as Error).message)
        }
    }
}
