import * as vs from 'vscode'
import * as path from 'node:path'
import { execFile } from 'node:child_process'
import { readFile } from 'node:fs/promises'
import type { Toolchain } from './toolchain'

export type Span = { path: string; startByte: number; endByte: number }
// The compiler indexes UTF-8. VS Code positions count UTF-16 code units.
function position(bytes: Buffer, offset: number) {
    const prefix = bytes.toString('utf8', 0, offset).replace(/^\uFEFF/, '')
    const lines = prefix.split(/\r\n|\r|\n/)
    return new vs.Position(lines.length - 1, lines[lines.length - 1].length)
}

export function locations() {
    const files = new Map<string, Promise<Buffer>>()
    return async (span: Partial<Span>) => {
        const { path: file, startByte, endByte } = span
        if (!file || startByte === undefined || endByte === undefined) return
        if (!files.has(file)) files.set(file, readFile(file))
        const bytes = await files.get(file)!
        return new vs.Location(
            vs.Uri.file(file),
            new vs.Range(position(bytes, startByte), position(bytes, endByte)),
        )
    }
}

export function report<T>(
    tool: Toolchain,
    action: 'test' | 'expand',
    target: string,
    selection: string[],
    signal: AbortSignal,
) {
    return new Promise<T>((resolve, reject) => {
        execFile(
            tool.server,
            [action, target, '--json', ...selection],
            {
                cwd: path.dirname(target),
                env: { ...process.env, ...tool.env },
                windowsHide: true,
                maxBuffer: 32 * 1024 * 1024,
                signal,
            },
            (err, stdout, stderr) => {
                // Exit code 1 carries normal failures and project diagnostics.
                if (err && err.code !== 1) return reject(Error(stderr || err.message))
                try {
                    const report = JSON.parse(stdout)
                    if (
                        !Array.isArray(report[action === 'test' ? 'tests' : 'steps']) ||
                        !Array.isArray(report.diagnostics)
                    )
                        throw Error('Invalid eidosc ' + action + ' report')
                    resolve(report)
                } catch (error) {
                    reject(Error(stderr || String(error)))
                }
            },
        )
    })
}
