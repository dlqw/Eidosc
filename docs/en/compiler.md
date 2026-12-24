# The Eidos 1.6.0 compiler

The [Rust seed compiler](../../src/main.rs) is deprecated. Use the [self-hosted compiler](../../compiler/src/main.eidos) for new language work. Cargo commands on this page cover the historical implementation and its compatibility tests. The optional `--emit rust` backend remains available.

## Use the standalone SDK

Extract the SDK for your platform. In PowerShell, run `& .\Enable-Eidos.ps1` from the extracted directory. The script selects this SDK for the current session and runs `eidosc doctor`. If an old launcher still takes precedence, check `Get-Command eidosc -All`. The selected executable should be the SDK's `bin\eidosc.exe`.

On Linux, run these commands from the extracted directory. In either shell, you can then change to a project directory and run `eidosc help` or `eidosc learn`. The interpreter works without LLVM.

```sh
export EIDOS_SYSROOT="$PWD" EIDOS_RUNTIME_ROOT="$PWD"
export PATH="$PWD/bin:$PATH"
eidosc doctor
```

From the unpacked SDK root, check the compiler sources and build [the readings example](../../examples/readings.eidos). Replace the input path with the location of your copy. Pass `--standalone` to use the runtime objects listed in `manifest.json`. Install LLVM's `opt` and `llc`, plus `ld.lld` on Linux or `lld-link` and the Windows SDK import libraries on Windows.

```powershell
& .\bin\eidosc.exe check compiler --locked --offline
& .\bin\eidosc.exe build ..\readings.eidos --standalone --offline --no-cache -o ..\readings.exe
& ..\readings.exe
```

```sh
./bin/eidosc check compiler --locked --offline
./bin/eidosc build ../readings.eidos --standalone --offline --no-cache -o ../readings
../readings
```

The program prints `(42, [3, 7], [42, 43, 44])`.

## Find a command

Run `eidosc` to see a short list of examples for the current directory. Use `eidosc --help` for the complete catalog. Both `eidosc help build` and `eidosc build -h` show the available build options. A misspelled command or flag can suggest a correction and exits with status 2. Arguments after `--` belong to the program when using `run`, `interpret` or `eval`.

| Task | Command |
| --- | --- |
| Preview the files for a new library | `eidosc new math --lib --dry-run` |
| Inspect the local SDK without running a project | `eidosc doctor` |
| Check the current project | `eidosc check` |
| Run its main function without a linker | `eidosc interpret` |
| Generate completion definitions for the current shell | `eidosc completions powershell`, `bash`, `zsh` or `fish` |

With no arguments, `check`, `interpret`, `run`, `type`, `deps`, `ir`, `expand`, `infer`, `resolve`, `kinds` and `instances` use the current directory if it contains `Eidos.toml`. Supply an explicit path when passing options, for example `eidosc check . --offline`. The SDK check displays both roots and verifies the host runtime object. It exits with status 1 if either check fails. It does not test the external LLVM installation.

In Eidos 1.6.0, run `eidosc doctor --check-native` to check native compilation and linking. After the SDK checks pass, the compiler prints the configured tools, compiles a built-in example and links a standalone executable in a temporary directory. It skips the build cache and removes the files afterwards. It never loads the current project or runs the executable.

For a missing tool, check `PATH` and the `OPT`, `LLC` and linker overrides. Windows uses `LLD_LINK` and Linux uses `LD_LLD`. If the Windows linker cannot find import libraries such as `kernel32.lib`, check that `LIB` includes the Windows SDK's x64 library directory.

Use `eidosc --color=never --help` for plain text or `eidosc --color=always --help` to force ANSI colors. Automatic mode checks each output stream, respects a nonempty `NO_COLOR` and `TERM=dumb`, and uses `COLUMNS` to override the terminal width. Redirected output is plain by default. Program output, LSP messages, completion scripts and incremental JSON replies bypass styling.

To enable PowerShell completion for one session, run the following commands in a directory where you can create a new script. The generator only writes to standard output. Review the script before loading it.

```powershell
eidosc completions powershell > eidosc-completion.ps1
. ./eidosc-completion.ps1
```

## Try Eidos without a project

Run `eidosc learn` for six exercises, or choose a topic from `eidosc learn --list`. In `eidosc learn options`, try returning `7` for every input. The empty array shows why this fails. Enter `:hint` or `:doc Array.get`, then try `Array.get(x, 0) orelse 0`. Each exercise checks three inputs. Use `:solution`, `:skip` or `:quit` at any time.

In PowerShell or Bash, `eidosc eval '6 * 7'` prints `42`. Use `eidosc eval --type 'println(42)'` for the entry signature and effects without running the call. Arguments after `--` are available through `args()`. Only run trusted code. The interpreter has access to host services.

