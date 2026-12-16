# The Eidos 1.0.0 compiler

The commands below use PowerShell from the root of a source checkout. The reference environment is Windows x86_64 with MSVC, Rust 1.95.0 and Clang 22. Cargo uses the versions in [Cargo.lock](../../Cargo.lock). By default `eidosc` emits LLVM IR, invokes Clang to produce an object and calls the native linker. Use `--backend rust` for the Rust source backend. Emitting Rust source with `--emit rust` also selects that backend.

## Run a source file

Start with [readings.eidos](../../examples/readings.eidos). It applies the same function to a custom type and an array. For a larger project, see [Ion Relay](game-tui.md).

The first command builds the compiler. The next commands check the program, query a type, expand [macros](macros.md) and run the code with both execution paths.

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler check examples/readings.eidos
& $compiler type examples/readings.eidos --entry calibrate
& $compiler expand examples/readings.eidos
& $compiler interpret examples/readings.eidos
& $compiler run examples/readings.eidos
```

`type` prints `i32 -> f(i32) -> f(i32) where Functor(f)`. Both runs print `(42, [3, 7], [42, 43, 44])`. Each standalone source file uses UTF-8 and has access to the [prelude](../../src/prelude.eidos). A single file may declare several modules.

| Command | Behavior |
| --- | --- |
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

`--emit obj` and `--emit lib` start at concrete public functions and functions requiring SIMD verification, then include reachable implementations. An explicit `--entry` also emits a program entry point. Provide external symbols during final linkage. On a freestanding target supply the allocator and termination functions. Export C functions with both `pub` and `@export`. Mark structures `@repr(C)`. Plain `pub` does not guarantee a C calling convention. The Rust, LLVM and assembly outputs also support libraries without `main`.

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

The [application checker](../../src/effects/application.rs) collects effects from all callbacks in an application before resolving their shared effect variable.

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

Creating `first` and `second` supplies too few arguments to run `combine`. The program logs `0`, then `1` and `3` on full application, and returns `(2, 3)`. Both complete calls require `IO`.

When branches return functions, the [checker](../../src/effects/join.rs) retains every possible effect. A callback passed to the resulting function must satisfy every branch. If one branch requires a pure callback and the other allows `IO`, the caller must supply a pure callback. The same rule applies to arrays of functions and `orelse`.

[Specialization tests](../../tests/specialization.rs) cover nested `forall` binders that reuse a name.
