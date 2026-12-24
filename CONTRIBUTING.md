# Contributing to Eidosc

## Development workflow

1. Create a short-lived branch from the latest `main`.
2. Keep changes focused and include tests for observable behavior.
3. Use a Conventional Commits subject.
4. Open a pull request targeting `main` and wait for required checks.
5. Use squash merge after review.

Suggested branch prefixes are `feat/`, `fix/`, `chore/`, `docs/`, `perf/`,
`refactor/`, and `test/`.

## Local verification

Work on the [self-hosted compiler](compiler/src) and [native runtime](runtime/native) with the [standalone SDK](docs/en/compiler.md#rebuild-with-eidos). The Rust seed compiler is deprecated. Keep its historical build and compatibility tests separate from self-hosting verification. The optional Rust source backend is part of the Eidos compiler.

From the checkout root, set `$sdk` to the unpacked Windows SDK and `$compiler` to the executable [rebuilt from this checkout](docs/en/compiler.md#rebuild-with-eidos). If the seed cannot parse selective imports, follow the [SDK upgrade instructions](design/compiler-validation.en.md#test-the-compiler).

```powershell
$env:EIDOS_SYSROOT = (Get-Location).Path
$env:EIDOS_RUNTIME_ROOT = $sdk
& $compiler check compiler --offline --locked
python -B scripts/bootstrap/test_maintenance.py $compiler
```

For changes to the historical .NET workspace, run these checks separately.

```powershell
dotnet build Eidosc.sln --nologo
dotnet test src/Eidosc.Tests/Eidosc.Tests.csproj --nologo
dotnet run --project src/Eidosc.Cli -- --help
```

Changes to native code generation or the runtime require a working Clang/LLVM
installation. Changes to syntax, semantics, diagnostics, manifests, or language
services should include the corresponding compiler, CLI/LSP, and editor-facing
tests.

For project creation, run `python -B scripts/bootstrap/test_scaffold.py $compiler -v`.
The suite checks [new and existing projects](docs/en/projects.md#create-a-project),
including local library consumption, conflicts, rollback and concurrent writers.
Run `python -B scripts/bootstrap/test_cli.py $compiler -v` for the command guide,
interactive lessons, interpreter sessions, test discovery, structured diagnostics,
SDK checks and the library index. The suite verifies source ranges and compares
the CLI index with the language server's response.

## Code style

### Match subjects, Boolean negation and indexing

Run `python -B scripts/bootstrap/test_language_131.py $compiler -v` with the rebuilt compiler. The [expression fixture](tests/fixtures/language_131.eidos) checks evaluation order, failure propagation and local name shadowing across the interpreter and both native backends. The suite also runs the [guide example](docs/en/language.md#matching-a-value-immediately) and checks syntax trees, editor bindings and formatting.

### Named fields

Run `python -B scripts/bootstrap/test_named_fields.py $compiler -v` with the rebuilt compiler. The [named field fixture](tests/fixtures/named_fields.eidos) covers nested reads, branch patterns and local destructuring. The suite also exercises field renaming, completion and compatibility with method calls.

### Type aliases, interpolation and alternative patterns

Use `python -B scripts/bootstrap/test_language_13.py $compiler -v` with a compiler rebuilt from this checkout. The suite executes the [language examples](docs/en/language.md#type-aliases-interpolation-and-alternative-patterns) and checks the interpreter, native and Rust backends, macros, diagnostics, formatting and editor bindings. Follow the [upgrade instructions](docs/en/compiler.md) when starting from a 1.2 SDK.

### File metadata and exact binary encoding

Run `python -B scripts/bootstrap/test_metadata_float.py $compiler -v` with the matching runtime. On Linux, run the test on both x86_64 and AArch64. Their file opening flags differ. The tests check the interpreter, LLVM and Rust backends against timestamps, link behavior and binary rounding cases.

### Block statements

Use `expr;` for an expression whose inferred type is `()`. Keep `_ := expr;` for intentional discards of other or unknown types. Check the success type before shortening `_ := operation()?;`. Preserve the last expression without a semicolon to return its value. An omitted tail yields `()`. See [block results](docs/en/language.md#block-results-and-semicolons) and run [the unit statement tests](scripts/bootstrap/test_unit_statements.py). Keep shared standard library sources readable by the historical seed where required for compatibility tests.

### Eidos calls and imports

Choose the shortest spelling that makes the binding clear. These conventions apply to code checked by the self-hosted compiler. Check the target compiler and scope before migrating older examples or library implementations.

| Situation | Preferred form |
| --- | --- |
| Collections share an operation and its semantics | Use the [collection protocols](stdlib/collections.eidos). Write `size(xs)`, save `at(0)` for partial application, or chain `xs.reverse().at(0)`. |
| A file repeatedly calls a module, or several modules define the same name | Import the names in the narrowest useful file or module scope. Group them as `use Tree.{end, start, value};`. Give a conflicting name a meaningful alias, as in `use Array.get as fetch;`. |
| A known argument or receiver identifies one public function | Use an [associated call](docs/en/projects.md#selecting-names-from-a-module) such as `magnitude(sample)` or `sample.magnitude()`. Import or qualify a standalone function value. |
| The module explains a one-off operation, resolves ambiguity or preserves a specific contract | Keep the qualifier. For example, `List.isEmpty(xs)` can inspect the first constructor while generic `isEmpty(xs)` counts the list. |

Preserve the binding, argument types, partial application and observable evaluation order. A chain evaluates the receiver once, before its explicit arguments, and passes it last. For example, `Array.append(read(), next())` can become `read().append(next())`. Writing `append(next(), read())` reverses the two calls. A local binding wins even if its type later fails to match.

For compiler code, explicitly import common names such as `Tree.value`, `Tree.start` and `Ir.end` when several modules expose them. This limits the dependencies considered before inference. Avoid mechanical prefix removal or wrappers introduced only to shorten a name.

Run `fmt <path> --check --offline` and check the affected program. For changes to lookup, imports or collection dispatch, run the [short-name tests](scripts/bootstrap/test_short_names.py). For broad migrations, compare formatted snapshots with the same compiler, including import costs and checking time. See the [measurement guide](design/compiler-validation.en.md#test-the-compiler) and [recorded comparison](https://github.com/dlqw/Eidosc/blob/main/tasklist.md#81-自举编译器已经减少了多少模块前缀).

```powershell
python -B scripts/bootstrap/test_short_names.py $compiler -v
python -B scripts/bootstrap/measure_source.py --compiler $compiler
& $compiler check compiler --locked --offline --timings
```

### C# and repository hygiene

- Use four spaces in C# files.
- Keep nullable reference types enabled.
- Prefer file-scoped namespaces.
- Add comments for public API contracts and non-obvious invariants, not for the
  editing process.
- Do not commit generated binaries, local IDE settings, debug output, or secrets.

## Reporting problems

Use GitHub Issues for reproducible bugs and feature requests. Include the Eidosc
version, host platform, input or project shape, expected result, actual result,
and a minimal reproduction when possible.