Run `eidosc repl` and enter one line at a time. The session retains function definitions. Errors leave the last valid definitions intact. Previous expressions with effects do not run again.

```text
:def twice :: (x) => x + x;
twice(21)
:type println(42)
:search ConsoleWrite
:source Console.writeText
:defs
:undo
:quit
```

Use `:reset` to clear the definitions. The interpreter accepts one expression or definition per line. Piped sessions omit prompts and return status 1 at the end if any line failed.

### Browse source and consume diagnostics

Use `eidosc search Text ConsoleWrite` to match both words across a declaration's name and signature. Inspect members with `eidosc doc Console` and read the [implementation](../../stdlib/system.eidos) with `eidosc doc Console.writeText --source`. In VS Code, run **Eidos: Search Standard Library…** and press Enter to open a definition in the current SDK.

| Command | Output |
| --- | --- |
| `eidosc search --json` | The complete index with names, kinds, signatures, paths and ranges using zero-based lines and UTF-16 columns. |
| `eidosc doc Array.reverse --source --json` | Matching declarations with a `source` field containing the original code. |
| `eidosc check . --json` | One JSON object with `ok` and `diagnostics`. Source diagnostics use half-open UTF-8 offsets `startByte` and `endByte`. |

The check reports warnings on success and returns status 0. On failure it reports the first error and returns status 1. Combine `--json` with `--locked` or `--offline`. Use `--timings` and `--incremental` separately from `--json`.

## Rebuild with Eidos

For a 1.3.1 SDK, run the [isolated bootstrap script](../../scripts/bootstrap/selfhost.py) on Windows x64. Set `$sdk` to the unpacked SDK and `$out` to a new directory. The script first builds a transitional compiler using the verified old library. That compiler reads the new builtin table and standard library together and rebuilds the runtime for each target. With a 1.4.0 SDK you can use the direct rebuild commands below.

```powershell
python -B scripts/bootstrap/selfhost.py --sdk $sdk $out
```


The commands below use a standalone Eidos compiler on a Windows x64 host. Run them from the repository root, set `$seed` to the compiler path and choose a new directory for `$out`. Put LLVM's `opt`, `llc` and `lld-link` on the search path and make the Windows SDK import libraries available through `LIB`. Rebuild the runtime first. Older runtime objects lack the [terminal query](../../runtime/native/host.eidos) used by the CLI.

```powershell
New-Item -ItemType Directory -Path $out
$env:EIDOS_SYSROOT = (Get-Location).Path
$flags = @("--offline", "--locked", "--no-cache", "--target", "x86_64-pc-windows-msvc")
& $seed build runtime/native/win64 @flags --freestanding --emit runtime -o "$out/runtime.o"
if ($LASTEXITCODE) { throw "Runtime build failed" }
& $seed build compiler @flags --standalone --runtime-object "$out/runtime.o" -o "$out/eidosc.exe"
if ($LASTEXITCODE) { throw "Compiler build failed" }
& "$out/eidosc.exe" check compiler --offline --locked
```

For Linux, use `ld.lld` and omit the `.exe` suffix. Use [linux-x64](../../runtime/native/linux-x64/Eidos.toml) with `x86_64-unknown-linux-gnu` or [linux-arm64](../../runtime/native/linux-arm64/Eidos.toml) with `aarch64-unknown-linux-gnu`.

### Verify two successive builds

The [Windows](../../scripts/bootstrap/selfhost.py) and [Linux](../../scripts/bootstrap/linux.py) checks repeat the build in fresh environments. Only the compiler executable passes from one build to the next. Each generation rebuilds the runtime object from source. The checks compare the resulting binaries on the same platform and test diagnostics, inferred types, intermediate representations and program output. The [acceptance script](../../scripts/bootstrap/accept.py) verifies the three platforms' records and packages the standalone SDKs.

To use the standalone SDK from a different directory, point both `EIDOS_SYSROOT` and `EIDOS_RUNTIME_ROOT` at its root. The former locates the standard library, LLVM fragments and Rust runtime sources. The self-hosted SDK includes the source templates for `--emit rust`. Running Rust output also requires `rustc`. The latter locates `manifest.json` and the native runtime objects. The Cargo commands below build the original seed compiler.

## Reproduce the deprecated Rust seed compiler

For historical comparisons, run `cargo build --release --locked` at the repository root. The reference environment used Windows x86_64 with MSVC, Rust 1.95.0 and Clang 22. Cargo uses the versions in [Cargo.lock](../../Cargo.lock).

## Run a source file

