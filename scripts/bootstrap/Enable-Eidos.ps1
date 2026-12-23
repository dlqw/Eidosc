# Run from the unpacked Windows SDK. Only this process and its children
# use the selected compiler, standard library and runtime.
$bin = Join-Path $PSScriptRoot 'bin'
$compiler = Join-Path $bin 'eidosc.exe'
if (!(Test-Path -LiteralPath $compiler -PathType Leaf)) { throw "Missing compiler at $compiler" }
$env:EIDOS_SYSROOT = $PSScriptRoot
$env:EIDOS_RUNTIME_ROOT = $PSScriptRoot
if (($env:Path -split ';')[0] -ne $bin) { $env:Path = "$bin;$env:Path" }
& $compiler doctor
