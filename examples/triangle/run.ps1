[CmdletBinding()]
param(
    [string]$Compiler,
    [switch]$Capture,
    [string]$OutputDirectory = (Join-Path $PSScriptRoot 'target')
)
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
$target = (New-Item -ItemType Directory -Force -Path $OutputDirectory).FullName
$obj = Join-Path $target 'triangle.obj'
$exe = Join-Path $target 'triangle.exe'
& $Compiler emit (Join-Path $PSScriptRoot 'main.eidos') --freestanding --emit obj -o $obj
if ($LASTEXITCODE) { throw 'Cannot compile the Eidos example' }
lld-link /nologo /nodefaultlib /subsystem:windows /entry:ed_start "/out:$exe" $obj kernel32.lib user32.lib shell32.lib d3d11.lib d3dcompiler.lib dxguid.lib
if ($LASTEXITCODE) { throw 'Cannot link the Eidos example with the Windows SDK' }
if ($Capture) {
    if (Test-Path -LiteralPath 'triangle.ppm') { throw 'Choose an output directory without triangle.ppm' }
    $process = Start-Process -FilePath $exe -ArgumentList '--capture' -WorkingDirectory $PWD.Path -WindowStyle Hidden -Wait -PassThru
    if ($process.ExitCode -or !(Test-Path -LiteralPath 'triangle.ppm')) {
        throw "Could not capture the frame. Exit code $($process.ExitCode)"
    }
} else {
    $process = Start-Process -FilePath $exe -Wait -PassThru
    if ($process.ExitCode) { throw "Triangle exited with code $($process.ExitCode)" }
}
