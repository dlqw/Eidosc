# The Eidos compiler

Use the [self-hosted compiler](../../compiler/src/main.eidos) in the standalone SDK. Run `eidosc --version` to check which compiler is active. For examples marked 1.11.0, [build the development compiler](#rebuild-with-eidos) from this checkout. The optional `--emit rust` backend still generates Rust source.

## Use the standalone SDK

Download the [Eidos 1.10.0 SDK](https://github.com/dlqw/Eidosc/releases/tag/eidosc-v1.10.0) for Windows x64, Linux x64 or Linux ARM64. Extract the archive into a new directory. In PowerShell, run `& .\Enable-Eidos.ps1` from the extracted directory. The script selects this SDK for the current session and runs `eidosc doctor`. If an old launcher still takes precedence, check `Get-Command eidosc -All`. The selected executable should be the SDK's `bin\eidosc.exe`.

On Linux, run these commands from the extracted directory. In either shell, you can then change to a project directory and run `eidosc help` or `eidosc learn`. The interpreter works without LLVM.

```sh
export EIDOS_SYSROOT="$PWD" EIDOS_RUNTIME_ROOT="$PWD"
export PATH="$PWD/bin:$PATH"
eidosc doctor
```

From the unpacked SDK root, check the compiler sources and build [the readings example](../../examples/readings.eidos). Replace the input path with the location of your copy. Without `--link` or a sanitizer, the LLVM backend uses the standalone runtime by default. Use `--standalone` to select this mode explicitly. The SDK lists the target objects in `manifest.json`. Install LLVM's `opt` and `llc`, plus `ld.lld` on Linux or `lld-link` and the Windows SDK import libraries on Windows.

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

Run `eidosc doctor --check-native` to check native compilation and linking. After the SDK checks pass, the compiler prints the configured tools, compiles a built-in example and links a standalone executable in a temporary directory. It skips the build cache and removes the files afterwards. It never loads the current project or runs the executable.

This check does not exercise debug information. For `--debug` or `-g` on Linux, use LLVM 19.1 or 20.1. LLVM 18.1's `opt` reports `expected instruction opcode` at `#dbg_value` even when ordinary builds succeed. If several versions are installed, set `OPT` and `LLC` to the paths of `opt` and `llc` from the same compatible version. With 1.10.0, omit `--incremental` when using `--debug`.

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

A successful check reports warnings and exits with status 0. On failure it exits with status 1 and can report independent errors in one pass. A broken declaration can prevent checks of its dependents. Correct the reported errors and check again. Use `--timings` and `--incremental` separately from `--json`.

#### Inspect and apply fixes

```sh
eidosc check . --offline --json
eidosc check . --offline --fix --json
```

The first command leaves the sources intact. A diagnostic with a `fix` field carries a `title`, a half-open byte range `startByte` to `endByte`, the `replacement` text and an `automatic` flag. Use the range inside `fix` for the edit. The diagnostic itself can point to the next token.

The second command edits the project's source files. It can insert a missing semicolon or close a delimiter at the end of input. It writes a file only if the entire result parses. It then checks the project again. The report includes `fixedFiles` when files changed. A remaining type error can still produce exit status 1. Review other suggestions, such as a spelling correction for an IO effect, before applying them. In VS Code, use a quick fix at the diagnostic or **Fix All Safe Syntax Errors** in the current document.

#### Simplify patterns and field operations

In the 1.11.0 development build, use `--check` to list files that can be simplified and `--write` to apply the changes. Replace `.` with a single `.eidos` file to limit the scope.

```sh
eidosc simplify . --check
eidosc simplify . --write
```

The first command leaves the sources intact. It exits with status 1 when it finds simplifications and 0 when the check passes with no changes.

The second command checks both versions of the program. If either check fails or the inferred function signatures change, the compiler writes nothing. A successful run updates only the current project's sources and leaves dependencies untouched.

| Original | Simplified |
| --- | --- |
| `third :: (_, _, item) => item;` | `third :: (2.., item) => item;` |
| `Track { title = title, plays = 0 }` | `Track { title, plays = 0 }` |
| `map(t => t.title, tracks)` | `map(.title, tracks)` |
| `p with { track = p.track with { plays = p.track.plays + 1 } }` | `p with { track.plays += 1 }` |
| `(Row(id, name)) => (id, Row(id, name))` | `(Row(id, name) as whole) => (id, whole)` |
| `match (row) { (Row(_, _)) => true, (_) => false }` | `row is Row(2..)` |
| `Array.filterMap(match { (Row(id, _)) => Some(id), (_) => None }, rows)` | `@collect{ case Row(id, _) <- rows; id }` |
| `x => digits(1, x, 3)` | `digits(1, _, 3)` |
| `p with { x = 4 } with { y = 5 }` | `p with { x = 4, y = 5 }` |

The compiler checks bindings and evaluation order before suggesting these edits. The `as` rule applies to local, nongeneric constructors rebuilt with their original arguments. Consecutive updates can merge when they change disjoint top-level fields. Keep separate updates when the second needs the result of the first. The command line can verify which package provides a collection function, so it may offer more edits than an editor that sees a single document.

The compiler skips macro arguments and edits that would remove comments. It preserves both calls in `read() with { plays = read().plays + 1 }` because the two calls can return different values.

To apply a single edit, select the code and open the refactoring menu in an editor connected to the Eidos language server. Suggestions use the current document. Run `eidosc check .` after applying an edit to check the whole project.

## Rebuild with Eidos

Use the [native rebuild script](../../scripts/bootstrap/native_stages.py) from the repository root with Python 3.11 or later. Choose a seed compiler that runs on the host, from an Eidos 1.7, 1.8, 1.9 or 1.10 SDK. On Windows x64, set `$sdk` to its directory and `$out` to a directory that does not yet exist. Put LLVM's `opt`, `llc` and `lld-link` on the search path and make the Windows SDK import libraries available through `LIB`.

```powershell
$seed = Join-Path $sdk "bin/eidosc.exe"
python -B scripts/bootstrap/native_stages.py $seed win64 $out
& "$out/stage3/eidosc.exe" --version
```

On Linux, use the path to `bin/eidosc`, replace `win64` with `linux-x64` or `linux-arm64` to match the host, and provide `ld.lld`. The script builds a temporary compiler when an older seed needs it. Each native build includes a fresh runtime object.

### Verify two successive builds

The script compares the second and third builds and checks the compiler project. Use `stage3/eidosc` on Linux.

After a successful build, select the development compiler in the current shell. From the repository root, use the absolute output path for `$out`. The `runtime` directory contains the host runtime object and its manifest. Check that `eidosc --version` reports 1.11.0 and that `doctor` finds the rebuilt runtime.

```powershell
$compiler = Join-Path $out "stage3/eidosc.exe"
$env:EIDOS_SYSROOT = $PWD.Path
$env:EIDOS_RUNTIME_ROOT = Join-Path $out "runtime"
$env:PATH = "$out\stage3;$env:PATH"
eidosc --version
eidosc doctor
```

```sh
export EIDOS_SYSROOT="$PWD" EIDOS_RUNTIME_ROOT="$out/runtime"
export PATH="$out/stage3:$PATH"
eidosc --version
eidosc doctor
```

To run a standalone SDK from another directory, set `EIDOS_SYSROOT` and `EIDOS_RUNTIME_ROOT` to the SDK root. The first locates source files, LLVM fragments and templates for `--emit rust`. The second locates the runtime objects and `manifest.json`. Running Rust output also requires `rustc`.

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

An entry point takes `()`. If it returns `()`, you see only output produced by the program. Otherwise the launcher also prints the return value in debug format. Diagnostics include a filename, line, column and error code. Diagnostic tests illustrate incomplete matches (`E102`) and effect mismatches (`E304`).

## Inspecting macro steps

Run `eidosc expand examples/pattern_bindings.eidos --entry main --step` to see the calls made while expanding `main` and its final definition. Use an exact qualified name for a module member. Omitting `--entry` and using `--step` shows the project steps alone. Plain `expand` still prints the full checked program.

Add `--json` to get `ok`, `entry`, `expanded`, `steps` and `diagnostics`. Each step records its owner, macro name, call, definition and output before nested expansion. Source ranges are half-open UTF-8 byte offsets. When the compiler cannot identify the exact template, the definition points to the macro declaration if available. A failed check exits with status 1. Completed steps remain available, and diagnostics link the failing call to its templates. See the [report implementation](../../compiler/src/expansion_report.eidos).

During an incremental check, the compiler can reuse a macro expansion if the input, names in scope and dependencies it read still agree. Edits to a helper, a reflected type or a text resource can require a fresh expansion. For a disk-backed check, `--cache-stats` can report `reusedExpansions` and `executedExpansions` when the expansion phase runs. A complete cache hit needs no expansion. Use `--explain-cache` to investigate a miss.

## Measuring checks and memory use

Run these commands with the standalone compiler on your PATH. Compare a cold check with a repeated incremental check using the same inputs. The ownership report identifies transfers and reuse decisions.

```sh
eidosc --capabilities
eidosc check examples/readings.eidos --offline --timings
eidosc check examples/readings.eidos --offline --incremental --timings
eidosc ir examples/readings.eidos --explain-ownership
eidosc ir examples/readings.eidos --explain-ownership --no-node-reuse
```

With `--incremental` the process accepts one blank line per check and returns a single JSON object. Close standard input to finish. The `cache` field is `miss` on a full check, `unchanged` for an unchanged project, `partial` for a check that reused functions, or `error` on failure. Failed edits leave the last successful snapshot available. With `--timings`, `elapsedNanos` measures the current request.

Run both commands in separate terminals from the same project directory.

```sh
eidosc check . --offline --cache-stats
eidosc check . --offline --cache-stats
```

The second process can report `unchanged`. After an edit, the compiler checks which functions depend on the changed declarations. Checks of callers can be reused when the types, constraints and call relationships they depend on still agree. Changes to aliases, data layouts or protocol instances can invalidate their users. A project that needs callers to infer field types may still require a full check. Failed checks leave the last successful result available. Diagnostics use the current source positions.

Add `--explain-cache` to `check`, `build` or `run` for explanations on standard error. The compiler can identify changed declarations and dependencies. An explanation may apply to the whole project when the toolchain, build configuration or cache files change.

After an edit, `--cache-stats` can also report `reusedDependencyModules`. It counts source files whose dependency analysis was reused. Affected functions in those files may still need checking. `reusedFunctions` counts the function checks that were skipped.

The compiler uses the current user's cache directory. Choose a trusted directory with `--cache-dir DIR` or bypass disk reuse with `--no-cache`. Statistics go to standard error, including with `--json`. A standalone `--timings` measures a full check by phase. Combine it with `--cache-stats` for total elapsed time with disk reuse. In an `--incremental` session, `--no-cache` still allows in-memory reuse.

Pass `--timings` to `type`, `interpret` or `expand` to print the total duration in nanoseconds to standard error. For `interpret`, `prepare` measures loading and checking the program. `execute` includes running the program and formatting the result. The [test runner](projects.md) also reports discovery and individual test times.

For a native build, `--memory-report` shows `fused count` when the compiler counts lines, fields or graphemes without building an array. A `fused loop` marked `one text at a time` passes one part at a time to the reducer. The reducer may keep that text in its result. When you see `byte lengths only`, the fold takes the length from the scanner without allocating text for each part.

An array that has another use can still be materialized. See [text operations](api.md#command-line-and-text).

Inspect allocation decisions for two programs. Each build writes LLVM IR and reports the memory operations.

```sh
eidosc build examples/readings.eidos --offline --no-cache --emit llvm --memory-report -o shared.ll
eidosc build examples/updates.eidos --offline --no-cache --emit llvm --memory-report -o updates.ll
```

## Measure large value copies and main-thread stack usage

With the 1.11.0 development compiler, save the [large record example](#inspect-large-record-arguments-and-updates) as `style.eidos` and run the command below. Runtime measurements are off by default. With `--runtime-metrics`, the program prints two lines to standard error on normal exit. Standard output still shows `(10, 15)`.

```sh
eidosc run style.eidos --offline --runtime-metrics
```

The first line, `kind=dynamic`, combines counts from all threads. In this example, `recordUpdates=2` counts two record updates. The second update can reuse its input, so the report shows `recordCopies=1` and `recordBytes=32`. Change the final expression to `(original.x, first.x, last.x)` to keep `first` alive. The program now makes two copies totaling 64 bytes.

`totalCopies` and `totalBytes` count executions of specific large value transfers in LLVM IR. These include record snapshots, shared heap object copies, field and return value copies, and contiguous ranges copied into array snapshots. A single append can copy several ranges. Each one counts separately in `arraySpanCopies`. The totals exclude reference counting and array growth. They do not measure the number of machine instructions executed.

The first line also reports instrumented zero fills in `zeroFills` and their combined size in `zeroBytes`. These counts are separate from `totalCopies` and `totalBytes`.

The second line, `kind=sampled`, reports the main thread's sample count (`samples`) and largest observed stack usage (`sampledPeakBytes`). The program measures from the stack pointer in `eidos_main` whenever execution reaches the first basic block of an Eidos function. A loop can revisit that block. Instrumentation can change the stack layout and miss peaks between samples, so the result cannot establish a safe stack size.

Use `--runtime-metrics` with `build` or `run` for whole-program LLVM executables. Add `--memory-report` to see the compiler's static decisions. Omit `--incremental` and `--adaptive`. With `run`, also omit `--performance-json`.

Run `eidosc run style.eidos --offline --runtime-copy-sites` to locate copies and zero fills. After the totals, `runtime copy-site` and `runtime zero-site` identify each site by `kind`, `function`, `file`, `line` and `column`. Sort by `bytes` to find the largest cumulative transfers. Check `copies` or `fills` for the execution count. Enable this option for diagnosis because it adds instrumentation and embeds source paths.

To inspect the generated application objects, run `eidosc build style.eidos --offline --function-report`. The `object memory relocations` line counts relocations referencing `memcpy`, `memmove` and `memset` before linking. It excludes inlined operations and cannot tell you how often the program calls each routine. If it shows `unavailable`, set `LLVM_OBJDUMP` to the path of a working `llvm-objdump` and retry.

## Share a compiler process

Start `eidosc serve` in a trusted working directory. A client can check sources, run tests and build a program using the same checked project. The server reads one JSON-RPC 2.0 request per line on standard input, in order. Give each request an `id`. Use UTF-8, an LF terminator and at most 1 MiB per request before the LF. Read one reply per request from standard output. Drain standard error separately for build tools, timings and cache reports.

For example, run `eidosc new demo --with-tests`, then start the server in the same directory. Send the following five lines to its standard input.

```jsonl
{"jsonrpc":"2.0","id":1,"method":"eidos/check","params":{"path":"demo","args":["--offline"]}}
{"jsonrpc":"2.0","id":2,"method":"eidos/test","params":{"path":"demo","args":["--offline","--changed"]}}
{"jsonrpc":"2.0","id":3,"method":"eidos/build","params":{"path":"demo","output":"demo.exe","args":["--offline","--standalone","--incremental"]}}
{"jsonrpc":"2.0","id":4,"method":"eidos/clear"}
{"jsonrpc":"2.0","id":5,"method":"shutdown"}
```

| Method | Result |
| --- | --- |
| `eidos/check` | Checks the current sources. Inspect `status` and `diagnostics`. |
| `eidos/test` | Returns `report` for a test run or listing. Use `--changed` to skip previously passing pure tests. |
| `eidos/build` | Requires `output`. Writes the requested native artifact and returns its path on success. |
| `eidos/clear` | Discards in-memory project snapshots and returns `null`. Files on disk stay in place. |
| `shutdown` | Returns `null` and exits. Closing standard input also ends the server. |

`path` identifies a directory, manifest or source file. Send options as separate strings in `args`. Relative paths use the server's working directory. Test clients can supply `cwd` to indicate the working directory they require. If it differs and a selected test has effects, the server can return `requiresProcess: true` before executing tests. In that case, run `eidosc test` in the requested directory. A lost connection does not guarantee that a test has not run.

To debug after edits, add `--debug` to the `args` array in the `eidos/build` request above. A failed type check can leave the previous executable on disk. Launch the program at `result.output` only when `result.status` is zero.

An invalid request returns a JSON-RPC `error`. A program error appears in `result` with a nonzero `status`. The `cache` and `reusedFunctions` fields describe checking, even when the request runs tests or builds a program. `reusedExpansions` and `executedExpansions` count macro work for that check. Both can be zero on an unchanged project. `elapsedNanos` gives the request time when available.

A trusted editor can enable the four `eidos/*` requests over the language server by setting `initializationOptions.compilerService` to `true` and checking `capabilities.experimental.eidosCompilerService`. Use normal LSP framing there. Checks and test discovery can use unsaved buffers. Save modified project sources before building or running tests.

## Rebuild an unchanged project

Run `eidosc build examples/inventory --offline --cache-stats` twice from the repository root. A project uses `target/eidos-cache` by default. For a single file, supply `--cache-dir DIR`. Use a directory you trust. Run `--no-cache` for a fresh build.

A successful build can leave a small record in your user cache. If the sources, resources, SDK, target, code generation options and LLVM tools still match, the compiler can reuse the verified object before generating LLVM IR. It still checks the object and links the executable with the current runtime and link inputs. A missing or damaged record falls back to normal compilation.

`LLVM cache hit` reports object reuse. You can also see a hit after the compiler has regenerated identical LLVM IR. Builds with warnings, required SIMD checks, debug information, sanitizers or reports still run the compiler stages that produce those diagnostics.

## Reuse modules after an edit

Use `--incremental` with `build` or `run` when editing a project with several modules. Each invocation builds once. Install `llvm-extract` from the same LLVM toolchain as `opt` and `llc`. Set `LLVM_EXTRACT` to override its path.

```sh
eidosc build examples/inventory --offline --incremental --cache-stats --timings
eidosc run examples/inventory --offline --incremental --cache-stats
```

For a native build, add `--timings` to `build`, `run` or `emit`. The compiler writes elapsed nanoseconds to standard error. A line such as `build solve 12000000 ns` means type checking took 12 milliseconds. The `total` line includes the build phases and excludes execution of the program. An object hit can skip entire phases.

When code is reused, `nativeReuse` includes `nativeOptimize`, `nativePlan` and `nativeReplay`. The `verify` phase can include fingerprinting, object probes, rendering and LLVM verification. Use `total` for elapsed time since nested timings overlap.

Use `nativeClosures` to measure the callback specialization phase. Separate incremental builds can share the result when the function, its referenced callbacks and the relevant declarations still agree. To see which calls became direct, inspect `eidosc ir . --optimized`.

After an edit, the compiler checks the current declarations. It can reuse type information for unchanged functions, including groups of mutually recursive functions. A change to an inferred interface, a macro expansion or a type layout may require wider checks. The compiler verifies restored intermediate representation (IR) before using it. Even a whitespace edit can invalidate a file’s IR because source positions matter for diagnostics.

If the set of specialized functions and the calling conventions remain compatible, the compiler can also reuse generated LLVM code. Damaged or missing records cause the compiler to redo the affected work. Use `--no-cache` to bypass all of these disk caches while keeping module splitting enabled.

The following fields can appear with `--cache-stats`. Fields for skipped stages and unavailable caches can be absent.

| Field | What it counts |
| --- | --- |
| `irModules` | Source files with function bodies, including standard library files |
| `reusedIrModules` | Files whose IR was restored and verified |
| `reusedIrChecks` | Restored files whose IR verification result still applies to the current declarations, types and cached contents |
| `loweredIrModules` | Files whose IR was generated again |
| `typeFunctions`, `reusedTypeFunctions`, `inferredTypeFunctions` | Functions tracked for type reuse, those restored and those checked again |
| `saturationCandidates`, `reusedSaturations` | Functions considered for call rewriting and results reused |
| `closureCandidates`, `reusedClosures` | Functions checked for callback specialization and those that reused a previous decision. A reused decision can leave a callback indirect. |
| `plannedInstances`, `reusedInstances` | Specialized functions in a reusable plan and instances restored from it |
| `llvmFunctions`, `reusedLlvmFunctions`, `generatedLlvmFunctions` | Specialized functions tracked for LLVM generation, those reused and those regenerated |
| `skippedExtractions` | Calls to `llvm-extract` avoided by matching generated code and verified objects |

Adding a parameter to a private function makes the compiler revisit its callers. Other functions can still reuse type information and native code. A function that takes two arguments at once and one that takes the first and returns a closure can have the same type, but their callers use different conventions. Run successive builds with `--incremental --cache-stats` and compare `reusedIrChecks` and `generatedLlvmFunctions`.

The compiler optimizes and compiles machine code separately by source file. The `modules` count includes a shared unit for common code and a separate unit for string literals when present. Large programs may have additional units for compiler-generated helpers. `reusedModules` and `compiledModules` count the objects reused and rebuilt. `LLVM cache partial` means that some objects were reused. Changes to type layouts, generic instances or shared constants can affect more than one unit.

Build with `--incremental --cache-stats` before an edit, after the edit and again after you undo it. The third build can reuse the first build’s objects if the sources and dependencies match, the options and tools are unchanged, and the cached objects pass verification. When `LLVM cache hit` and `compiledModules=0` appear together, the compiler skipped machine code generation. It still links the executable.

If you edit another function after undoing a change, the compiler can reuse type information and LLVM code from the restored build. Check `inferredTypeFunctions` and `generatedLlvmFunctions` to see how many functions needed type inference and how many function instances needed new code.

The compiler keeps up to two complete object lists per project and build configuration. If you build several revisions and then restore the original sources, the compiler may need to recompile some modules.

By default, `build` optimizes the whole program. For cached projects with multiple source files, `run` automatically chooses a build strategy. Use `build --adaptive` for the same choice. The compiler compares recent median build times for local and broad edits separately. Measurements cover successful builds and end before the program runs. Without prior timings, the compiler starts from project size. Automatic selection falls back to whole-program compilation if `llvm-extract` is unavailable.

Use `--incremental` to request module splitting explicitly or `--no-incremental` to request whole-program optimization. Splitting starts more tools and can limit cross-module inlining. Both `--incremental` and `--adaptive` require a native executable and cannot be combined with sanitizers, memory reports or vectorization reports. Programs with required SIMD verification are compiled as a single unit and checked at the instruction level.

```sh
eidosc check examples/inventory --offline --explain-cache
eidosc build examples/inventory --offline --adaptive --explain-cache --cache-stats
eidosc run examples/inventory --offline --no-incremental
```

### Debug builds and parallel compilation in 1.11.0

Run `eidosc build . --debug --incremental --cache-stats` to check reuse in a debug build. If the compiler reuses all object files directly, the output may omit function counts. Debug and optimized builds have separate caches. Debug builds do not support `--adaptive`.

When the compiler reuses a specialization plan, `plannedInstances` counts all instances in the plan and `reusedInstances` counts those it restored. The `reusedLlvmFunctions` and `generatedLlvmFunctions` fields count LLVM functions reused and regenerated. If you only move source lines, the compiler may reprocess the affected instances while reusing their LLVM function bodies.

Appending a comment at the end of a file can reuse verified objects directly if code positions and other build inputs stay the same. Add `--explain-cache` to see why. If a comment changes line numbers, the compiler updates the affected debug information.

For frequent edits, try `eidosc build . --opt-level 1 --timings`. The `--opt-level` option sets the level for both LLVM optimization and machine code generation. Choose `0`, `1`, `2` or `3`. The default remains `3`. Each level has a separate cache. Compare build time, runtime performance and executable size on your application.

`--opt-level 0` disables regular optimization without generating debug information. Use `--debug` or `-g` alone for breakpoints. Debug builds and the Rust backend reject `--opt-level`. Parallel code generation requires level `1` or higher. Vectorization reports require level `2` or higher.

Use `--timings` on whole-program executables to distinguish skipped work from later removal. `LLVM early` counts bodies and wrappers skipped before emission. `LLVM unreachable` counts emitted definitions and IR bytes removed later. `--function-report` disables early pruning to measure all definitions.

Use `eidosc build . --codegen-units auto --timings` to generate machine code in parallel. At level `3`, with at least 8 MiB of LLVM IR and no required SIMD checks, the compiler performs global cleanup and inlining first. It then partitions the bitcode and runs optimization and code generation on the partitions in parallel. Timings separate `llvmPreOpt`, `llvmSplit` and `llvmOpt`. Other parallel builds complete optimization before splitting. Install `llvm-split` from the same LLVM toolchain or set `LLVM_SPLIT` to its path. The default is `1` for serial compilation. `auto` uses up to four workers and falls back to serial compilation if the tool is unavailable. You can also specify 2 to 16 workers. Reduce the count if memory is limited.

Parallel code generation requires an optimized LLVM executable. It excludes `--incremental`, `--adaptive`, `--sanitize`, `--function-report` and `--vector-report`.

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

The [path checker](../../compiler/src/simd_machine.eidos) records vector operations, element types and counts for each normal return path in typed IR. It then follows branches in the generated instructions. Each machine-code return path must satisfy a source requirement, and each source requirement must have a matching path. Optimization can merge paths. The checker counts repeated operations on the same ordered operands only once per path.

Scalar tails are allowed. A return path without a verifiable vector operation or an unresolved branch target can produce `E602`. Each analysis visits at most 131,072 combinations of locations and states. The check covers instruction kinds and counts, without proving a one-to-one correspondence between operands.

## Allocation and SIMD

Mark a function `@noalloc` to check for possible heap allocation. The [allocation checker](../../compiler/src/allocation.eidos) follows direct calls, known callbacks and selected protocol implementations in the intermediate representation. It also checks whether structural comparisons need scratch space. If it cannot rule out an allocation, for example at an unresolved indirect call, it reports `E601` with the reason and, where available, the call path.

A callback passed to `Array.foldLeft` or `List.foldLeft` can read an integer from the enclosing function and still pass this check when both the fold and the callback are allocation free. If the callback builds an array, `E601` points to that storage. A direct callback in `buildArray` still needs space for the resulting array.

The check relies on the behavior of built-in operations and platform services. It cannot verify a replacement runtime. Measure a running program to count actual allocations. For `@requireSimd`, see [instruction inspection](#inspect-generated-instructions).

## Locate costs in source code

Use a performance report to find expressions that can allocate storage, copy data or traverse collections more than once. These commands analyze the [inventory program](../../examples/inventory/src/ledger.eidos) and send the report to standard error.

```sh
eidosc emit examples/inventory --offline --entry main --performance-report -o inventory.ll
eidosc emit examples/inventory --offline --entry main --performance-json -o inventory.ll 2> performance.json
```

| Code | What to inspect |
| --- | --- |
| `P101` through `P105` | Allocation or boxing, possible allocation, conditional copying, closure storage and indirect calls |
| `P106` | A value stored in a temporary stack slot for a direct call |
| `P201` and `P202` | Intermediate collections and potentially repeated traversals on the same execution path |
| `P301` through `P304` | Fused traversals, combined key operations, conditional node reuse and direct callbacks |
| `P305` | Initial hash table capacity based on the input length or a range of distinct integer keys |
| `P306` | A file callback borrows a chunk. The next read can reuse its storage while it remains unshared. |
| `P307` | Number of slots a fresh array builder can reserve on the first `push` |
| `P308` | Access by address for a large argument, nested field or array append, or a result written directly into caller storage |
| `P309` | A call that passes a subset of record fields. The message indicates when recursive calls read unchanged fields from the original record and pass updated fields separately. |
| `P310` | Reuse of a stack slot, or a loop that keeps the original record and carries changed fields separately |
| `P311` | A record update that can write just the changed fields or save a record directly into an array |

For `counts.update(word, 0, n => n + 1)`, `P302` means the program looks up `word` once to update its count. The report can mark the call even when the compiler inlines the `Dict` or `HashMap` update. Growing a hash table can still move existing entries.

The inventory program consumes `Text.lines(input)` only through `fold`. The compiler can call `step` on one line at a time and skip the array of lines.

The [inventory writer](../../examples/inventory/src/main.eidos) uses `report` inside a callback passed to `File.withCreate`. Since the callback is only used to create the file, the native compiler can pass `report` directly. Look for `P304` at that callback. It needs no heap allocation for its environment. File operations may still allocate memory.

The [file copy example](../../examples/file_results.eidos) opens two files and calls `File.tryFoldBytes`. The compiler can call the inner step directly. Bytes that the program keeps remain valid after the next read. Storing a callback in a container or returning it to the caller can require separate storage for its captures.

The [inventory parser](../../examples/inventory/movement/parse.eidos) matches `Text.split("|", line).map(Text.trim)` against `[id, item, quantity]`. It must reject a fourth field, so the scanner counts all fields and keeps only the first three. Look for `counts all fields` in the `P301` message. If you only read the first field, the message can instead say `stops after the last requested field`.

Native builds can skip the array for `Text.lines`, `Text.split` and `Unicode.graphemes` when all uses are length checks or indexed reads. One scan supports up to 32 distinct literal indices and previously computed indices combined. Repeated uses of the same literal or variable share a slot. With more indices, or with indices computed after the split, the compiler keeps the array and preserves evaluation order. If you return the entire array, the compiler can still apply `Text.trim` before copying each field into the result.

Node reuse still depends on the old value being unshared and having sufficient capacity at runtime. Reports describe static sites in project code before LLVM optimization. A site count tells you neither elapsed time nor how often an allocation runs.

The LLVM backend supports these reports with `build`, `run` and `emit`. For machine-readable output use `--performance-json` on its own. Each entry in `sites` includes the file path, function, code, category and message. Lines and Unicode scalar columns start at one. `startByte` is a zero-based UTF-8 offset. The `diagnostics` array retains compiler warnings. Other reporting flags and a running program can also write to standard error.

Run `eidosc ir examples/inventory --offline --optimized --explain-ownership` to see the intermediate program after list fusion and callback specialization, together with ownership decisions. Omit `--optimized` to inspect the earlier form. Further changes can occur during native code generation.

## Inspect large record arguments and updates

Pass a window style directly to a function and use `with` to update a field. Save this example as `style.eidos` and run `eidosc run style.eidos --offline --performance-report`.

```eidos
Style :: union {
    Style(x: i32, y: i32, width: i32, height: i32,
        padding: i32, border: i32, radius: i32, opacity: i32)
}

shift :: Style -> i32 -> Style {
    (style, dx) => style with { x = style.x + dx }
}

main :: () {
    original := Style(10, 20, 320, 180, 8, 1, 4, 100);
    first := shift(original, 2);
    last := shift(first, 3);
    (original.x, last.x)
}
```

The program prints `(10, 15)`. The first update must preserve `original.x` for the final expression. The second call to `shift` is the last use of `first`. At this call, `P310` tells you that `last` will reuse the stack space occupied by `first`.

Change the final expression to `(original.x, first.x, last.x)` and run the command again. The program prints `(10, 12, 15)`. The second call loses `P310` because the program still needs `first.x`. The `with` expression keeps `P311`. It can write just the changed fields when the result can replace the input.

Debug builds can keep separate storage for local variables. The report describes decisions before LLVM optimization. The number of findings cannot tell you the final stack frame size.

### Check how a loop saves earlier values

Keep `Style` and `shift` in `style.eidos`, replace `main` with the code below, and run `eidosc run style.eidos --offline --performance-report` again.

```eidos
@tailrec
history :: Style -> i32 -> Array(Style) -> Array(Style) {
    (_, 0, saved) => saved,
    (s, n, saved) => history(shift(s, 2), n - 1, saved.append(s)),
}

main :: () {
    original := Style(10, 20, 320, 180, 8, 1, 4, 100);
    saved := history(original, 3, []);
    (map(s => s.x, saved), original.x)
}
```

The program prints `([10, 12, 14], 10)`. Each call to `saved.append(s)` saves the style before the next move. The array holds three distinct positions and `original.x` stays at `10`.

Read the four messages on the recursive call in `history`. Here, `P310` means the loop keeps the original record and passes the changing `x` separately. At `append`, `P308` indicates that the program reads the original record by address. The `P311` message tells you that the loop writes each style directly into the array without constructing a temporary record.

The array still needs space for each saved style. `P103` warns that appending may copy a shared array or grow a full buffer.

You can also write the update directly in the recursive call. Replace the recursive branch with the line below to get the same output and the same four messages. Both forms also work with `Array.append(saved, s)` in place of `saved.append(s)`.

```eidos
    (s, n, saved) => history(s with { x = s.x + 2 }, n - 1, saved.append(s)),
```

If a `match` expression also selects between the current style and another style, the loop may need the complete current record. When `P310` reports that the loop reuses one private slot, the program copies the initial style once and writes only the changed fields to that slot on later iterations.

### Inspect field passing in recursive calls

To compute the right edge of a nested control, keep the `Style` definition in `style.eidos`, replace the other definitions with the code below, and run `eidosc run style.eidos --offline --performance-report` again.

```eidos
rightEdge :: Style -> usize -> i32 {
    (s, 0) => s.x + s.width,
    (s, depth) => {
        child := rightEdge(s with { x = s.x + s.padding }, depth - 1);
        child + s.border
    },
}

main :: () {
    original := Style(10, 20, 320, 180, 8, 1, 4, 100);
    (rightEdge(original, 2), original.x)
}
```

The program prints `(348, 10)`. Only `x` changes at each level. At the recursive call, the `P309` message says that the compiler passes updated fields separately. The function reads `width`, `padding`, and `border` from the original style.

Change the update to `s with { x = s.x + s.padding, padding = s.padding + 1 }`. The program now prints `(349, 10)`. This call still has a `P309` finding, but the message now says that the call carries only the fields needed for computation or ownership.

Each call to `rightEdge` still needs stack space because it adds the border width after the recursive call returns. For trees of unbounded depth, enforce a depth limit or use an explicit stack to traverse the controls.

## Closures and node reuse

Compare the memory reports for the same [list function](../../examples/lists.eidos) with and without node reuse.

```powershell
& $compiler emit examples/lists.eidos --entry main --memory-report -o target/lists.ll 2> target/memory.txt
& $compiler emit examples/lists.eidos --entry main --memory-report --no-node-reuse -o target/lists-copy.ll 2> target/copy.txt
Select-String -Path target/memory.txt,target/copy.txt -Pattern 'bumpHead|reuse candidate|heap node'
```

The [code generator](../../compiler/src/ownership.eidos) stores a constructor-specific destructor in each node header. When reusing a unique node, the [allocator](../../src/llvm/rc.ll) runs the old destructor before installing the new one. Shared nodes retain their headers. Reuse requires matching physical types. Constructors of the same type can occupy different amounts of space, so even a unique node needs a fresh allocation when its storage is too small for the new value.

The [report](../../compiler/src/memory_report.eidos) writes source positions, basic blocks and registers for each function instance to standard error. Lines and byte columns start at one.

| Report entry | Interpretation |
| --- | --- |
| `inline environment` | An array loop receives captured fields by value. LLVM may put them in registers or on the stack. |
| `fused loop` | A [range loop](../../examples/ranges.eidos) iterates over integers directly. Its callback can still allocate. |
| `heap environment` | A closure stores captures on the heap. The report lists capture and dispatch table counts. |
| `stack context` | A parallel call stores the worker callback and result in the caller's stack frame. The callback may own a heap environment. |
| `retain` and `release` | A reference is copied or dropped. A compound value may hold several references. |
| `reuse candidate` | The constructor checks both uniqueness and capacity. A shared or undersized node needs a separate allocation. |
| `array update` | Shared input triggers a copy. Appending can grow storage even for a unique array. |

The report describes static operation sites before LLVM optimization. Counting its lines cannot tell you how often a program allocates. A runtime helper can contain operations with no individual source location.

## Diagnose missed vectorization

Compile the [array map and sum example](../../tests/fixtures/vector_report.eidos) and inspect the assembly from the same invocation.

```powershell
& $compiler emit tests/fixtures/vector_report.eidos --emit asm --vector-report -o target/loops.s
Select-String -Path target/loops.s -Pattern '^ed_adjust:|^ed_sum:' -Context 0,60
```

`--vector-report` sends [LLVM vectorization remarks](https://llvm.org/docs/Vectorizers.html) to standard error and combines identical entries. Each remark includes the location, optimization phase and analysis. One call site can generate several loops. Use assembly to distinguish them. Loops from the [reference-counting runtime](../../src/llvm/rc.ll) keep their own source locations.

In the Windows x86_64 reference run LLVM chose four lanes for the map on line 2. Reordering the floating-point sum on line 5 could change its result, so LLVM left that loop scalar.

`build`, `emit` and `run` bypass the object cache when producing this report because cached objects omit optimizer diagnostics. The report requires the optimizing LLVM backend and is incompatible with `--scalar`, `--debug` and `--backend rust`.

## Share structures with C

If you have a JSON description of a header, use the [binding generator](bindgen.md) to produce Eidos declarations and check structure layouts with your C compiler.

Compile the [C implementation](../../examples/ffi/layout.c) and link it with the [Eidos declarations](../../examples/ffi/layout.eidos).

```powershell
clang -std=c11 -c examples/ffi/layout.c -o target/device.obj
& $compiler run examples/ffi/layout.eidos --link target/device.obj
& $compiler build examples/ffi/layout.eidos --emit lib -o target/layout.lib
```

`--emit obj` and `--emit lib` start at concrete public functions and functions requiring SIMD verification, then include reachable implementations. An explicit `--entry` also emits a program entry point. See [Cross-compile for Linux](cross-linux.md) for a complete example. Provide external symbols during final linkage. On a freestanding target, provide the host services referenced by the emitted object. Export C functions with both `pub` and `@export`. Mark structures `@repr(C)`. Plain `pub` does not guarantee a C calling convention. The Rust, LLVM and assembly outputs also support libraries without `main`.

## Limit the linked functions in an application

Use `eidosc build app --standalone --entry-only` to start reachability at the entry point, explicit exports and functions requiring `@requireSimd` checks. Combine it with `--entry NAME` to select the entry. Default builds retain public monomorphic functions. Only executables accept the switch. Calling a graphics function still requires its libraries.

The LLVM backend emits one declaration for compatible C imports sharing a link name. It checks the target calling convention and the ABI classification of arguments and results. Incompatible imports report the symbol and both source locations. Duplicate definitions and reserved symbol conflicts remain errors.

## Native callbacks in applications

With LLVM, declare a private address function for a monomorphic `@export` function in the same module. The compiler checks the arguments, result and effects, then takes the address of the C wrapper. The [window example](../../tests/fixtures/grafo_window.eidos) registers a window class, handles a message and unregisters the class.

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

In standalone and freestanding builds, the [LLVM backend](../../compiler/src/llvm_numeric.eidos) computes floating remainders in an internal helper. LLVM can otherwise introduce calls to `fmod` and `fmodf`.

For the same targets, [fused multiply-add](../../src/llvm/fma.ll) stores the exact binary32 or binary64 product in a 128-bit integer, aligns the addend with a sticky bit and rounds once after addition. This removes the need for libm's `fma` and `fmaf`. A product that would overflow on its own can still yield a finite result after cancellation with the addend.

Run the [synchronization example](../../examples/standalone.eidos) on Windows x64 and inspect a [UDP program](../../examples/async_datagram.eidos). The first command prints `Ok(Ok(("ready", 1, true)))`. Define a normal Eidos `main`. The driver supplies startup and teardown.

```powershell
$compiler = Join-Path $sdk "bin/eidosc.exe"
& $compiler run examples/standalone.eidos --standalone
& $compiler build examples/async_datagram.eidos --standalone -o target/datagram.exe
llvm-readobj --coff-imports target/datagram.exe
```

LLVM uses standalone linking by default for executables on Windows x64 MSVC and x86_64 or AArch64 Linux. Passing files with `--link` selects hosted startup unless you also pass `--standalone` or `--runtime-object`. Sanitizers require hosted startup. The compiler selects the [native runtime](../../runtime/native) object for that target from the SDK manifest. Windows links SDK imports with LLD and no default libraries. Linux links a static ELF with direct system calls. Extra objects passed with `--link` may introduce their own dependencies. Standalone mode owns the host services and excludes custom `@host` implementations, sanitizers and `--freestanding`.

The standalone SDK already contains runtime objects for all three targets. Build and inspect the Linux program.

```powershell
& $compiler build examples/standalone.eidos --standalone --target aarch64-unknown-linux-gnu -o target/standalone-arm64
llvm-readobj --needed-libs --program-headers target/standalone-arm64
```

For `Process.id` and `Thread.sleepMillis`, the [freestanding LLVM backend](../../compiler/src/llvm_system.eidos) uses Kernel32 on Windows and direct system calls on x86_64 and AArch64 Linux. Interrupted Linux sleeps retry with the remaining duration. The [Linux probe](../../examples/freestanding/linux/process.eidos) links with its [assembly entry](../../examples/freestanding/linux/start.S) and no dynamic loader. In `--freestanding` mode the caller provides required file and networking services. In `--standalone` mode the compiler links those services into the executable. Hosted builds keep their usual runtime.

The [Windows x64 triangle](../../examples/triangle/README.en.md) links a single Eidos object with SDK libraries and no CRT startup. The [module](../../examples/triangle/main.eidos) owns its native handles and releases acquired interfaces even if setup fails. Its public drawing function returns a `Result`. Use these private declarations inside a platform module.

| Attribute | Contract |
| --- | --- |
| `@utf8z("text")`, `@utf16z("text")` | A private `() ->{IO} usize` declaration returns the address of read-only, zero-terminated data in freestanding LLVM. Interior NULs are rejected. |
| `@indirect` | A private `extern "C"` declaration takes a function address first. The native callee receives only the remaining arguments. |
| `@vtable(2)` | The receiver's first word points to a method table. Slot indices start at zero. The receiver is also passed to the method. |
| `@byRef` | Each `@repr(C)` record argument is passed by address using a temporary copy valid only during the call. |

Use `@indirect` or `@vtable` on a private foreign declaration with a `usize` or `u64` first parameter. They are mutually exclusive. Either may be combined with `@byRef`. Calls require `unsafe`. Type checking enforces the declared signature. The driver author must verify the actual ABI, address and lifetime. [Memory.withView](api.md) limits a borrowed buffer to its callback.

## Bare-metal programming

Bare-metal targets require `--freestanding`. The [AArch64 example](../../examples/freestanding/virt/main.eidos) boots on QEMU's `virt` machine. A [short assembly entry](../../examples/freestanding/virt/start.S) sets up the stack and calls `ed_boot`. The Eidos board and console modules handle interrupts and serial output. The image needs no allocator, C source, or libc.

```powershell
New-Item -ItemType Directory -Force -Path target | Out-Null
$board = "examples/freestanding/virt"
$compiler = "eidosc"
& $compiler emit "$board/main.eidos" --freestanding --emit obj --target aarch64-none-elf -o target/boot.o
clang --target=aarch64-none-elf -c "$board/start.S" -o target/start.o
ld.lld --no-undefined -T "$board/virt.ld" target/start.o target/boot.o -o target/virt.elf
llvm-nm --undefined-only target/virt.elf
qemu-system-aarch64 -M virt -cpu cortex-a53 -display none -monitor none -serial stdio -nic none -kernel target/virt.elf
```

The guest prints `Eidos` and a newline, then waits for interrupts. Press Ctrl+C to exit. Other programs may need host services. Check their undefined symbols with `llvm-nm`.

### Testing timer interrupts and context switches

The [timer example](../../examples/freestanding/timer/schedule.eidos) alternates between two 16 KiB stacks on one virtual CPU. [x86_64](../../examples/freestanding/timer/x86_64.S) enters long mode, handles PIT interrupts at vector 32 and returns via `iretq`. The backend disables the red zone for bare x86_64 functions. [AArch64](../../examples/freestanding/timer/aarch64.S) installs EL1 vectors, handles physical timer interrupt 30 with GICv2 and returns via `eret`.

The first interrupt starts the second task. The next two restore each task in turn. The guest checks general registers, selected SIMD registers, flags, stack pointers and stack guards before printing `OK`. Interrupts occur at designated wait points. The example runs on one virtual CPU.

### Providing memory services in Eidos

The [single-threaded allocator](../../examples/freestanding/arena.eidos) supplies the heap operations needed by [a managed array example](../../examples/freestanding/managed.eidos). Build both objects for the same target. The following link checks symbol resolution, with an ordinary function as the entry for inspection. A bootable image also needs startup code and a memory map.

```powershell
New-Item -ItemType Directory -Force -Path target | Out-Null
$target = "x86_64-unknown-none-elf"
$compiler = "eidosc"
& $compiler emit examples/freestanding/managed.eidos --freestanding --emit obj --target $target -o target/managed.o
& $compiler emit examples/freestanding/arena.eidos --freestanding --emit obj --target $target -o target/arena.o
ld.lld --no-undefined -e ed_total target/managed.o target/arena.o -o target/managed.elf
llvm-nm --undefined-only target/managed.elf
```

Freestanding LLVM accepts private address declarations with the signature `() ->{IO} usize`. Use `@storage(65536, 16)` for 64 KiB of static storage aligned to 16 bytes or `@linkAddress(symbol)` for an address supplied at link time. Startup must zero the BSS. The allocator uses a separate 8 KiB span table. Never call it concurrently or from a reentrant interrupt handler.

Use `unsafe` to obtain the address and create a bounded [memory region](api.md#native-memory). A linker symbol alone carries no length or access guarantees. See the [alignment and bounds example](../../tests/fixtures/memory.eidos).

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

## Test the compiler

Run `eidosc doctor --check-native` to check the installed tools. To try the test runner in a new project, use the following commands.

```sh
eidosc new demo --with-tests
eidosc test demo --locked --offline --list
eidosc test demo --locked --offline
```

Use `--exact` with a name from the list to run a single test. Pass `--json` to read results and diagnostics in another tool.

### Rerun affected tests

```sh
eidosc test demo --changed --offline --cache-stats
eidosc test demo --changed --offline --explain-cache --json
```

The first run in a fresh cache executes the selected tests. Later runs can skip pure tests that passed with the same code and dependencies. A change to a helper, instance, data layout or macro resource can bring a test back into the selection. Failed tests, tests without a passing result and tests with effects still run. If a cache entry is missing or unreadable, the runner checks the affected tests again.

Combine `--changed` with `--exact` or `--filter` to narrow the selection, or with `--list` to preview it without recording a pass. The JSON report counts reused results in `unchanged`, separately from tests `skipped` after a failure. `--cache-stats` counts matches and reuse. `--explain-cache` can show reasons for up to 32 selected tests. Use `--cache-dir DIR` for a trusted test cache. All three cache options require `--changed`. Omit them and `--changed` to run every selected test.

## Entry point types

Return `Process.status(17)` directly from an entry function to finish with exit code 17 after scoped cleanup. The adapter accepts a `u8` and leaves explicit output intact. An ordinary entry such as `main :: () => 17;` still prints 17 and exits with status 0.

A standalone entry point has no caller to supply type arguments. After generalization the [entry checker](../../compiler/src/kind.eidos) defaults unconstrained value types to `()` and open effect tails to the empty row. The same default applies to unresolved local monomorphic variables. Without further context `@typeName(None)` returns `"Option(())"`. A remaining choice of protocol instance produces `E303`.

[Local inference](../../compiler/src/infer.eidos) checks names bound by a destructuring pattern together. A pure right-hand side allows generalization of variables unconstrained by the environment or numeric literals, for functions and data alike. When every use requires the same concrete type, the compiler can use it directly.

## Compare generic values

The [comparison checker](../../compiler/src/constraints.eidos) infers constraints from comparisons. Include them explicitly when writing a signature.

```text
same :: a -> a -> bool where Equatable(a) { (x,y) => x == y }
before :: a -> a -> bool where Ordered(a) { (x,y) => x < y || same(x,y) }
equalArrays :: Array(a) -> Array(a) -> bool where StructuralEq(a) { (xs,ys) => same(xs,ys) }
```

Numbers, text and booleans support `Ordered`, which implies `Equatable`. Equality on arrays, tuples and algebraic data examines the fields present in the current value. Fields require `StructuralEq`. A vector field compares equal only if every lane does.

[Recursive inference](../../compiler/src/groups.eidos) checks the group before resolving numeric literals and generalizing signatures.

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

A nested `forall` can reuse a type parameter name. The inner binding shadows the outer one in its scope.
