# Projects and dependencies

## Create a project

Use [Eidos 1.4.1 or later](compiler.md#use-the-standalone-sdk). Set `$sdk` to the absolute path of the unpacked Windows SDK. On Linux, use `bin/eidosc` in the same SDK layout.

```powershell
$compiler = Join-Path $sdk "bin/eidosc.exe"
$env:EIDOS_SYSROOT = $sdk
$env:EIDOS_RUNTIME_ROOT = $sdk
& $compiler new --help
& $compiler new hello
& $compiler check hello --locked --offline
& $compiler interpret hello --locked --offline
```

The interpreter prints one line, `Hello, World!`. The new directory contains three files.

```text
hello/
├── Eidos.toml
├── Eidos.lock
└── src/
    └── main.eidos
```

The manifest records the package name, starting version and project-relative entry path.

```toml
[package]
name = "hello"
version = "0.1.0"
entry = "src/main.eidos"
```

The initial lock file records an empty dependency list. Use `eidosc lock hello` after changing dependencies. The generated application in `src/main.eidos` writes the greeting directly to standard output.

```eidos
main :: () {
    _ := Console.writeText("Hello, World!\n");
}
```

For a library, run `& $compiler new libs/math --lib`. The compiler creates missing parents and exports an `add` function from `src/lib.eidos`. Check the library with `& $compiler check libs/math --locked --offline`.

### Guided project setup

With Eidos 1.5.0 or later, run `eidosc new` in an interactive terminal. The wizard asks for a directory, package name and template. Review the preview and enter `y` to create the files. Pressing Enter at the final prompt cancels. Use `eidosc init --interactive` for an existing folder. The preview marks new files with `+` and preserved sources with `=`. Use `--dry-run` with either command to check the plan without writing files. Scripts can pass the path and options directly. With redirected input or output, the wizard starts only with an explicit `--interactive`.

Open the generated `src/main.eidos` with the [matching VS Code extension](../../editors/vscode/README.md). Press F12 on `Console` to open the module in [system.eidos](../../stdlib/system.eidos). Press F12 on `writeText` to open the function. If the SDK differs from the one in your terminal, compare the path from `eidosc doctor` with the status bar tooltip.

### Create and run tests

Choose a template with tests in the wizard or run these commands. Both application and library templates support `--with-tests`. The preview indicates that the entry file will contain two tests.

```powershell
eidosc new hello --with-tests
eidosc test hello --list
eidosc test hello
eidosc test hello --filter greeting --fail-fast
```

Name each test with the prefix `test_`, accept `()` and return `bool`. The runner checks the project once and runs tests in the current package in name order. Each test starts a new interpreter session. Files written by tests remain on disk. The runner skips dependency packages and does not invoke `main` automatically.

Omit the path for the current directory. Use `--filter` to match part of a qualified name or `--list` to inspect names without running tests. The runner continues after failures unless you pass `--fail-fast`. A failure or an empty selection returns status 1.

After editing a project, use `eidosc test hello --changed --offline` to reuse passing results for pure tests whose code and dependencies are unchanged. Add `--list` to [preview which tests will run](compiler.md#rerun-affected-tests). If all selected results can be reused, the command succeeds with status 0.

Run `eidosc test hello --timings --json` to measure discovery, each executed test and the whole command in nanoseconds. Timings go to standard error. Standard output retains the same JSON report. Listing tests produces no individual test timings. Tests skipped by `--fail-fast` also have no timing line.

### Rerun a single test

```powershell
eidosc test hello --list --json
eidosc test hello --exact test_greeting
eidosc test hello --fail-fast --json
```

Use the full name, including the module when applicable, as in `--exact Suite.test_sum`. Choose either `--exact` or `--filter`. Invalid arguments return status 2. A false result produces `T001`. For a returned comparison, the runner shows both operands from the original evaluation. If it cannot identify the expression, it points to the test declaration.

With `--json`, stdout contains one JSON object. The top-level fields include `ok`, `passed`, `failed`, `skipped`, `tests` and `diagnostics`. Discovery reports zero counts and lists tests with status `listed`. Execution assigns `passed`, `failed` or `skipped`. Each test has a qualified `name`, `status`, `output` and nullable `error`. Source locations on tests and diagnostics use `path` and zero-based UTF-8 byte offsets from `startByte` up to but excluding `endByte`. Project errors and empty selections populate `diagnostics` and return status 1.

The runner collects printed text, console stdout and stdout from children launched by `Process.run` into each test's `output` field. Stderr remains separate.

## Initialize an existing directory

If you already have `demo/hello.eidos`, run these commands from the parent directory. The compiler registers the existing file as the entry and preserves its location and contents.

```powershell
& $compiler init demo --entry hello.eidos
& $compiler interpret demo --locked --offline
```

Omit the path to initialize the current directory. The [command handler](../../compiler/src/scaffold.eidos) selects the entry as follows.

| Command or option | Entry selection |
| --- | --- |
| `eidosc new PATH` | Create an application. The destination must be absent. |
| `eidosc init [PATH]` | Look for `main.eidos` and `lib.eidos` in the existing directory and its `src` subdirectory. Reuse a unique match. With no match, create an application. |
| `--bin` or `--lib` | Select an application or library for either command. During initialization, consider only `main.eidos` or only `lib.eidos`, respectively. |
| `init --entry FILE` | Use an existing project-relative `.eidos` file. Parent traversal and symbolic links are rejected. This option excludes `--bin` and `--lib`. |

If several candidates match, the compiler lists them and asks for `--entry`. Other source files stay in place. Register any additional modules in the [manifest](#module-lookup).

Both commands default to the destination directory's last component as the package name. The [manifest parser](../../compiler/src/manifest.eidos) requires a nonempty name made of ASCII letters, digits, underscores and hyphens. For directories with spaces or Unicode names, supply a name explicitly, as in `& $compiler new "Example App" --name demo`. Put a path beginning with a hyphen after `--`.

## File safety and exit status

The [writer](../../compiler/src/scaffold_files.eidos) prepares files in a temporary directory. `new` publishes the entire directory in one move. `init` exclusively publishes the lock file first, adds any generated source and publishes the manifest last. An existing `Eidos.toml` or `Eidos.lock` blocks initialization. If a later step fails, rollback checks file identities and contents, preserves concurrent edits and reports cleanup failures.

Both commands run offline. Exit status is `0` for success, `2` for invalid command syntax and `1` for project or filesystem errors.

## Run a multi-file example

The [weather project](../../examples/weather/Eidos.toml) has an entry file, a separate module and a local dependency. From the repository root, set `$sdk` to the unpacked SDK directory and `$compiler` to the executable [rebuilt from this checkout](compiler.md#rebuild-with-eidos).

```powershell
$env:EIDOS_SYSROOT = (Get-Location).Path
$env:EIDOS_RUNTIME_ROOT = $sdk
& $compiler deps examples/weather --locked --offline
& $compiler check examples/weather --locked --offline
& $compiler interpret examples/weather --locked --offline
& $compiler run examples/weather --locked --offline --standalone --cache-stats
& $compiler run examples/weather --locked --offline --standalone --cache-stats
```

Both execution paths print the same result. Cache statistics go to standard error.

```console
(("daily", "°C"), [0, 10, 20, 30])
```

## Module lookup

The [loader](../../compiler/src/project.eidos) accepts a source file, a project directory or a path to `Eidos.toml`. A source file is a standalone program. For a project, paths are relative to the manifest directory.

```toml
[package]
name = "weather"
version = "0.1.0"
entry = "src/main.eidos"

[modules]
Station = "src/station.eidos"

[dependencies]
Units = { path = "units", package = "units", version = "^1.0" }
```

The [entry file](../../examples/weather/src/main.eidos) calls `Station.readings()` from the [station module](../../examples/weather/src/station.eidos). For `Units.celsius`, the loader checks the package name and version in the [dependency manifest](../../examples/weather/units/Eidos.toml) before binding its [entry file](../../examples/weather/units/temperatures.eidos) to `Units`. Module and dependency aliases begin with a capital letter. Each file parses independently, so macro errors can identify both the call and its definition.

## Selecting names from a module

The self-hosted compiler accepts imports at file and module scope. A single declaration can select a group of public names and rename individual entries. Aliases preserve the case of the initial letter.

```eidos
use Array.{get as fetch, size};
use Text.concat;

main :: () {
    words := ["a", "b"];
    (size(words), fetch(words, 0), concat(words), Array.size(words))
}
```

The result is `(2, Some("a"), "ab", 2)`. The explicit import binds `size` to `Array.size`. To use the generic operation for arrays, lists and maps in the same file, import just `Array.get as fetch`. The [collection protocols](../../stdlib/collections.eidos) also provide `isEmpty`, `reverse`, `append`, `at`, `contains` and `foldLeft`. Each operation takes its collection last, so `at(0, xs)` and `xs.at(0)` select the same implementation. The chained form evaluates the receiver first and evaluates it only once.

Imports apply to the enclosing scope and nested modules in the same file. They do not re-export names or grant access to private representations. A local binding takes priority, and an inner declaration or import can shadow an outer name. Conflicting imports in the same namespace and scope produce `E302`. A type mismatch never triggers a second lookup.

If ordinary lookup fails at a call, the compiler can select a public function from the known nominal type's companion module or the module declaring that type. A plain call considers supplied arguments. A chained call considers only its receiver. Type arguments do not contribute modules. An unresolved call produces `E200`, and an ambiguous call lists candidates in `E303`. Use a qualified name or an explicit import when passing the function itself. The [runnable example](../../tests/fixtures/short_names.eidos) combines all three mechanisms.

Explicitly importing frequent names shared across modules reduces the candidate dependencies considered during inference. Keep a qualifier when it explains the contract, such as the constant-time emptiness check in `List.isEmpty(xs)`.

## Versions and resources

The package manager recursively checks version requirements and rejects dependency cycles. After reviewing changes, use `lock` to check the project and atomically replace [Eidos.lock](../../examples/weather/Eidos.lock).

```powershell
& $compiler lock examples/weather
& $compiler build examples/weather --locked -o target/weather.exe
```

The lockfile records the module path, package name, version and content digest of each dependency. The digest covers the manifest, sources, declared resources and downstream digests. `--locked` rejects modified dependencies even if the version number stays the same. Preserve file bytes, including line endings, across platforms.

To share a local registry, add `registry = "vendor"` to the root `[package]` and `Lib = { package = "lib", version = "^1" }` to `[dependencies]`. The [resolver](../../compiler/src/registry.eidos) searches version directories such as `vendor/lib/1.2.3/Eidos.toml`. Transitive dependencies use the root registry.

Ordinary builds prefer a compatible locked version. If it is missing, the diagnostic identifies the package, version and path. Run `eidosc lock` when you want the newest compatible release.

The [units package](../../examples/weather/units/Eidos.toml) declares a UTF-8 resource called `label` in `[resources]`. Its macro reads `Syntax.resource("label")` and builds a literal with `Syntax.text`. Names resolve in the defining package. An interpolated expression retains its original package's permissions. Undeclared resources produce `E502`.

## Package registries

Package the units library locally, then serve the generated registry on the loopback address.

```powershell
& $compiler package examples/weather/units -o target/registry
python -m http.server 8765 --bind 127.0.0.1 --directory target/registry
```

In another terminal, make a copy of the weather project. Keep the entry and module settings, set the registry URL in `[package]` and remove the path from the dependency.

```toml
[package]
name = "weather"
version = "0.1.0"
entry = "src/main.eidos"
registry = "http://127.0.0.1:8765"

[modules]
Station = "src/station.eidos"

[dependencies]
Units = { package = "units", version = "^1.0" }
```

In the copy, run `eidosc lock .`. After a successful check, shut down the server and run `eidosc run . --locked --offline` to use the cached package.

| Stage | [Registry behavior](../../compiler/src/registry_http.eidos) |
| --- | --- |
| Packaging | Check the project and write a UTF-8 JSON object mapping relative paths to the manifest, sources and resources. Write the package before atomically replacing the version index. |
| Hosting | Serve `units/1.0.0.json` and `units/index.json` from the same HTTPS site. The index maps versions to hexadecimal BLAKE3 digests of the raw package bytes. Limits are 1 MiB per index and 32 MiB per package. HTTP is allowed only on loopback. The client rejects redirects. |
| First fetch | The root specifies the registry. The client trusts its first index and checks names, versions and digests. Remote packages can use only registry dependencies. Absolute paths, parent traversal and undeclared files are invalid. |
| Locked builds | The lockfile stores the origin, package digest and dependency tree digest. The compiler rechecks cached files. Use `--locked` to enforce the whole tree. |
| Offline builds | `--offline` disables network access and uses verified versions under `target/eidos-registry`. Without a pinned version the resolver consults the cached index. Missing or inconsistent data fails the build. |

## Incremental builds

`eidosc check .` can reuse successful checks from earlier processes. Use `--cache-stats` to see whether the project was unchanged or whether only part of it needed to be checked. The [check command](compiler.md#measuring-checks-and-memory-use) also supports a persistent session for repeated edits.

Native builds keep a separate [object cache](../../compiler/src/artifact.eidos) in `target/eidos-cache`. The compiler checks the LLVM input, tools, flags and object digest. It still links the selected runtime and external inputs. Both commands accept `--cache-dir DIR` and `--no-cache`.

After editing a module, run `eidosc build . --incremental --cache-stats` to see how many objects were reused. See [module builds](compiler.md#reuse-modules-after-an-edit) for tool requirements and limitations.

## Editor integration

Preview formatting for the station module and check the entire project. The last command writes changes, so try it on the copy first.

```powershell
& $compiler fmt examples/weather/src/station.eidos --stdout
& $compiler fmt examples/weather --check
& $compiler fmt examples/weather
```

The [formatter](../../compiler/src/format.eidos) checks tokens and comments and reparses its output. `--stdout` prints one file or the project entry. `--check` lists differing paths and exits with a nonzero status on differences. Formatting a project affects the entry and local modules only.

### Align nearby code

Use the [1.11.0 development compiler](compiler.md#rebuild-with-eidos) for alignment, `eidosfmt.toml`, standard input and selection formatting. Its formatter aligns consecutive bindings at the same indentation level. In this example, lining everything up with `lastSuccessfulRefresh` would exceed the default padding limit. The bindings on either side form separate groups.

```eidos
main :: () {
    playing := true;
    queued  := false;
    lastSuccessfulRefresh := 0;
    id    := 1;
    count := 2;
    (playing, queued, lastSuccessfulRefresh, id, count)
}
```

Blank lines, standalone comments and changes in indentation end a group. To keep arguments, fields or list elements on separate lines, put a line break after the opening delimiter or a comma.

| Position | What lines up |
| --- | --- |
| Bindings and declarations | `:=` and `::` in separate groups |
| Typed fields and bindings | The start of the type and the assignment sign, keeping each colon next to its name |
| Record constructors and `with` updates | The equals sign in `=`, `+=`, `-=`, `*=` and `/=` |
| Pattern arms and generators | `=>` and `<-` in separate groups |
| Trailing comments | The opening `//` |

To share settings, create `eidosfmt.toml` next to `Eidos.toml`. These are the defaults.

```toml
align = true
max_padding = 12
line_width = 100
indent_width = 4
```

| Setting | Command line | Effect |
| --- | --- | --- |
| `align` | `--align` or `--no-align` | Turn alignment on or off. Spacing, indentation and wrapping still apply. |
| `max_padding` | `--max-padding N` | Limit the total extra spaces per line to 0 through 40. Zero disables alignment. |
| `line_width` | `--line-width N` | Target 40 to 240 columns. Long strings and comments can still exceed this width. |
| `indent_width` | `--indent-width N` | Use 1 to 8 spaces per indentation level. |

The formatter starts a new group when alignment would exceed the line width or padding limit. It counts common CJK characters and many emoji as two columns. The actual width depends on the font.

For each source file, the formatter searches upward from its directory through the nearest directory containing `Eidos.toml` or the filesystem root. It reads only the closest `eidosfmt.toml` and uses defaults for omitted keys. Specify `--config FILE` to skip discovery. Individual command-line options override the corresponding settings. Unknown, duplicate or out-of-range settings cause an error before any file is changed.

```powershell
& $compiler fmt examples/weather --check --max-padding 6
& $compiler fmt examples/weather/src/station.eidos --stdout --no-align
& $compiler fmt . --config ./eidosfmt.toml
```

For scripts, `eidosc fmt -` reads UTF-8 source from standard input and writes the result to standard output. Configuration discovery starts in the working directory. If the input needs formatting, `eidosc fmt - --check` prints `<stdin>` and exits with status 1.

### Format a selection in your editor

In [VS Code](../../editors/vscode/README.md), run `Eidos: Format Document` or `Eidos: Format Selection`. In Neovim, both `eidos.nvim` and `eidosc.nvim` support `:EidosFormat` for the entire buffer and `:3,8EidosFormat` for lines 3 through 8. To format on save, enable `editor.formatOnSave` in VS Code or `format_on_save` in Neovim.

Both editors use unsaved text and project settings. Explicit plugin options override the corresponding project settings. A selection ending in column zero excludes that line. If your editor still uses 1.10.0, point its compiler setting to the rebuilt `stage3` executable to format a selection.

You can format a complete function while another function is unfinished. If the server cannot parse the declarations around the selection independently, it leaves the selection unchanged. Whole-document formatting still requires a syntactically valid file.

In VS Code, enable `editor.formatOnType` to format the current line when you type `;` or `}` outside a comment or string.

### Connect a language server

Start `eidosc lsp` over standard input and output. Use `eidos` for the language ID and `.eidos` for the extension.

| Operation | Language server behavior |
| --- | --- |
| Editing | Apply UTF-16 positions, prefer unsaved buffers and ignore stale versions. |
| Checking | Find the closest ancestor manifest. Check files outside its module list independently. Route diagnostics to each source file. |
| Navigation | Return symbols, completions, hover text, definitions and references. A type and a constructor with the same name have separate references. |
| Signature help | Show the active parameter at the cursor, including in partially applied calls. |
| Rename | Check edits in memory before returning a workspace edit. |
| Format and close | Return text edits for formatting. On close, remove the in-memory copy and recheck open projects. |

[Signature help](../../compiler/src/lsp_signature.eidos) highlights the second parameter before `2` in both `add(1, 2)` and `add(1)(2)`.

For incomplete calls the server tries checking the declarations that parsed successfully. A binding such as `step := add(3);` can still supply a signature while editing `step(1,`.

If checking fails, explicit signatures remain available. Temporary results do not replace diagnostics or affect builds or renames. Missing type information can leave a call without a hint.

A worker handles checks in document version order. The input thread continues accepting messages and `$/cancelRequest`. The server skips cancelled work or discards its result.

The [editor index](../../compiler/src/recovery.eidos) recovers from missing closing delimiters at the end of a file and expands complete declarations without suppressing the original diagnostics.

For macro bindings, the [server](../../compiler/src/lsp_bindings.eidos) traces the expanded function introduced by `Syntax.lambda` back to the source name, including bindings in `@collect`.

## Package boundaries

A dependency searches its own module and parent modules. It cannot use declarations from the calling package. An inline module cannot reopen a module defined in another file. Standard types and protocols remain available.

## Native debugging

Build with `-g` to include function names, source coordinates, local variables and field layouts. The [debug metadata generator](../../compiler/src/debug_meta.eidos) records them in LLVM IR.

```powershell
& $compiler build examples/weather --locked -g -o target/weather.exe
llvm-readobj --coff-debug-directory target/weather.exe
llvm-pdbutil dump -symbols -l -modi=0 target/weather.pdb
```

For Windows MSVC targets, open the executable and its matching PDB in a compatible debugger. Try setting a breakpoint in the [conversion function](../../examples/weather/units/temperatures.eidos).

On Linux targets, inspect the DWARF information to find functions, filenames and variable locations.

```powershell
& $compiler build examples/weather -g --emit obj --target aarch64-unknown-linux-gnu -o target/weather.o
llvm-dwarfdump --verify target/weather.o
llvm-dwarfdump --debug-info --debug-line target/weather.o
```

## Protocol ownership

An [instance](../../compiler/src/instances.eidos) must live in the package defining the protocol or the outermost nominal type. Importing both from a dependency does not confer ownership.

Recursive instance prerequisites must decrease structurally. A type variable cannot appear more often in a prerequisite than in the instance head. Otherwise substitution could make a recursive requirement grow.

The [rename checker](../../compiler/src/lsp_rename.eidos) rechecks the project in memory and compares declaration and reference identities in source order. It rejects changes that silently redirect a reference, even if the project still type-checks. Built-ins, dependencies, foreign functions and explicit exports are excluded.

Clients supporting versioned workspace edits receive `documentChanges`. Others receive `changes` grouped by URI. When multiple modules share a file, their edits must agree.
