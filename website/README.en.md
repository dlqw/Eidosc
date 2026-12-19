# Eidos website

## Playground

The Playground runs Eidos inside your browser. To open the English editor locally, install Node.js 22 or later and run these commands from the root of the checkout.

```sh
npm --prefix website ci
npm --prefix website run build
```

Open `website/dist/en/playground.html` in your browser. Choose an example or paste a program into the editor. Press **Ctrl + Enter** to run it. **Type** shows the inferred type of `main`. **Format** rewrites the buffer using the compiler's formatter. You can download your program as an `.eidos` file.

The [editor](src/playground.js) starts a separate Web Worker for each request. The [WebAssembly module](../src/playground.rs) runs the type checker, formatter and interpreter locally. Each run has a 10-second deadline and a 256 MiB memory limit. For files, networking, system commands and native calls, use the [local compiler](../docs/en/compiler.md).

**Copy link** includes your source in the URL fragment. A local file URL works only where the site is available at the same path. Opening a shared program does not execute it.

## Browse the site offline

Open `website/dist/en/index.html` for the English homepage or `website/dist/en/examples.html` for the examples. The site uses relative links and local fonts. You can also serve the contents of `website/dist` at a site root or under a subpath.

The [build script](src/build.mjs) reads the version from Cargo.toml and renders the guides and linked sources. The [Ion Relay guide](../docs/en/game-tui.md) and the examples page replay the same recording. The graphics projects include the [Direct3D triangle](../examples/triangle/README.en.md) and the [Cornell Box renderer](../examples/cornell/README.en.md).

## Refresh the site data

A compressed interpreter ships with the site sources. After a compiler change, rebuild it from the repository root.

```sh
rustup target add wasm32-unknown-unknown
npm --prefix website run playground
npm --prefix website run build
```

The landscape and circle illustrations use saved outputs from the Rust seed compiler. The [Ion Relay recorder](src/demo-data.mjs) uses the Eidos 1.2 SDK to capture terminal cells. After setting up both compilers as shown below, run `npm --prefix website run demos` to refresh the recordings. Use `npm --prefix website run programs` to refresh the tabbed examples after changing their sources. This also requires `wasm-ld`.

## Verify the examples

Install LLVM, Clang and a native linker. Set `sdk` to the absolute path of the unpacked Eidos 1.2 SDK containing `manifest.json`, then run these commands from the repository root.

```sh
cargo build --release --locked
export EIDOS_RUNTIME_ROOT="$sdk"
npm --prefix website test
```

The tests rebuild the static site, check links and execute the sample programs.