Start with [readings.eidos](../../examples/readings.eidos). It applies the same function to a custom type and an array. For a larger project, see [Ion Relay](game-tui.md).

Set `$sdk` to the absolute path of the unpacked Windows SDK. From the repository root, check the program, query a type, expand [macros](macros.md) and run the code with both execution paths.

```powershell
$compiler = Join-Path $sdk "bin/eidosc.exe"
$env:EIDOS_SYSROOT = $sdk
$env:EIDOS_RUNTIME_ROOT = $sdk
& $compiler check examples/readings.eidos
& $compiler type examples/readings.eidos --entry calibrate
& $compiler expand examples/readings.eidos
& $compiler interpret examples/readings.eidos
& $compiler run examples/readings.eidos --standalone
```

`type` prints `i32 -> f(i32) -> f(i32) where Functor(f)`. Both runs print `(42, [3, 7], [42, 43, 44])`. Each standalone source file uses UTF-8 and has access to the [prelude](../../src/prelude.eidos). A single file may declare several modules.

| Command | Behavior |
| --- | --- |
| `new` | [Create an application or library](projects.md#create-a-project) in a new directory. |
| `init` | [Initialize an existing directory](projects.md#initialize-an-existing-directory) and preserve existing sources. |
| `check` | Expand macros and check names, types, effects, pattern coverage and constraints without linking. |
| `type` | Show the signature of the declaration named by `--entry`, defaulting to `main`. |
| `expand` | Inspect expanded bindings and derived implementations. |
| `ir` | Inspect typed basic blocks and ownership operations. |
| `interpret` | Execute checked blocks and expose arguments after `--` through `args()`. Calls into C require a native build. |
| `run` | Build in a temporary directory and pass arguments after `--` to the program. |
| `build` | Write an executable by default. The parent directory of the `-o` path must exist. |
| `package` | Write the package and version index to a [static registry](projects.md#package-registries) under `-o`. |
| `deps` | List direct and transitive modules, package names, versions and content digests. |
| `lock` | Resolve compatible versions and update the lockfile after checking the project. Use `--offline` for local data only. |
| `emit` | Emit LLVM IR by default. Both `build` and `emit` accept `--emit`. |

An entry point takes `()`. If it returns `()`, you see only output produced by the program. Otherwise the launcher also prints the return value in debug format. Diagnostics include a filename, line, column and error code. [Diagnostic tests](../../tests/diagnostics.rs) illustrate incomplete matches (`E102`) and effect mismatches (`E304`).

## Inspecting macro steps

Run `eidosc expand examples/pattern_bindings.eidos --entry main --step` to see the calls made while expanding `main` and its final definition. Use an exact qualified name for a module member. Omitting `--entry` and using `--step` shows the project steps alone. Plain `expand` still prints the full checked program.

Add `--json` to get `ok`, `entry`, `expanded`, `steps` and `diagnostics`. Each step records its owner, macro name, call, definition and output before nested expansion. Source ranges are half-open UTF-8 byte offsets. When the compiler cannot identify the exact template, the definition points to the macro declaration if available. A failed check exits with status 1. Completed steps remain available, and diagnostics link the failing call to its templates. See the [report implementation](../../compiler/src/expansion_report.eidos).

## Measuring checks and memory use

Run these commands with the standalone compiler on your PATH. Compare a cold check with a repeated incremental check using the same inputs. The ownership report identifies transfers and reuse decisions.

```sh
eidosc --capabilities
eidosc check examples/readings.eidos --offline --timings
eidosc check examples/readings.eidos --offline --incremental --timings
eidosc ir examples/readings.eidos --explain-ownership
eidosc ir examples/readings.eidos --explain-ownership --no-node-reuse
```

For field-access comparisons, set `$previous` to the baseline compiler. Use identical input files for both runs.

```powershell
python -B scripts/bootstrap/test_fields.py $compiler --baseline $previous --original-only --samples 6
```

Inspect allocation decisions on a shared read and a record update. Each build writes LLVM IR and reports the memory operations.

```sh
eidosc build tests/fixtures/shared_read.eidos --offline --no-cache --emit llvm --memory-report -o shared.ll
eidosc build examples/updates.eidos --offline --no-cache --emit llvm --memory-report -o updates.ll
```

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

## Inspect generated instructions

```powershell
& $compiler build examples/readings.eidos -o target/readings.exe
.\target\readings.exe
& $compiler emit examples/simd.eidos --emit rust -o target/simd.rs
& $compiler emit examples/simd.eidos --emit llvm -o target/simd.ll
& $compiler emit examples/simd.eidos --emit asm -o target/simd.s
& $compiler emit examples/simd.eidos --emit obj -o target/simd.obj
Select-String -Path target/simd.s -Pattern '^ed_affine4:' -Context 0,10
```

In the [SIMD example](../../examples/simd.eidos), `affine4` multiplies and adds four single-precision values. On x86_64, look for `fmul <4 x float>` and `fadd <4 x float>` in LLVM IR and `mulps` and `addps` in assembly. With `--native`, code can depend on instructions specific to the build machine.

On x86-64 Windows and Linux, a default LLVM build can include two versions of selected integer reductions. Short arrays can use the baseline loop before the first feature check. For longer inputs the program checks whether both the CPU and the operating system support AVX2 and caches the result. If either check fails, it runs the baseline version. Shipping both versions can increase the executable size. `--native` targets the build host directly. `--scalar` and `--debug` disable this automatic selection.

`--scalar` disables LLVM's loop and basic-block vectorizers. This example requires SIMD, so `run examples/simd.eidos --scalar` fails with `E602`. The native backend invokes `llvm-objdump` on new and cached objects to verify `@requireSimd`. For assembly output it reads the assembly directly. Override the tool path with `LLVM_OBJDUMP`.

The [path checker](../../src/simd/paths.rs) records vector operations, element types and counts for each normal return path in typed IR. It then follows branches in the generated instructions. Each machine-code return path must satisfy a source requirement, and each source requirement must have a matching path. Optimization can merge paths. The checker counts repeated operations on the same ordered operands only once per path.

Scalar tails are allowed. A return path without a verifiable vector operation or an unresolved branch target can produce `E602`. Each analysis visits at most 131,072 combinations of locations and states. The check covers instruction kinds and counts, without proving a one-to-one correspondence between operands.

## Allocation and SIMD

Mark a function `@noalloc` to check for heap allocation. The [front end](../../src/ir/contracts.rs) follows direct calls, callbacks and structural comparisons. The [LLVM pass](../../src/llvm/noalloc.rs) checks emitted entries, dispatch tables, runtime helpers, failure paths and destructors. An allocator, resize operation or unresolved target produces `E601` with a call path.

The [build script](../../build.rs) produces runtime IR for each bundled target. The [runtime verifier](../../runtime/noalloc.rs) follows text matching, character counting and UTF-8 validation. An unverified reachable call fails the build. These checks assume the specified behavior of intrinsics, basic host memory operations and termination functions. They do not cover a replacement runtime. For `@requireSimd`, see [instruction inspection](#inspect-generated-instructions).

## Closures and node reuse

Compare the memory reports for the same [list function](../../examples/lists.eidos) with and without node reuse.

```powershell
& $compiler emit examples/lists.eidos --entry main --memory-report -o target/lists.ll 2> target/memory.txt
& $compiler emit examples/lists.eidos --entry main --memory-report --no-node-reuse -o target/lists-copy.ll 2> target/copy.txt
Select-String -Path target/memory.txt,target/copy.txt -Pattern 'bumpHead|reuse candidate|heap node'
```

The [code generator](../../src/llvm/memory.rs) stores a constructor-specific destructor in each node header. When reusing a unique node, the [allocator](../../src/llvm/rc.ll) runs the old destructor before installing the new one. Shared nodes retain their headers. Reuse requires matching physical types.

The [report](../../src/llvm/report.rs) writes source positions, basic blocks and registers for each function instance to standard error. Lines and byte columns start at one. Rust callers can set `LlvmOptions.memory_sources` and read `LlvmUnit.memory_report`.

| Report entry | Interpretation |
| --- | --- |
| `inline environment` | An array loop receives captured fields by value. LLVM may put them in registers or on the stack. |
| `fused loop` | A [range loop](../../examples/ranges.eidos) iterates over integers directly. Its callback can still allocate. |
| `heap environment` | A closure stores captures on the heap. The report lists capture and dispatch table counts. |
| `stack context` | A parallel call stores the worker callback and result in the caller's stack frame. The callback may own a heap environment. |
| `retain` and `release` | A reference is copied or dropped. A compound value may hold several references. |
| `reuse candidate` | The constructor checks uniqueness. A shared node still needs a separate allocation. |
| `array update` | Shared input triggers a copy. Appending can grow storage even for a unique array. |

The report describes static operation sites before LLVM optimization. Counting its lines cannot tell you how often a program allocates. A runtime helper can contain operations with no individual source location.

## Diagnose missed vectorization

Compile the [array map and sum fixture](../../tests/fixtures/vector_report.eidos) and inspect the assembly from the same invocation.

```powershell
& $compiler emit tests/fixtures/vector_report.eidos --emit asm --vector-report -o target/loops.s
Select-String -Path target/loops.s -Pattern '^ed_adjust:|^ed_sum:' -Context 0,60
```

`--vector-report` sends [LLVM vectorization remarks](https://llvm.org/docs/Vectorizers.html) to standard error and combines identical entries. Each remark includes the location, optimization phase and analysis. One call site can generate several loops. Use assembly to distinguish them. Loops from the [reference-counting runtime](../../src/llvm/rc.ll) keep their own source locations.

In the Windows x86_64 reference run LLVM chose four lanes for the map on line 2. Reordering the floating-point sum on line 5 could change its result, so LLVM left that loop scalar.

`build`, `emit` and `run` bypass the object cache when producing this report because cached objects omit optimizer diagnostics. The report requires the optimizing LLVM backend and is incompatible with `--scalar`, `--debug` and `--backend rust`.

## Share structures with C

Compile the [C implementation](../../examples/ffi/layout.c) and link it with the [Eidos declarations](../../examples/ffi/layout.eidos).

```powershell
clang -std=c11 -c examples/ffi/layout.c -o target/device.obj
& $compiler run examples/ffi/layout.eidos --link target/device.obj
& $compiler build examples/ffi/layout.eidos --emit lib -o target/layout.lib
```

`--emit obj` and `--emit lib` start at concrete public functions and functions requiring SIMD verification, then include reachable implementations. An explicit `--entry` also emits a program entry point. Provide external symbols during final linkage. On a freestanding target, provide the host services referenced by the emitted object. Export C functions with both `pub` and `@export`. Mark structures `@repr(C)`. Plain `pub` does not guarantee a C calling convention. The Rust, LLVM and assembly outputs also support libraries without `main`.

## Limit the linked functions in an application

Use `eidosc build app --standalone --entry-only` to start reachability at the entry point, explicit exports and functions requiring `@requireSimd` checks. Combine it with `--entry NAME` to select the entry. Default builds retain public monomorphic functions. Only executables accept the switch. Calling a graphics function still requires its libraries.

The LLVM backend emits one declaration for compatible C imports sharing a link name. It checks the target calling convention and the ABI classification of arguments and results. Incompatible imports report the symbol and both source locations. Duplicate definitions and reserved symbol conflicts remain errors.

## Native callbacks in applications

With LLVM, declare a private address function for a monomorphic `@export` function in the same module. The compiler checks the arguments, result and effects, then takes the address of the C wrapper. The [window test](../../tests/fixtures/grafo_window.eidos) registers a window class, handles a message and unregisters the class.

```eidos
@export pub step :: i32 -> i32 { (x) => x + 1 }
@callbackAddress(step)
address :: () ->{IO} Memory.FunctionAddress(i32 -> i32);
@utf16z("Example")
name :: () ->{IO} usize;
main :: () => unsafe { (Memory.functionValue(address()) != 0, name() != 0) };
```

The declaration cannot refer to a capturing closure or generic function. `@utf8z` and `@utf16z` create read-only, zero-terminated storage. Obtain these addresses inside `unsafe`. Never write to or free the strings. Addresses remain valid while their module stays loaded. Unregister callbacks and wait for pending calls before unloading. Raw `@linkAddress` and `@storage` declarations still require `--freestanding`.

On Windows, LLVM applications format each output in memory and write the resulting bytes together. The runtime retries short writes. Check the Boolean result of `Console.writeBytes` when the caller needs to detect failure.

## Systems programming principles

The compiler checks types, privileges and target support and selects instructions. Standard library and board modules encapsulate platform differences, native handles, raw addresses and resource lifetimes. Applications use typed Eidos functions. Drivers keep unsafe operations inside the implementation and expose any remaining safety requirements explicitly. The goal is to build operating systems and drivers without requiring C source or libc. Check the dependencies of each linked image.

### Standalone programs on Windows and Linux

In standalone and freestanding builds, the [LLVM backend](../../src/llvm/division.rs) computes floating remainders in an internal helper. LLVM can otherwise introduce calls to `fmod` and `fmodf`. The [standalone tests](../../tests/standalone.rs) check executable imports and compare scalar and vector results with the interpreter, including subnormals, signed zero, infinities and invalid inputs.

For the same targets, [fused multiply-add](../../src/llvm/fma.ll) stores the exact binary32 or binary64 product in a 128-bit integer, aligns the addend with a sticky bit and rounds once after addition. This removes the need for libm's `fma` and `fmaf`. The [test cases](../../tests/fixtures/standalone_fma.eidos) include cancellation that brings an overflowing intermediate product back into range.

Run the [synchronization example](../../examples/standalone.eidos) on Windows x64 and inspect a [UDP program](../../examples/async_datagram.eidos). The first command prints `Ok(Ok(("ready", 1, true)))`. Define a normal Eidos `main`. The driver supplies startup and teardown.

```powershell
$compiler = Join-Path $sdk "bin/eidosc.exe"
& $compiler run examples/standalone.eidos --standalone
& $compiler build examples/async_datagram.eidos --standalone -o target/datagram.exe
llvm-readobj --coff-imports target/datagram.exe
```

The default mode uses the normal hosted startup. Use `--standalone` for LLVM executables on Windows x64 MSVC and x86_64 or AArch64 Linux. The compiler selects the [native runtime](../../runtime/native) object for that target from the SDK manifest. Windows links SDK imports with LLD and no default libraries. Linux links a static ELF with direct system calls. Extra objects passed with `--link` may introduce their own dependencies. Standalone mode owns the host services and excludes custom `@host` implementations, sanitizers and `--freestanding`.

The standalone SDK already contains runtime objects for all three targets. Build and inspect the Linux program.

```powershell
& $compiler build examples/standalone.eidos --standalone --target aarch64-unknown-linux-gnu -o target/standalone-arm64
llvm-readobj --needed-libs --program-headers target/standalone-arm64
```

For `Process.id` and `Thread.sleepMillis`, the [freestanding LLVM backend](../../src/llvm/process.rs) uses Kernel32 on Windows and direct system calls on x86_64 and AArch64 Linux. Interrupted Linux sleeps retry with the remaining duration. The [Linux probe](../../examples/freestanding/linux/process.eidos) links with its [assembly entry](../../examples/freestanding/linux/start.S) and no dynamic loader. In `--freestanding` mode the caller provides required file and networking services. In `--standalone` mode the compiler links those services into the executable. Hosted builds keep their usual runtime.

The [Windows x64 triangle](../../examples/triangle/README.en.md) links a single Eidos object with SDK libraries and no CRT startup. The [module](../../examples/triangle/main.eidos) owns its native handles and releases acquired interfaces even if setup fails. Its public drawing function returns a `Result`. Use these private declarations inside a platform module.

| Attribute | Contract |
| --- | --- |
| `@utf8z("text")`, `@utf16z("text")` | A private `() ->{IO} usize` declaration returns the address of read-only, zero-terminated data in freestanding LLVM. Interior NULs are rejected. |
| `@indirect` | A private `extern "C"` declaration takes a function address first. The native callee receives only the remaining arguments. |
| `@vtable(2)` | The receiver's first word points to a method table. Slot indices start at zero. The receiver is also passed to the method. |
| `@byRef` | Each `@repr(C)` record argument is passed by address using a temporary copy valid only during the call. |

Use `@indirect` or `@vtable` on a private foreign declaration with a `usize` or `u64` first parameter. They are mutually exclusive. Either may be combined with `@byRef`. Calls require `unsafe`. Type checking enforces the declared signature. The driver author must verify the actual ABI, address and lifetime. [Memory.withView](api.md) limits a borrowed buffer to its callback.

## Bare-metal programming

The [AArch64 example](../../examples/freestanding/virt/main.eidos) boots on QEMU's `virt` machine. A [short assembly entry](../../examples/freestanding/virt/start.S) sets up the stack and calls `ed_boot`. The Eidos board and console modules handle interrupts and serial output. The image needs no allocator, C source, or libc.

```powershell
$board = "examples/freestanding/virt"
& $compiler emit "$board/main.eidos" --emit obj --target aarch64-none-elf -o target/boot.o
clang --target=aarch64-none-elf -c "$board/start.S" -o target/start.o
ld.lld --no-undefined -T "$board/virt.ld" target/start.o target/boot.o -o target/virt.elf
llvm-nm --undefined-only target/virt.elf
qemu-system-aarch64 -M virt -cpu cortex-a53 -display none -monitor none -serial stdio -nic none -kernel target/virt.elf
```

The guest prints `Eidos` and a newline, then waits for interrupts. Press Ctrl+C to exit. To verify the output automatically, set `QEMU_SYSTEM_AARCH64` to the emulator executable and run `cargo test --locked --test freestanding`. Without that variable the test still checks the instructions and links the image. Other programs may need host services. Check their undefined symbols with `llvm-nm`.

### Testing timer interrupts and context switches

The [timer example](../../examples/freestanding/timer/schedule.eidos) alternates between two 16 KiB stacks on one virtual CPU. [x86_64](../../examples/freestanding/timer/x86_64.S) enters long mode, handles PIT interrupts at vector 32 and returns via `iretq`. The backend disables the red zone for bare x86_64 functions. [AArch64](../../examples/freestanding/timer/aarch64.S) installs EL1 vectors, handles physical timer interrupt 30 with GICv2 and returns via `eret`.

The first interrupt starts the second task. The next two restore each task in turn. The guest checks general registers, selected SIMD registers, flags, stack pointers and stack guards before printing `OK`. Interrupts occur at designated wait points. This test covers single-core execution only.

```powershell
$env:QEMU_SYSTEM_AARCH64 = (Get-Command qemu-system-aarch64).Source
$env:QEMU_SYSTEM_X86_64 = (Get-Command qemu-system-x86_64).Source
cargo test --locked --test freestanding
```

The [tests](../../tests/freestanding.rs) always build and link both images with Clang and LLVM tools. Each boot check runs when the corresponding emulator variable is set.

### Providing memory services in Eidos

The [single-threaded allocator](../../examples/freestanding/arena.eidos) supplies the heap operations needed by [a managed array example](../../examples/freestanding/managed.eidos). Build both objects for the same target. The following link checks symbol resolution, with an ordinary function as the entry for inspection. A bootable image also needs startup code and a memory map.

```powershell
$target = "x86_64-unknown-none-elf"
$compiler = Join-Path $sdk "bin/eidosc.exe"
& $compiler emit examples/freestanding/managed.eidos --emit obj --target $target -o target/managed.o
& $compiler emit examples/freestanding/arena.eidos --emit obj --target $target -o target/arena.o
ld.lld --no-undefined -e ed_total target/managed.o target/arena.o -o target/managed.elf
llvm-nm --undefined-only target/managed.elf
```

Freestanding LLVM accepts private address declarations with the signature `() ->{IO} usize`. Use `@storage(65536, 16)` for 64 KiB of static storage aligned to 16 bytes or `@linkAddress(symbol)` for an address supplied at link time. Startup must zero the BSS. The allocator uses a separate 8 KiB span table. Never call it concurrently or from a reentrant interrupt handler.

Use `unsafe` to obtain the address and create a bounded [memory region](api.md#native-memory). A linker symbol alone carries no length or access guarantees. The [memory tests](../../tests/fixtures/memory.eidos) demonstrate alignment and bounds checks.

Implement [host services](../../runtime/eidos_host.h) as private `@noalloc` functions. The compiler converts pointer arguments and results to and from `usize`. The address zero represents null. A returning abort hook triggers a trap.

| Attribute | Required signature |
| --- | --- |
| `@host(alloc)` | `usize ->{IO} usize` |
| `@host(realloc)` | `usize -> usize ->{IO} usize` |
| `@host(free)` | `usize ->{IO} ()` |
| `@host(abort)` | `() ->{IO} ()` |
| `@host(putchar)` | `i32 ->{IO} i32` |

## Sample programs

| Example | What to look for |
| --- | --- |
| [Functions](../../examples/consumers.eidos) and [polymorphic fields](../../examples/quantified_fields.eidos) | Reuse a polymorphic function in methods, local bindings and recursive data. |
| [Method constraints](../../examples/constraints.eidos) | Require a protocol only for methods that need it. |
| [Polymorphism](../../examples/polymorphism.eidos) and [dynamic dispatch](../../examples/dynamic.eidos) | Use one parameter at different types and access heterogeneous values through a protocol. |
| [Nested quantifiers](../../examples/nested_calls.eidos) | Supply arguments in two stages and read integers and booleans. |
| [Chunked input](../../examples/chunks.eidos) | Count chunks and total bytes in a file. |
| [Effects](../../examples/effects.eidos) and [constants](../../examples/constants.eidos) | Separate runtime effects from compile-time values. |
| [Options](../../examples/options.eidos) and [results](../../examples/results.eidos) | Handle absent values and return early. |
| [Reflection](../../examples/reflection.eidos) | Keep user declarations distinct from reflection types with the same names. |
| [Staged evaluation](../../examples/staged.eidos) | Call `scale` at compile time and at runtime. |
| [Comprehensions](../../examples/comprehensions.eidos) | Evaluate the upper bound before iterating. |
| [Builders](../../examples/builder.eidos) and [graphs](../../examples/graph.eidos) | Construct arrays and work with node IDs. |
| [Arrays](../../examples/arrays.eidos) | Find duplicate ranges and stop at the first negative value. |
| [Lists](../../examples/lists.eidos) | Compare shared and unique paths and traverse a million nodes. |

## Embed the compiler in Rust

[CheckedProgram](../../src/lib.rs) lets a caller reuse one analysis for interpretation and native compilation.

```rust
let source = "add :: (x, y) => x + y; main :: () => add(40)(2);";
let program = eidosc::CheckedProgram::analyze(source)?;
assert_eq!(program.interpret("main")?.trim(), "42");
let unit = program.compile_llvm(Some("main"), None)?;
```

The [parser](../../src/parse/mod.rs) and [expander](../../src/expand.rs) prepare the program for checking. The interpreter and LLVM backend use the resulting typed intermediate representation.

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

[Ownership tests](../../tests/generated/ownership.rs) generate 64 sets of lists per seed, rearranging, copying and dropping arrays in the first eight nodes while retaining suffixes. An independent array model provides expected results. The tests compare the interpreter, LLVM at two specialization budgets with reuse enabled and disabled, and the Rust backend.

[Mutation tests](../../tests/generated/mutation.rs) mutate examples 512 times. Accepted inputs must format idempotently and produce IR that `llvm-as` accepts. Set `LLVM_AS` to override its path. The tests cycle through specialization budgets 0, 1 and 4096 and minimize failures by line and then Unicode character while preserving the diagnostic and failing phase.

The [typed generator](../../tests/generated/typed.rs) builds 32 expressions involving arithmetic, recursive data, higher-order polymorphism, comparison and lazy branches. It independently computes values and effect order. The [reducer](../../tests/generated/reduce.rs) removes functions and simplifies expressions while preserving the failing stage. To reproduce a seed in PowerShell, run the following commands.

```powershell
$env:EIDOS_TEST_SEED = "20261215"
cargo test --locked --test generated
Remove-Item Env:EIDOS_TEST_SEED
```

## Entry point types

Return `Process.status(17)` directly from an entry function to finish with exit code 17 after scoped cleanup. The adapter accepts a `u8` and leaves explicit output intact. An ordinary entry such as `main :: () => 17;` still prints 17 and exits with status 0. Rust callers can use [`CheckedProgram::interpret_with_status`](../../src/lib.rs) to collect interpreter output and status without exiting the host.

A standalone entry point has no caller to supply type arguments. After generalization the [entry checker](../../src/kind.rs) defaults unconstrained value types to `()` and open effect tails to the empty row. The same default applies to unresolved local monomorphic variables. Without further context `@typeName(None)` returns `"Option(())"`. A remaining choice of protocol instance produces `E303`.

[Local inference](../../src/check/local.rs) checks names bound by a destructuring pattern together. A pure right-hand side allows generalization of variables unconstrained by the environment or numeric literals, for functions and data alike. When every use requires the same concrete type, the compiler can use it directly.

## Compare generic values

The [comparison checker](../../src/world/comparison.rs) infers constraints from comparisons. Include them explicitly when writing a signature.

```text
same :: a -> a -> bool where Equatable(a) { (x,y) => x == y }
before :: a -> a -> bool where Ordered(a) { (x,y) => x < y || same(x,y) }
equalArrays :: Array(a) -> Array(a) -> bool where StructuralEq(a) { (xs,ys) => same(xs,ys) }
```

Numbers, text and booleans support `Ordered`, which implies `Equatable`. Equality on arrays, tuples and algebraic data examines the fields present in the current value. Fields require `StructuralEq`. A vector field compares equal only if every lane does.

[Recursive inference](../../src/check/groups.rs) checks the group before resolving numeric literals and generalizing signatures.


## Shared callback effects

In 1.4.0, `eidosc infer` sorts [IO members](api.md#reading-io-signatures) by name. The language server completes `IO.` inside an effect row. `E304` points to the call that exceeds the bound. Editors supporting related locations can also show declarations and callback arguments. `E303` reports a generic promise restricted by the implementation. When switching versions, update both `EIDOS_SYSROOT` and `EIDOS_RUNTIME_ROOT` and restart the language server to use the matching builtin table and library.

The [application checker](../../compiler/src/application.eidos) collects effects from all callbacks in an application before resolving their shared effect variable.

```text
combine :: (i32 ->{e} i32) -> (i32 ->{e} i32) -> i32 ->{e} i32 {
    (f,g,x) => f(g(x))
}
inc :: (x) => x + 1;
main :: () {
    first := combine(inc);
    second := combine(trace);
    _ := trace(0);
    (first(trace,1),second(inc,2))
}
```

Creating `first` and `second` supplies too few arguments to run `combine`. The program logs `0`, then `1` and `3` on full application, and returns `(2, 3)`. Both complete calls require `IO.ConsoleWrite`.

When branches return functions, the [checker](../../compiler/src/join.eidos) retains every possible effect. A callback passed to the resulting function must satisfy every branch. If one branch requires a pure callback and the other allows `IO`, the caller must supply a pure callback. The same rule applies to arrays of functions and `orelse`.

[Specialization tests](../../tests/specialization.rs) cover nested `forall` binders that reuse a name.
