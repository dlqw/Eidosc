import * as vs from 'vscode'
import * as path from 'node:path'
import type { LanguageClient } from 'vscode-languageclient/node'
import type { Span } from './report'

type Issue = Partial<Span> & { message: string; severity?: string; code?: string }
type Case = Span & {
    name: string
    status: 'listed' | 'passed' | 'failed' | 'skipped'
    output: string
    error: Issue | null
}
export type TestReport = {
    tests: Case[]
    diagnostics: Issue[]
    passed: number
    failed: number
    skipped: number
    unchanged?: number
}
type Reply = {
    status: number
    cache: 'unchanged' | 'partial' | 'miss' | 'error'
    elapsedNanos?: number
    diagnostics: Issue[]
    output?: string
    report?: TestReport
    requiresProcess?: boolean
}

export function available(server?: LanguageClient): server is LanguageClient {
    return !!(
        vs.workspace.isTrusted &&
        server?.isRunning() &&
        server.initializeResult?.capabilities.experimental?.eidosCompilerService === true
    )
}

// Only a preflight refusal permits a retry in another process. A lost
// connection could mean tests with side effects have already completed.
export async function request(
    server: LanguageClient,
    action: string,
    target: string,
    args: string[],
    output?: string,
    signal?: AbortSignal,
) {
    signal?.throwIfAborted()
    const token = new vs.CancellationTokenSource()
    const cancel = () => token.cancel()
    signal?.addEventListener('abort', cancel)
    try {
        const reply = await server.sendRequest<Reply>(
            'eidos/' + action,
            { path: target, cwd: path.dirname(target), args, output },
            token.token,
        )
        signal?.throwIfAborted()
        if (!Number.isInteger(reply?.status) || !Array.isArray(reply.diagnostics))
            throw Error('Invalid compiler service response')
        if (reply.requiresProcess === true && action === 'test' && reply.status === 0 && !reply.report)
            return undefined
        return reply
    } finally {
        signal?.removeEventListener('abort', cancel)
        token.dispose()
    }
}

export function testReport(reply: Reply): TestReport {
    if (reply.report && Array.isArray(reply.report.tests) && Array.isArray(reply.report.diagnostics))
        return reply.report
    if (reply.status && reply.diagnostics.length)
        return { tests: [], diagnostics: reply.diagnostics, passed: 0, failed: 0, skipped: 0 }
    throw Error('Invalid compiler service test report')
}

export function show(channel: vs.OutputChannel, action: string, target: string, reply: Reply) {
    const issue = (entry: Issue) => {
        const file = entry.path ? entry.path + ' ' : ''
        const code = entry.code ? '[' + entry.code + '] ' : ''
        channel.appendLine(file + code + entry.message)
    }
    channel.appendLine('\n' + action + ' ' + target)
    reply.diagnostics.forEach(issue)
    if (reply.output) channel.appendLine(reply.output)
    if (reply.report) {
        const report = testReport(reply)
        report.diagnostics.forEach(issue)
        for (const test of report.tests) {
            channel.appendLine(test.status.toUpperCase() + '  ' + test.name)
            if (test.output) channel.appendLine(test.output.trimEnd())
            if (test.error) issue(test.error)
        }
        channel.appendLine(
            report.passed +
                ' passed   ' +
                report.failed +
                ' failed   ' +
                report.skipped +
                ' skipped' +
                (report.unchanged ? '   ' + report.unchanged + ' unchanged' : ''),
        )
    }
    const elapsed =
        reply.elapsedNanos === undefined ? '' : ' in ' + (reply.elapsedNanos / 1e6).toFixed(1) + ' ms'
    channel.appendLine((reply.status === 0 ? 'Done' : 'Failed') + elapsed + ' · analysis ' + reply.cache)
    channel.show(true)
}
