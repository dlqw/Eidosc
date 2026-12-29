const fs = require('node:fs')
const path = require('node:path')
const { execFileSync } = require('node:child_process')
const { createHash } = require('node:crypto')
const { createVSIX } = require('@vscode/vsce')
const { version, name } = require('./package.json')

// SDK builds with the same version can have different LSP implementations.
// In particular, definitionProvider alone only guarantees local navigation.
function checkServer(binary, root) {
    function frame(message) {
        const payload = JSON.stringify({ jsonrpc: '2.0', ...message })
        return 'Content-Length: ' + Buffer.byteLength(payload) + '\r\n\r\n' + payload
    }
    const input = [
        { id: 1, method: 'initialize', params: { capabilities: {} } },
        { id: 2, method: 'shutdown', params: null },
        { method: 'exit', params: null },
    ]
        .map(frame)
        .join('')
    const reply = execFileSync(binary, ['lsp'], {
        input,
        encoding: 'utf8',
        env: { ...process.env, EIDOS_SYSROOT: root, EIDOS_RUNTIME_ROOT: root },
        timeout: 15000,
        windowsHide: true,
    })
    const init = JSON.parse(reply.split(/Content-Length: \d+\r\n\r\n/)[1])
    if (!init.result?.capabilities?.experimental?.eidosLibraryDefinitions)
        throw Error('SDK lacks F12 navigation to library sources. Rebuild the SDK from this checkout.')
    if (!init.result.capabilities.experimental.eidosLibrarySymbols)
        throw Error('SDK lacks the library search index. Rebuild the SDK from this checkout.')
    if (!init.result.capabilities.experimental.eidosExpansionTrace)
        throw Error('SDK lacks macro steps. Rebuild the SDK from this checkout.')
    if (
        !init.result.capabilities.documentFormattingProvider ||
        !init.result.capabilities.documentRangeFormattingProvider
    )
        throw Error('SDK lacks document or selection formatting. Rebuild the SDK from this checkout.')
    const triggers = init.result.capabilities.documentOnTypeFormattingProvider
    const chars = [triggers?.firstTriggerCharacter, ...(triggers?.moreTriggerCharacter ?? [])]
    if (!chars.includes(';') || !chars.includes('}'))
        throw Error('SDK lacks on-type formatting. Rebuild the SDK from this checkout.')
}

function build() {
    const sdk = process.env.EIDOS_SDK
    if (!sdk) throw Error('Set EIDOS_SDK to an unpacked standalone SDK for this platform.')
    const exe = process.platform === 'win32' ? 'eidosc.exe' : 'eidosc'
    const manifest = fs.readFileSync(path.join(sdk, 'manifest.json'))
    const { files, host, format } = JSON.parse(manifest)
    const hosts = {
        'win32-x64': 'x86_64-pc-windows-msvc',
        'linux-x64': 'x86_64-unknown-linux-gnu',
        'linux-arm64': 'aarch64-unknown-linux-gnu',
    }
    const target = process.platform + '-' + process.arch
    if (format !== 1 || !host || hosts[target] !== host || !files['bin/' + exe])
        throw Error('Incompatible Eidos SDK for ' + target)
    const dest = path.join(__dirname, 'dist', 'sdk')
    for (const [file, hash] of Object.entries(files)) {
        if (path.isAbsolute(file) || file.includes('\\') || file.split('/').includes('..'))
            throw Error('Invalid SDK path ' + file)
        const bytes = fs.readFileSync(path.join(sdk, file))
        if (createHash('sha256').update(bytes).digest('hex') !== hash)
            throw Error('SDK checksum mismatch for ' + file)
        const output = path.join(dest, file)
        fs.mkdirSync(path.dirname(output), { recursive: true })
        fs.writeFileSync(output, bytes, { mode: file === 'bin/' + exe ? 0o755 : 0o644 })
    }
    fs.writeFileSync(path.join(dest, 'manifest.json'), manifest)
    const actual = execFileSync(path.join(dest, 'bin', exe), ['--version'], { encoding: 'utf8' })
    if (actual.trim().split(' ')[1] !== version) throw Error('Expected Eidos ' + version)
    checkServer(path.join(dest, 'bin', exe), dest)
    const licenses = []
    for (const [dir, pkg] of Object.entries(require('./package-lock.json').packages)) {
        if (!dir || pkg.dev) continue
        const file = fs.readdirSync(dir).find((f) => /^licen[sc]e(\.txt|\.md)?$/i.test(f))
        if (!file) throw Error('License missing for ' + dir)
        licenses.push(
            dir.split('/').pop() + ' ' + pkg.version + '\n' + fs.readFileSync(path.join(dir, file), 'utf8'),
        )
    }
    fs.writeFileSync('dist/ThirdPartyNotices.txt', licenses.join('\n\n'))
    return createVSIX({
        packagePath: name + '-' + target + '-' + version + '.vsix',
        baseContentUrl: 'https://github.com/dlqw/Eidosc/blob/eidosc-v' + version + '/editors/vscode/',
        target,
        dependencies: false,
        allowMissingRepository: true,
        skipLicense: true,
    })
}
build().catch((err) => {
    console.error(err)
    process.exitCode = 1
})
