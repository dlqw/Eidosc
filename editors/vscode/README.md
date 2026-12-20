# Eidos IDE

Open an .eidos file in a trusted local workspace. The platform-specific extension includes eidosc and starts its language server automatically. The server reads the nearest Eidos.toml and checks unsaved files together.

Use **Go to Definition**, **Find All References**, **Rename Symbol**, **Format Document** and **Quick Fix** in the editor. Completion, signature help, inferred signatures, semantic tokens and the outline update while you type.

## Eidos commands

- **Explore Syntax Tree** opens the parsed tree beside the source. Search by node kind or name, fold branches and select nodes to reveal their source tokens. Follow tracks the cursor. Synthetic nodes share anchors with the expressions that produced them.
- **Generate Code** offers match functions for unions and implementation skeletons for protocols in the current buffer, plus 18 templates. Insert the skeleton at a declaration boundary. Press Tab to replace default expressions with bodies of the required types. Module-qualified patterns require visible constructors.
- **Fix All Safe Syntax Errors** inserts missing semicolons and final closing delimiters when the whole result parses. For explicit save actions use the following settings.
- **Check Project**, **Interpret Program**, **Build Native Program**, **Show Macro Expansion** and **Inspect Intermediate Representation** use the saved project entry or the current standalone file. Native builds also require Clang and a linker. The interpreter runs your program.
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

After packaging, run the integration suite in an isolated VS Code Extension Development Host from this directory.

```powershell
code --new-window --wait --disable-extensions --user-data-dir="$env:TEMP/eidos-host-profile" --extensions-dir="$env:TEMP/eidos-host-extensions" --extensionDevelopmentPath="$PWD" --extensionTestsPath="$PWD/test/host.cjs"
```
