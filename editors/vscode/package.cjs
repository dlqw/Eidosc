const fs = require('node:fs')
const path = require('node:path')
const { execFileSync } = require('node:child_process')
const { createVSIX } = require('@vscode/vsce')
const { version, name } = require('./package.json')

function build() {
    const root = path.resolve(__dirname, '../..')
    const exe = process.platform === 'win32' ? 'eidosc.exe' : 'eidosc'
    execFileSync('cargo', ['build', '--release', '--locked', '--bin', 'eidosc'], {
        cwd: root,
        stdio: 'inherit',
    })
    const { target_directory } = JSON.parse(
        execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], {
            cwd: root,
            encoding: 'utf8',
        }),
    )
    fs.copyFileSync(path.join(target_directory, 'release', exe), path.join('dist', exe))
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
    const target = process.platform + '-' + process.arch
    return createVSIX({
        packagePath: name + '-' + target + '-' + version + '.vsix',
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
