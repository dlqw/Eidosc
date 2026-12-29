# Eidos IDE

[简体中文](README.zh-CN.md)

Open an .eidos file in a trusted local workspace. The platform-specific extension includes eidosc and starts its language server automatically. The server reads the nearest Eidos.toml and checks unsaved files together.

Use **Go to Definition**, **Find All References**, **Rename Symbol**, **Format Document** and **Quick Fix** in the editor. Completion, signature help, inferred signatures, semantic tokens and the outline update while you type. In an effect row, type `IO.` to see available operations. Follow related diagnostic locations to the declared bound, callback and operation.

Press **F12** or **Ctrl+click** (**Cmd+click** on macOS) to open the declaration used by the current project. For example, `Array.reverse` opens the implementation in `stdlib/array.eidos`, `Some` opens its constructor in `src/prelude.eidos`, and `Array.get` opens its signature in `src/builtins.txt`. A module or dependency declared in `Eidos.toml` opens its local entry file. Compiler-generated primitives without a source declaration have no jump target. **Rename Symbol** leaves SDK declarations unchanged.

## Choose a toolchain

To check a fresh install, run `eidosc new helloworld` and open `helloworld/src/main.eidos`. Place the cursor on `Console` and press **F12**. The module declaration opens in `stdlib/system.eidos`. Go back and press **F12** on `writeText` to see the function in the same file. The extension includes these sources, so this works without a compiler checkout.

Open an Eidos file and click **Eidos** in the status bar to run **Eidos: Select Toolchain**. Hover over it to see the active library, compiler and server paths. Choose a local SDK folder, choose a source folder containing `src` and `stdlib`, or return to **Bundled SDK**. The extension checks the library before switching, restarts the server, and remembers the choice for this workspace. Your five most recent local choices are available in the picker.

Click the gear in the editor title bar or run **Eidos: Quick Setup** to clear a manual choice and resume automatic selection. A configured `eidos.compilerPath` takes priority. Otherwise an Eidos compiler checkout uses its own library with the bundled compiler. In a multi-root workspace, open a file in the desired checkout before running Quick Setup. Other projects use the bundled SDK.

| Choice | Compiler used by tasks | Library used by tasks and navigation |
| --- | --- | --- |
| Bundled SDK | Bundled compiler | Bundled library |
| Library source folder | Bundled compiler and runtime | Selected sources |
| Local SDK folder | Selected SDK's compiler and runtime | Selected SDK's library |

These choices use the extension's language server. To use a custom compiler, set `eidos.compilerPath` to an absolute executable path. When it points to a standalone SDK's `bin/eidosc` or `bin/eidosc.exe`, the extension uses the matching library and runtime by default. For a custom compiler, set `EIDOS_SYSROOT` and `EIDOS_RUNTIME_ROOT` in the environment that launches VS Code to override those paths.

For an older configured SDK that lacks library definitions or search, the extension checks whether its bundled server can load the selected sources. If so, the status bar shows **Bundled LSP**. Builds and existing project commands keep the selected compiler. The new lessons, playground and test runner use the server executable with the selected library. A custom executable outside an SDK still supplies its own server. If navigation is missing, select **Bundled SDK** or choose a compatible SDK folder. With a recent CLI, `eidosc doctor` also displays the source path used by the terminal.

## Format Eidos source

Run **Eidos: Format Document** to format the current buffer without saving it. To change only part of a file, select one range and run **Eidos: Format Selection**. The formatter leaves other lines alone. A selection ending at column zero excludes that last line.

You can format a complete function while another is unfinished. If the formatter cannot parse the selected declarations, it leaves them unchanged. To format the current line as you type, enable `editor.formatOnType` for Eidos. Typing `;` or `}` triggers formatting outside comments and strings.

The standard **Format Document** and **Format Selection** commands use the same formatter when you select **Eidos IDE** as the default. To format Eidos files on save, add this block to VS Code's `settings.json`.

```json
{
    "[eidos]": {
        "editor.defaultFormatter": "dlqw.eidos-ide",
        "editor.formatOnSave": true
    }
}
```

To share settings with the command-line formatter, put `eidosfmt.toml` beside `Eidos.toml`. The formatter looks for the nearest configuration starting in the source file's directory and stops at the project root. For example, this project uses two spaces per level and allows six extra spaces for alignment.

```toml
indent_width = 2
max_padding = 6
```

