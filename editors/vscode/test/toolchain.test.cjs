const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const os = require('node:os')
const { buildSync } = require('esbuild')
const { outputFiles } = buildSync({
    entryPoints: [require.resolve('../src/toolchain.ts')],
    platform: 'node',
    bundle: true,
    write: false,
})
const mod = { exports: {} }
require('node:vm').runInNewContext(outputFiles[0].text, {
    module: mod,
    require,
    process,
    exports: mod.exports,
})
const { checkouts, automatic, navigationServer, resolveToolchain, validate } = mod.exports
const binary = process.platform === 'win32' ? 'eidosc.exe' : 'eidosc'

function fixture(t) {
    const root = fs.mkdtempSync(path.join(os.tmpdir(), 'eidos #测试 '))
    t.after(() => fs.rmSync(root, { recursive: true, force: true }))
    function create(name, files) {
        const dir = path.join(root, name)
        for (const file of files) {
            const dest = path.join(dir, file)
            fs.mkdirSync(path.dirname(dest), { recursive: true })
            fs.writeFileSync(dest, '')
        }
        return dir
    }
    const library = ['src/builtins.txt', 'src/prelude.eidos', 'stdlib/collections.eidos']
    const sdk = [...library, 'manifest.json', 'bin/' + binary]
    return {
        bundled: create('bundled', sdk),
        local: create('local', sdk),
        checkout: create('checkout', [...library, 'compiler/Eidos.toml']),
        incomplete: create('broken', ['src/builtins.txt']),
    }
}

test('Quick Setup respects an explicit compiler and avoids ambiguous checkouts', (t) => {
    const { checkout, local, incomplete } = fixture(t)
    const roots = checkouts([incomplete, checkout, local])
    assert.equal(roots.length, 1)
    assert.equal(automatic('', roots).root, checkout)
    assert.equal(automatic('configured', roots).kind, 'configured')
    assert.equal(automatic('', []).kind, 'bundled')
    assert.equal(automatic('', [checkout, local]).kind, 'bundled')
    assert.equal(automatic('', [checkout, local], local).root, local)
})

test('library, SDK and configured compiler modes keep build and navigation roots paired', (t) => {
    const { bundled, local, checkout, incomplete } = fixture(t)
    const localExe = path.join(local, 'bin', binary)
    const bundledExe = path.join(bundled, 'bin', binary)
    const sources = resolveToolchain({ kind: 'library', root: checkout }, bundled, '')
    assert.equal(sources.server, bundledExe)
    assert.equal(sources.command, bundledExe)
    assert.equal(sources.env.EIDOS_SYSROOT, checkout)
    assert.equal(sources.env.EIDOS_RUNTIME_ROOT, bundled)
    const sdk = resolveToolchain({ kind: 'sdk', root: local }, bundled, '')
    assert.equal(sdk.command, localExe)
    assert.equal(sdk.server, bundledExe)
    assert.equal(sdk.env.EIDOS_SYSROOT, local)
    assert.equal(sdk.env.EIDOS_RUNTIME_ROOT, local)
    const custom = resolveToolchain({ kind: 'configured' }, bundled, localExe, { EIDOS_SYSROOT: checkout })
    assert.equal(custom.server, localExe)
    assert.equal(custom.env.EIDOS_SYSROOT, checkout)
    assert.equal(custom.env.EIDOS_RUNTIME_ROOT, local)
    assert.throws(() => resolveToolchain({ kind: 'library', root: incomplete }, bundled, ''), /library/)
    assert.throws(() => resolveToolchain({ kind: 'sdk', root: checkout }, bundled, ''), /SDK/)
})

test('a failed library probe rejects the selection', async (t) => {
    const { incomplete } = fixture(t)
    const missing = path.join(incomplete, 'bin', binary)
    await assert.rejects(validate({ server: missing, command: missing }), /Could not load/)
})

test('older configured SDKs keep the build compiler and sources when F12 needs the bundled server', (t) => {
    const { bundled, local, checkout } = fixture(t)
    const exe = path.join(local, 'bin', binary)
    const configured = resolveToolchain({ kind: 'configured' }, bundled, exe, { EIDOS_SYSROOT: checkout })
    const fallback = navigationServer(configured, bundled, { eidosSyntaxTree: true })
    assert.equal(fallback.command, exe)
    assert.equal(fallback.env.EIDOS_SYSROOT, checkout)
    assert.equal(fallback.env.EIDOS_RUNTIME_ROOT, local)
    assert.equal(fallback.server, path.join(bundled, 'bin', binary))
    assert.equal(navigationServer(fallback, bundled), fallback)
    assert.deepEqual(navigationServer(configured, bundled, { eidosLibraryDefinitions: true }), fallback)
    assert.equal(
        navigationServer(configured, bundled, { eidosLibraryDefinitions: true, eidosLibrarySymbols: true }),
        configured,
    )
    const custom = { ...configured, env: undefined }
    assert.equal(navigationServer(custom, bundled), custom)
})
