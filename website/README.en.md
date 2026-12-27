# Eidos website

[简体中文](README.md)

## Read the guides offline

Install Node.js 22 or later. Run these commands from the repository root to build the bilingual site with local fonts and examples.

```sh
npm --prefix website ci
npm --prefix website run build -- --release
```

Open `website/dist-release/en/index.html` for English or `website/dist-release/index.html` for Chinese. To serve the site, copy the contents of `website/dist-release` to a static site root or subdirectory.

The homepage links to [Binary codecs and validation](../docs/en/records.md). Visit `examples.html` to download programs. The examples page and the [Ion Relay guide](../docs/en/game-tui.md) replay the same recording. The offline download in `examples/ion-relay.zip` includes the game, terminal framework and instructions.

## Run an example in the browser

Open `website/dist-release/en/playground.html`. Choose an example or paste a program into the editor. Press **Ctrl + Enter** to run it. **Type** shows the inferred type of `main`. **Format** rewrites the buffer using the compiler’s formatter. **Download** saves an `.eidos` file.

The browser runs the Eidos 1.1.0 interpreter locally. Each run has a 10-second deadline and a 256 MiB memory limit. Use the [local compiler](../docs/en/compiler.md) for files, networking and native calls. To use `@derive(Binary, Validate)`, install Eidos 1.10.0 or later.

**Copy link** includes the source in the URL fragment. Check your code for sensitive information before sharing it. Opening a shared program displays the code and waits for the reader to run it. Local file links work only where the same path is accessible.
