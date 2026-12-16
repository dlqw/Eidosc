<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/eidos-lockup-dark.svg">
    <img src="docs/brand/eidos-lockup.svg" width="252" alt="Eidos">
  </picture>
</h1>

<p align="center">
  <a href="README.md">简体中文</a> · English　│　<a href="website/README.md">Website</a> · <a href="docs/compiler.md">Compiler</a> · <a href="docs/api.md">Standard library</a> · <a href="editors/vscode/README.md">VS Code</a>
</p>

**Eidos is a statically typed functional language that compiles to native code.** Write a numeric transformation once and use it on optional values, arrays and your own data types. The compiler infers types and checks effects before the program runs.

These examples use [eidosc 0.1.0 built with Rust](Cargo.toml). For the .NET toolchain, see [Eidosc 0.9.0-alpha.1](README.dotnet.md).

```text
add :: (x, y) => x + y;

calibrate :: (offset, xs) => xs.map(add(offset));

main :: () {
    adjust := calibrate(2);
    (adjust(Some(40)), adjust([40, 41, 42]))
}
```

In this [calibration example](examples/calibrate.eidos), `calibrate(2)` returns a function waiting for data. Applying it to `Some(40)` preserves the wrapper. Applying it to the array adds two to each element. A missing reading stays `None`.

## Run your first program

This source tree contains the Rust implementation of `eidosc 0.1.0`. The commands below were tested on Windows x86_64 with MSVC, Rust 1.95.0 and Clang 22. Open PowerShell in the directory containing `Cargo.toml`, build the compiler and run the interpreter.

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler interpret examples/calibrate.eidos
```

```console
(Some(42), [42, 43, 44])
```

Check the program, inspect the inferred type and build a standalone executable. Native builds use Clang and the system linker.

```powershell
& $compiler check examples/calibrate.eidos
& $compiler type examples/calibrate.eidos --entry calibrate
& $compiler build examples/calibrate.eidos -o target/calibrate.exe
.\target\calibrate.exe
```

The compiler infers `a -> f(a) -> f(a) where Functor(f), Num(a)`. The `Num` constraint permits addition. The `Functor` constraint lets `map` transform elements while preserving the container. See [deriving Functor](website/examples/derive.eidos) for a user-defined example.

## Explore the language

In the [composition example](website/examples/compose.eidos), `compose(double, inc)` returns a function you can pass to `map`. Each element is incremented first, then doubled. In the [parallel example](website/examples/share.eidos), two pure computations share an immutable array. They return the sum and the sum of the doubled values alongside the original array.

| Question | Example | Guide |
| --- | --- | --- |
| How can a player take over a replay in progress? | [Ion Relay, a terminal tank game](examples/tanks/main.eidos) | [Game tutorial in Chinese](docs/game-tui.md) · [Game TUI source](packages/game-tui/tui.eidos) |
| How do I preserve a missing reading and its cause? | [Sensor calibration](examples/readings.eidos) | [Patterns and types](design/language.md) |
| How should my code handle overflow? | [Checked and saturating arithmetic](examples/arithmetic.eidos) | [Numbers](docs/arithmetic.md) |
| Can two tasks update the same input independently? | [Parallel updates](examples/updates.eidos) | [Arrays](docs/arrays.md) · [Parallelism](docs/parallel.md) |
| How do I organize modules and dependencies? | [Weather project](examples/weather/Eidos.toml) | [Projects](docs/projects.md) |

## Working with Eidos

In `add(1, 2)`, the arguments are applied in sequence, so `add(1)` is useful on its own. A tuple function such as `sumPair((1, 2))` receives the pair in one application. The [staged evaluation example](examples/staged.eidos) shows when effects occur.

| Area | Resources |
| --- | --- |
| Language | [Protocols](docs/protocols.md) · [Macros](docs/macros.md) · [Metaprogramming](design/metaprogramming.md) |
| Libraries | [API reference](docs/api.md) · [Lists](docs/lists.md) · [Parsers](docs/parsers.md) · [Files](docs/files.md) |
| Tools | [CLI](docs/compiler.md) · [VS Code](editors/vscode/README.md) · [Debugging](docs/projects.md) |
| Native code | [LLVM backend](docs/control-flow.md) · [Memory management](design/native.md) · [Cross-compilation](docs/cross-linux.md) |

The detailed guides are in Simplified Chinese. Run `cargo test --locked --test grammar --test check` to check the documentation examples. [Differential tests](tests/differential.rs) compare interpreted and native results. For reproducible measurements see the [benchmark guide](docs/benchmarks.md).

[Version notes](changelogs/0.1.0.md) · [Validation](design/validation.md) · [Open tasks](tasklist.md) · [Website source](website/README.md) · [Report an issue](https://github.com/dlqw/Eidosc/issues)
