[CmdletBinding(DefaultParameterSetName = 'Play')]
param(
    [string]$Compiler = $env:EIDOSC,
    [Parameter(ParameterSetName = 'Demo')]
    [switch]$Demo,
    [Parameter(ParameterSetName = 'Replay')]
    [AllowEmptyString()]
    [string]$Replay
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
$windowsHost = $env:OS -eq 'Windows_NT'
$binary = if ($windowsHost) { 'eidosc.exe' } else { 'eidosc' }
if (!$Compiler) {
    $sdk = if ($env:EIDOS_RUNTIME_ROOT) { $env:EIDOS_RUNTIME_ROOT } else { Join-Path $root 'target/eidos-sdk' }
    $bundled = Join-Path $sdk "bin/$binary"
    $Compiler = if (Test-Path -LiteralPath $bundled -PathType Leaf) { $bundled } else { $binary }
}
$command = Get-Command $Compiler -CommandType Application -TotalCount 1 -ErrorAction SilentlyContinue
$hint = 'Ion Relay requires the Eidos 1.2 SDK or newer. Pass -Compiler with the path to its bin/eidosc executable.'
if (!$command) { throw "Cannot find $Compiler. $hint" }
$Compiler = $command.Source
$version = & $Compiler --version
if ($LASTEXITCODE -or "$version" -notmatch '^eidosc (\d+\.\d+\.\d+)\b' -or [version]$Matches[1] -lt [version]'1.2.0') {
    throw "Unsupported compiler at $Compiler ($version). $hint"
}

$sysroot = $env:EIDOS_SYSROOT
$runtime = $env:EIDOS_RUNTIME_ROOT
Push-Location -LiteralPath $root
try {
    if (!$runtime) { $env:EIDOS_RUNTIME_ROOT = Split-Path (Split-Path $Compiler) }
    if (!$sysroot) { $env:EIDOS_SYSROOT = $env:EIDOS_RUNTIME_ROOT }
    if (!(Test-Path -LiteralPath (Join-Path $env:EIDOS_RUNTIME_ROOT 'manifest.json') -PathType Leaf)) {
        throw 'Set EIDOS_RUNTIME_ROOT to the unpacked Eidos SDK directory containing manifest.json.'
    }
    $target = (New-Item -ItemType Directory -Force -Path 'target').FullName
    $build = @('build', 'examples/tanks', '--locked', '--offline')
    if (!$windowsHost) {
        $game = Join-Path $target 'tanks'
        $cc = if ($env:CLANG) { $env:CLANG } else { 'cc' }
        & $Compiler @build --entry main --emit lib -o "$game.a"
        if ($LASTEXITCODE) { throw 'Cannot build the game archive' }
        & $cc -std=c11 -O2 -no-pie packages/game-tui/terminal.c "$game.a" -o $game
    } else {
        $adapter = Join-Path $target 'tui.obj'
        $game = Join-Path $target 'tanks.exe'
        $clang = if ($env:CLANG) { $env:CLANG } else { 'clang' }
        & $clang -std=c11 -O2 -c packages/game-tui/terminal.c -o $adapter
        if ($LASTEXITCODE) { throw 'Cannot compile the terminal adapter' }
        & $Compiler @build --link $adapter -o $game
    }
    if ($LASTEXITCODE) { throw 'Cannot build Ion Relay' }

    if ($Demo) {
        & $game --demo
    } elseif ($PSBoundParameters.ContainsKey('Replay')) {
        & $game --replay $Replay
    } else {
        & $game
    }
    if ($LASTEXITCODE) { throw "Ion Relay exited with code $LASTEXITCODE" }
} finally {
    $env:EIDOS_SYSROOT = $sysroot
    $env:EIDOS_RUNTIME_ROOT = $runtime
    Pop-Location
}