Each explicit VS Code setting overrides its project counterpart. Unset options keep the project's values. Reset a setting in VS Code to use the project value again.

| VS Code setting | Project key | Default | Accepted values |
| --- | --- | --- | --- |
| `eidos.format.align` | `align` | `true` | `true` or `false` |
| `eidos.format.maxPadding` | `max_padding` | 12 | 0 to 40 extra spaces |
| `eidos.format.lineWidth` | `line_width` | 100 | 40 to 240 columns |
| `eidos.format.indentWidth` | `indent_width` | 4 | 1 to 8 spaces |

Set `align` to `false` or `max_padding` to `0` to turn off column alignment. Line width is a wrapping target. A long string or comment can still exceed it.

Older custom language servers may support only whole documents and ignore formatting settings. Run **Eidos: Use Bundled SDK** for selection formatting and project settings.

## Eidos commands

**Testing.** Open a saved Eidos file, then expand its project in the **Testing** view. Discovery lists tests offline. Use the run button beside a test to run its full name, or run a project to see individual results. Select a failure to open the expression and inspect its output. The extension asks you to save modified sources before execution. If the selected language server lacks structured reports, use **Run Project Tests** in the terminal.

- **Search Standard Library** finds declarations by name, signature, effect or source file. Try `ConsoleWrite`, press Enter to jump to the definition, or use the copy button to copy a qualified name. The index comes from the active SDK.
- **Start Interactive Lessons** opens six exercises in the terminal. Enter an expression using `x`, or ask for `:hint` or `:solution`. Each exercise checks three examples.
- **Open Playground** starts an interpreter session. Try `:def twice :: (x) => x + x;` followed by `twice(21)`. Use `:help` for more commands. Only enter trusted code.
- **Run Project Tests** runs the saved project's `test_` functions. Type `test` to insert an example or start with `eidosc new hello --with-tests`. Tests take `()` and return `bool`.
- **Run Changed Tests** skips pure tests that already passed with unchanged dependencies. Failed and effectful tests run again. The output counts unchanged results separately. Use **Run Project Tests** for a full run.
- **Explore Syntax Tree** opens the parsed tree beside the source. Search by node kind or name, fold branches and select nodes to reveal their source tokens. Follow tracks the cursor. Synthetic nodes share anchors with the expressions that produced them.
- **Generate Code** offers match functions for unions and implementation skeletons for protocols in the current buffer, plus snippet templates. Insert the skeleton at a declaration boundary. Press Tab to replace default expressions with bodies of the required types. Module-qualified patterns require visible constructors.
- **Fix All Safe Syntax Errors** inserts missing semicolons and final closing delimiters when the whole result parses. To run it on explicit saves, add `"editor.codeActionsOnSave": { "source.fixAll.eidos": "explicit" }` to the `[eidos]` section in `settings.json`.
- **Check Project** can check unsaved buffers. With Eidos 1.10 or newer in a trusted workspace, the extension shares checked code between the language server, tests and native builds when the terminal and server use the same compiler. Save the project before building or running tests. **Run Changed Tests** needs this shared service.
- **Interpret Program**, **Build Native Program**, **Show Macro Expansion** and **Inspect Intermediate Representation** use the saved project entry or the current standalone file. Native builds require the appropriate LLVM tools and linker. The interpreter runs your program.
- **Preview Macro Steps** opens a read-only view beside the source. Place the cursor in a call and run the command to focus its first expansion. Follow the links to the call and the template or declaration. The view includes completed steps and diagnostics even when type checking fails. The command runs offline and requires a server with expansion reports. **Show Macro Expansion** still prints the full program in a terminal.
- **Restart Language Server** and **Show Language Server Output** help diagnose a failed launch. Set `eidos.compilerPath` to an absolute path to override the included binary. Custom builds must support the same LSP extensions.

When a folder is open, the task working directory is the manifest directory or the standalone file's directory. In a window with no folder, VS Code runs tasks from the user home directory. Open the project folder before interpreting programs that use relative file paths.

## Build from the compiler checkout

Use Node.js 22 and npm. Set `EIDOS_SDK` to an unpacked [standalone SDK](https://github.com/dlqw/Eidosc/releases) matching the extension version and host platform. In `editors/vscode`, run `npm ci` and then `npm run package`. Use **Extensions: Install from VSIX** to install the resulting file.

If packaging reports missing library navigation, macro steps or selection formatting, rebuild the SDK from the current checkout. Two SDK builds with the same version can support different editor features.
