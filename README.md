<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/eidos-lockup-dark.svg">
    <img src="docs/brand/eidos-lockup.svg" width="216" alt="Eidos">
  </picture>
</p>

<p align="center">
  English · <a href="README.zh-CN.md">简体中文</a> · <a href="https://rdququ.top/Eidosc/en/">Website</a> · <a href="https://rdququ.top/Eidosc/en/playground.html">Playground</a> · <a href="docs/en/compiler.md">Compiler</a> · <a href="docs/en/api.md">API</a>
</p>

**Eidos is a statically typed functional programming language.** You can run Eidos programs with the interpreter or compile them to native executables through LLVM.

**Write less code to express the rules of your program.** The compiler infers types when the evidence is sufficient and checks that every case is covered. The standard library handles traversal and data conversion. You decide which inputs are valid and how to handle failures.

In the [inventory parser](examples/inventory/movement/parse.eidos), `[id, item, quantity]` says that a row must contain exactly three fields. The compiler checks the length and extracts the fields. The program decides what makes a quantity valid. The [Eidos 1.7.0 language guide](docs/en/language.md#concise-code-and-runtime-costs) explains the design principle.

This repository contains the [self-hosted Eidos compiler](compiler), [native runtime](runtime/native), [standard library](stdlib), [language design notes](docs/en/language.md), and [VS Code extension](editors/vscode/README.md).

Once you have a standalone Eidos compiler, you can [rebuild the runtime and compiler](docs/en/compiler.md#rebuild-with-eidos) with LLVM and LLD. The rebuild needs neither a Rust toolchain nor a C runtime for Eidos.

**The [Rust seed compiler](src/main.rs) is deprecated.** It remains available for historical builds and compatibility checks. New language work belongs in [compiler/src](compiler/src). The optional [Rust source backend](compiler/src/rust_driver.eidos) remains available.

## Language features

- **[Types and effects](docs/en/language.md#effects-and-encapsulation)** A function’s type tells you which effects it can perform. For example, the compiler rejects a call to `println` inside a pure function.
- **[Compile-time evaluation](docs/en/macros.md#calling-ordinary-functions)** Use `@eval` to run a pure function at compile time and embed the result in your program.
- **[Integer types](docs/en/arithmetic.md#choosing-a-width)** Signed and unsigned integers can be 1 to 65,535 bits wide. Use `BigInt` for values that grow at runtime.
- **[Allocation and SIMD](docs/en/compiler.md#allocation-and-simd)** The compiler checks that `@noalloc` functions avoid heap allocations and that `@requireSimd` functions compile to vector instructions.
- **[Bare-metal programming](docs/en/compiler.md#bare-metal-programming)** Drivers can access device registers and control interrupts. The [AArch64 example](examples/freestanding/virt/main.eidos) boots in QEMU and writes to the serial port without libc.
- **[Standalone executables](docs/en/compiler.md#standalone-programs-on-windows-and-linux)** Use `--standalone` to build the [thread synchronization example](examples/standalone.eidos) for Windows x64 or Linux x86_64 and AArch64 without linking a C runtime.

## Type inference

The same `double` function can double the elements of an array or the leaves of a binary tree.

```eidos
@derive(Functor)
Tree :: union(a) {
    Leaf(a),
    Branch(Tree(a), Tree(a)),
}

double :: (xs) => xs.map(x => x * 2);

main :: () {
    tree := Branch(Leaf(1), Leaf(2));
    (double(tree), double([1, 2]))
}
```

With `@derive(Functor)`, the compiler generates `map` from the definition of `Tree`. The inferred type of `double` is `f(i32) -> f(i32) where Functor(f)`. Here, `f` can be either `Tree` or `Array`.

## Using Eidos

After [activating the SDK](docs/en/compiler.md#use-the-standalone-sdk), try `eidosc learn` for guided exercises. Run `eidosc new hello --with-tests`, then `eidosc test hello` and `eidosc interpret hello`. For an existing directory, see [initializing a project](docs/en/projects.md#initialize-an-existing-directory).

Run code and inspect function types in the [Playground](https://rdququ.top/Eidosc/en/playground.html). The [compiler guide](docs/en/compiler.md) covers local builds, and the [project guide](docs/en/projects.md) explains modules and dependencies.

## Example projects

<p align="center">
  <a href="docs/showcase/ion-relay.gif"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/showcase/ion-relay.svg">
    <img src="docs/showcase/ion-relay.gif" width="43%" alt="Ion Relay gameplay in an 80-column terminal"></picture></a>
  <a href="docs/showcase/triangle.png"><img src="docs/showcase/triangle.png" width="32.4%" alt="A triangle with interpolated vertex colors rendered by Direct3D 11"></a>
  <a href="docs/showcase/cornell-light.png"><img src="docs/showcase/cornell-light.png" width="21%" alt="Two white blocks casting soft shadows inside the Cornell Box"></a>
</p>

- [Ion Relay](docs/en/game-tui.md) is a terminal tank game written in Eidos.
- The [Direct3D 11 example](examples/triangle/README.en.md) uses Win32 and DXGI to display a colored triangle.
- A [software rasterizer](examples/cornell/README.en.md) written entirely in Eidos renders the Cornell Box on the CPU.

[Release notes](changelogs/1.7.0.en.md) · [Report an issue](https://github.com/dlqw/Eidosc/issues) · [MIT license](LICENSE)
