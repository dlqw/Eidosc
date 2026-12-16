[CmdletBinding(DefaultParameterSetName = 'Play')]
param(
    [string]$Compiler,
    [Parameter(ParameterSetName = 'Demo')]
    [switch]$Demo,
    [Parameter(ParameterSetName = 'Replay')]
    [AllowEmptyString()]
    [string]$Replay
)

$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '../..')
try {
    if (!$Compiler -and (Test-Path -LiteralPath 'Cargo.toml')) {
        cargo build --locked --release
        if ($LASTEXITCODE) { throw 'Cannot build eidosc' }
        $target = (cargo metadata --no-deps --format-version 1 --locked | ConvertFrom-Json).target_directory
        $Compiler = Join-Path $target 'release/eidosc.exe'
    } else {
        if (!$Compiler) { $Compiler = 'eidosc' }
        $target = (New-Item -ItemType Directory -Force -Path 'target').FullName
    }
    $adapter = Join-Path $target 'tui.obj'
    $game = Join-Path $target 'tanks.exe'
    clang -std=c11 -O2 -c packages/game-tui/terminal.c -o $adapter
    if ($LASTEXITCODE) { throw 'Cannot compile the terminal adapter' }
    & $Compiler build examples/tanks --locked --link $adapter -o $game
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
    Pop-Location
}
