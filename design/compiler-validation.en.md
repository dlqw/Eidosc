# Compiler verification for maintainers

Use the [native rebuild script](../scripts/bootstrap/native_stages.py) with an SDK for the current host, LLVM and a linker. Choose a new output directory. Each stage rebuilds the runtime and the compiler. The script checks that stages two and three agree on both artifacts, then checks the compiler sources with the last stage.

```sh
python scripts/bootstrap/native_stages.py /path/to/sdk/bin/eidosc linux-x64 /path/to/build
```

Use `win64` or `linux-arm64` and the corresponding SDK on those hosts.

## Check timing

For field-access comparisons, set `$previous` to the baseline compiler. Use identical input files for both runs.

```powershell
python -B scripts/bootstrap/test_fields.py $compiler --baseline $previous --original-only --samples 6
```

### Repeated checks and runtime validation

Point `EIDOS_RUNTIME_ROOT` at an unpacked SDK. Set `$compiler` to the rebuilt driver and `$results` to a fresh output path.

```powershell
$env:EIDOS_SYSROOT = (Get-Location).Path
python scripts/bootstrap/test_maintenance.py $compiler -v
python scripts/bootstrap/test_native.py $compiler $env:EIDOS_RUNTIME_ROOT -v
python scripts/bootstrap/test_runtime.py $compiler -v
python scripts/bootstrap/test_fields.py $compiler
python scripts/bootstrap/measure_check.py $compiler $results --samples 7
```

To replay a saved corpus in a Linux guest, select the matching runtime object, QEMU executable, kernel and tools archive. Use a fresh directory for `$guestResults`.

```powershell
python scripts/bootstrap/replay_runtime.py $compiler $runtime $env:EIDOS_TEST_CORPUS $guestResults x86_64 --qemu $qemu --kernel $kernel --tools $tools
```

Run lifetime checks on Windows and in the Linux guest with the same input programs.

```powershell
$winRuntime = Join-Path $env:EIDOS_RUNTIME_ROOT 'objects/x86_64-pc-windows-msvc/standalone/eidos_format.o'
python scripts/bootstrap/test_lifetimes.py $compiler $winRuntime "$results/win64" win64
python scripts/bootstrap/test_lifetimes.py $compiler $runtime "$results/linux-x64" x86_64 --qemu $qemu --kernel $kernel --tools $tools
```

## Test the compiler

Use a compiler rebuilt from the current sources. Keep `EIDOS_RUNTIME_ROOT` pointed at the standalone SDK. For an isolated rebuild from an intact Windows SDK, run `python -B scripts/bootstrap/selfhost.py --sdk $sdk $out` with a new output directory.

```powershell
$env:EIDOS_SYSROOT = (Get-Location).Path
& $compiler check compiler --offline --locked
python -B scripts/bootstrap/test_maintenance.py $compiler
python -B scripts/bootstrap/test_cli.py $compiler -v
python -B scripts/bootstrap/test_scaffold.py $compiler -v
python -B scripts/bootstrap/test_effects_14.py $compiler -v
python -B scripts/bootstrap/test_short_names.py $compiler -v
python -B scripts/bootstrap/measure_source.py --compiler $compiler
python -B scripts/bootstrap/test_fields.py $compiler --samples 3
```

Run `python -B scripts/bootstrap/test_unit_statements.py $compiler -v` to verify block results, effects and diagnostics. A 1.1 SDK may need two successive upgrades. Fetch the intermediate commits and build them in order. Skip the first bridge if the SDK supports selective imports. With a 1.2 SDK skip both syntax bridges and keep the metadata and 1.3.1 revisions. With a 1.3.1 SDK the effect transition runs automatically.

```powershell
git fetch origin 1202699ebec6ef2ac8c9812b7127cdd35280c350
git fetch origin 4a8c6d5ce03d7a07ac4b9c063aed4adb87da3330
git fetch origin 698ad4158c68c4a6cb0a4dde029f5a2a879d5cc5
python -B scripts/bootstrap/selfhost.py --sdk --bridge 519a71cb779ad5087c3aeb1062c3b07c3d7b9555 --bridge 1202699ebec6ef2ac8c9812b7127cdd35280c350 --bridge 4a8c6d5ce03d7a07ac4b9c063aed4adb87da3330 --bridge 698ad4158c68c4a6cb0a4dde029f5a2a879d5cc5 $sdk $out
```

Each bridge uses its own compiler, runtime and library sources. The two final generations use the checkout under test.

For a broad change to call spelling, format disposable copies of both revisions with the same compiler. Run `python -B scripts/bootstrap/measure_source.py <checkout> --compiler $compiler` on each. Compare `qualified_calls` and `prefix_chars` alongside `method_calls`, `import_chars` and total handwritten `nonwhite` characters. The parser excludes constructor calls and functions passed as values from the prefix count. Measure `check <project> --locked --offline --timings` separately. Alternate the order on an idle host and report median resolution, type solving and total checking times. Keep the compiler fixed to isolate source changes.

### Compatibility checks for the deprecated Rust seed

The full suite invokes `rustc`, Clang and `llvm-as`. If necessary, set `CLANG` to its executable path. Runtime sources outside the compiler's Rust module tree need a separate formatting check.

```powershell
cargo fmt --all --check
rustfmt --edition 2024 --check src/native/runtime.rs src/native/registration.rs runtime/format.rs
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
```

[Ownership tests](../tests/generated/ownership.rs) generate 64 sets of lists per seed, rearranging, copying and dropping arrays in the first eight nodes while retaining suffixes. An independent array model provides expected results. The tests compare the interpreter, LLVM at two specialization budgets with reuse enabled and disabled, and the Rust backend.

[Mutation tests](../tests/generated/mutation.rs) mutate examples 512 times. Accepted inputs must format idempotently and produce IR that `llvm-as` accepts. Set `LLVM_AS` to override its path. The tests cycle through specialization budgets 0, 1 and 4096 and minimize failures by line and then Unicode character while preserving the diagnostic and failing phase.

The [typed generator](../tests/generated/typed.rs) builds 32 expressions involving arithmetic, recursive data, higher-order polymorphism, comparison and lazy branches. It independently computes values and effect order. The [reducer](../tests/generated/reduce.rs) removes functions and simplifies expressions while preserving the failing stage. To reproduce a seed in PowerShell, run the following commands.

```powershell
$env:EIDOS_TEST_SEED = "20261215"
cargo test --locked --test generated
Remove-Item Env:EIDOS_TEST_SEED
```
