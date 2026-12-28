# VS Code extension tests

From `editors/vscode`, use Node.js 22 and run `npm ci` followed by `npm test`. The tests check the extension bundle and the formatting middleware without starting VS Code.

For integration tests, set `EIDOS_SDK` to a matching unpacked SDK and run `npm run package`. Packaging checks the SDK's version, hashes and language server capabilities. The following PowerShell commands start separate Extension Development Hosts with disposable profiles.

```powershell
$root = Join-Path $env:TEMP ("eidos-host-" + [Guid]::NewGuid())
$sample = New-Item -ItemType Directory -Path "$root/sample" -Force
code --new-window --wait --disable-extensions --user-data-dir="$root/format-profile" --extensions-dir="$root/format-extensions" --extensionDevelopmentPath="$PWD" --extensionTestsPath="$PWD/test/formatting-host.cjs" "$($sample.FullName)"
code --new-window --wait --disable-extensions --user-data-dir="$root/host-profile" --extensions-dir="$root/host-extensions" --extensionDevelopmentPath="$PWD" --extensionTestsPath="$PWD/test/host.cjs"
code --new-window --wait --disable-extensions --user-data-dir="$root/switch-profile" --extensions-dir="$root/switch-extensions" --extensionDevelopmentPath="$PWD" --extensionTestsPath="$PWD/test/switch.cjs" ../..
```

The formatting test requires an empty workspace because it writes a sample file, `eidosfmt.toml` and workspace settings. It checks selection boundaries, unsaved changes, project settings, explicit overrides and format on save. To exercise an older server, configure `eidos.compilerPath` in a separate test profile and set `EIDOS_TEST_LEGACY_FORMAT=1` for that run.
