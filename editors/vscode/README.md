# Eidos IDE

Open an .eidos file in a trusted local workspace. The platform-specific extension includes eidosc and starts its language server automatically. The server reads the nearest Eidos.toml and checks unsaved files together.

Use **Go to Definition**, **Find All References**, **Rename Symbol**, **Format Document** and **Quick Fix** in the editor. Completion, signature help, inferred signatures, semantic tokens and the outline update while you type.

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

## Eidos commands

**Testing.** Open a saved Eidos file, then expand its project in the **Testing** view. Discovery lists tests offline. Use the run button beside a test to run its full name, or run a project to see individual results. Select a failure to open the expression and inspect its output. The extension asks you to save modified sources before execution. If the selected language server lacks structured reports, use **Run Project Tests** in the terminal.

- **Search Standard Library** finds declarations by name, signature, effect or source file. Try `ConsoleWrite`, press Enter to jump to the definition, or use the copy button to copy a qualified name. The index comes from the active SDK.
- **Start Interactive Lessons** opens six exercises in the terminal. Enter an expression using `x`, or ask for `:hint` or `:solution`. Each exercise checks three examples.
- **Open Playground** starts an interpreter session. Try `:def twice :: (x) => x + x;` followed by `twice(21)`. Use `:help` for more commands. Only enter trusted code.
- **Run Project Tests** runs the saved project's `test_` functions. Type `test` to insert an example or start with `eidosc new hello --with-tests`. Tests take `()` and return `bool`.
- **Run Changed Tests** skips pure tests that already passed with unchanged dependencies. Failed and effectful tests run again. The output counts unchanged results separately. Use **Run Project Tests** for a full run.
- **Explore Syntax Tree** opens the parsed tree beside the source. Search by node kind or name, fold branches and select nodes to reveal their source tokens. Follow tracks the cursor. Synthetic nodes share anchors with the expressions that produced them.
- **Generate Code** offers match functions for unions and implementation skeletons for protocols in the current buffer, plus snippet templates. Insert the skeleton at a declaration boundary. Press Tab to replace default expressions with bodies of the required types. Module-qualified patterns require visible constructors.
- **Fix All Safe Syntax Errors** inserts missing semicolons and final closing delimiters when the whole result parses. For explicit save actions use the following settings.
- **Check Project** can check unsaved buffers. With Eidos 1.10 or newer in a trusted workspace, the extension shares checked code between the language server, tests and native builds when the terminal and server use the same compiler. Save the project before building or running tests. **Run Changed Tests** needs this shared service.
- **Interpret Program**, **Build Native Program**, **Show Macro Expansion** and **Inspect Intermediate Representation** use the saved project entry or the current standalone file. Native builds require the appropriate LLVM tools and linker. The interpreter runs your program.
- **Preview Macro Steps** opens a read-only view beside the source. Place the cursor in a call and run the command to focus its first expansion. Follow the links to the call and the template or declaration. The view includes completed steps and diagnostics even when type checking fails. The command runs offline and requires a server with expansion reports. **Show Macro Expansion** still prints the full program in a terminal.
- **Restart Language Server** and **Show Language Server Output** help diagnose a failed launch. Set `eidos.compilerPath` to an absolute path to override the included binary. Custom builds must support the same LSP extensions.

When a folder is open, the task working directory is the manifest directory or the standalone file's directory. In a window with no folder, VS Code runs tasks from the user home directory. Open the project folder before interpreting programs that use relative file paths.

```json
{
    "[eidos]": {
        "editor.defaultFormatter": "dlqw.eidos-ide",
        "editor.formatOnSave": true,
        "editor.codeActionsOnSave": { "source.fixAll.eidos": "explicit" }
    },
    "eidos.inlayHints": true
}
```

## Build from the compiler checkout

The 1.4.0 server completes `IO.` members in effect rows. An unknown member can offer a spelling correction. Follow related diagnostic locations to the declared bound, callback and operation. The editor leaves the choice of which effects to permit to the author.

Use Node.js 22 and npm. Set `EIDOS_SDK` to an unpacked [standalone SDK](https://github.com/dlqw/Eidosc/releases) matching the extension version and host platform. In a clean checkout of editors/vscode, run `npm ci`, `npm test`, then `npm run package`. Packaging checks the SDK manifest, file hashes and executable version. The extension supplies the bundled standard library to the server and uses standalone runtime objects for native builds. Use **Extensions: Install from VSIX** to install the resulting file.

Packaging also checks the server's initialization response for library definition support. A release SDK with the same version may predate this feature. In that case, rebuild the SDK from the current checkout. After packaging, run the integration suite in an isolated VS Code Extension Development Host from this directory.

```powershell
code --new-window --wait --disable-extensions --user-data-dir="$env:TEMP/eidos-host-profile" --extensions-dir="$env:TEMP/eidos-host-extensions" --extensionDevelopmentPath="$PWD" --extensionTestsPath="$PWD/test/host.cjs"
code --new-window --wait --disable-extensions --user-data-dir="$env:TEMP/eidos-switch-profile" --extensions-dir="$env:TEMP/eidos-switch-extensions" --extensionDevelopmentPath="$PWD" --extensionTestsPath="$PWD/test/switch.cjs" ../..
```
