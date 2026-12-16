[CmdletBinding()]
param([string]$Compiler, [switch]$Capture)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '../..')).Path
if (!$Compiler) {
    if (Test-Path -LiteralPath (Join-Path $root 'Cargo.toml')) {
        $manifest = Join-Path $root 'Cargo.toml'
        cargo build --manifest-path $manifest --release --locked --bin eidosc
        if ($LASTEXITCODE) { throw 'Cannot build eidosc' }
        $build = cargo metadata --manifest-path $manifest --no-deps --format-version 1 --locked | ConvertFrom-Json
        $Compiler = Join-Path $build.target_directory 'release/eidosc.exe'
    } else {
        $Compiler = 'eidosc'
    }
}
$target = (New-Item -ItemType Directory -Force -Path (Join-Path $PSScriptRoot 'target')).FullName
$obj = Join-Path $target 'd3d11.obj'
$exe = Join-Path $target 'triangle.exe'
clang -std=c11 -O2 -Wall -Wextra -Werror -c (Join-Path $PSScriptRoot 'd3d11.c') -o $obj
if ($LASTEXITCODE) { throw 'Cannot compile the Direct3D bindings' }
& $Compiler build (Join-Path $PSScriptRoot 'main.eidos') --link $obj -o $exe
if ($LASTEXITCODE) { throw 'Cannot build the Eidos example' }
if ($Capture) {
    if (Test-Path -LiteralPath 'triangle.ppm') { throw 'Choose an output directory without triangle.ppm' }
    $messages = & $exe --capture
    if ($messages -or $LASTEXITCODE -or !(Test-Path -LiteralPath 'triangle.ppm')) {
        throw "Could not capture the frame. $messages"
    }
} else {
    & $exe
    if ($LASTEXITCODE) { throw "Triangle exited with code $LASTEXITCODE" }
}
