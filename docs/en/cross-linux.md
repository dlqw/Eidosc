# Cross-compile for Linux from Windows

The Windows SDK can build Linux executables for x86-64 and AArch64. The [readings example](../../examples/readings.eidos) uses only the bundled runtime, so you can copy a single executable to each Linux machine.

## Choose the target

Use `eidosc build` and run the executable on the target machine. The `run` command starts the program on the compiler's host. In the 1.11.0 development build it rejects a different target before compilation, even if you supply a Linux runtime object with `--runtime-object`.

[Enable the SDK](compiler.md) in PowerShell and change to the repository root. If you downloaded the example separately, replace `examples/readings.eidos` with its path. Make sure LLVM’s `opt`, `llc` and `ld.lld` are on your search path.

```powershell
New-Item -ItemType Directory -Force -Path target | Out-Null
eidosc build examples/readings.eidos --standalone --offline --target x86_64-unknown-linux-gnu -o target/readings-x86_64
eidosc build examples/readings.eidos --standalone --offline --target aarch64-unknown-linux-gnu -o target/readings-aarch64
```

`--target` selects the operating system and processor that will run the program. Use `--standalone` to link the matching runtime from the SDK. If your application calls external functions, provide implementations built for the same Linux target.

## Inspect and run the executables

You can check the architecture and dynamic dependencies before copying either file.

```powershell
llvm-readobj --file-headers --needed-libs target/readings-x86_64 target/readings-aarch64
```

Look for `EM_X86_64` in the first file’s `Machine` field and `EM_AARCH64` in the second. Both `NeededLibraries` lists are empty for this example.

Copy `target/readings-aarch64` to an AArch64 Linux machine. In the destination directory, grant execute permission and run the program. On x86-64 Linux, copy `target/readings-x86_64` instead and use `readings-x86_64` in both commands. Both versions print the same result.

```sh
chmod +x readings-aarch64
./readings-aarch64
```

```text
(42, [3, 7], [42, 43, 44])
```

## Create a static archive

If another build tool will link the executable, use `--emit lib`. This example also requires `llvm-objcopy` and `llvm-ar`. Specifying `--entry main` packages the program and runtime objects together.

```powershell
eidosc build examples/readings.eidos --target aarch64-unknown-linux-gnu --emit lib --entry main --offline -o target/readings.a
llvm-ar t target/readings.a
```

`llvm-ar` lists `module.o` and `runtime.o`. To expose library functions to another program, omit `--entry main` and follow the [compiler guide](compiler.md) to declare the exports.
