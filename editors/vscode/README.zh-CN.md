# Eidos IDE

[English](README.md)

Eidos IDE 已经为 VS Code 提供了 Eidos 代码补全、错误诊断、定义跳转和格式化功能。你在受信任的本地工作区中打开 `.eidos` 文件后，插件会自动启动内置的语言服务，并且会检查尚未保存的代码。

## 安装和选择工具链

你可以在 VS Code 的命令面板中运行 `Extensions: Install from VSIX`，然后选择与当前系统和处理器架构匹配的插件包。插件已经包含了编译器和标准库。

你可以打开一个使用了 `Console.writeText` 的 Eidos 文件，将光标移到 `writeText` 上，再按 **F12**。编辑器会打开 `stdlib/system.eidos` 中的函数定义。

你可以单击状态栏中的 **Eidos**，然后选择内置 SDK、本地 SDK 或标准库源码目录。插件会为当前工作区记住这次选择。如果你需要指定编译器的可执行文件，可以将 `eidos.compilerPath` 设置为该文件的绝对路径，然后运行 `Eidos: Quick Setup`。

## 格式化代码

你可以在命令面板中运行 `Eidos: Format Document`，插件会格式化当前文件中的全部代码。这条命令不会主动保存文件。你也可以先选中一段连续的代码，再运行 `Eidos: Format Selection`。插件会保留选区以外各行的内容。如果选区恰好在下一行的行首结束，格式化工具会跳过这一行。

如果另一个函数还没有写完，你仍然可以选中已经写好的函数进行格式化。插件无法解析选区所在的声明时，会保留原文。你为 Eidos 启用 `editor.formatOnType` 后，插件会在你输入 `;` 或 `}` 时尝试格式化当前行。注释和字符串里的这两个字符不会触发修改。

如果你希望 VS Code 在保存时自动格式化 Eidos 文件，可以将以下配置加入 `settings.json`。VS Code 自带的文档格式化和选区格式化命令也会使用 Eidos IDE。

```json
{
    "[eidos]": {
        "editor.defaultFormatter": "dlqw.eidos-ide",
        "editor.formatOnSave": true
    }
}
```

你可以在 `Eidos.toml` 所在的目录中创建 `eidosfmt.toml`，让插件和命令行共用项目配置。格式化工具会从源文件所在的目录开始向上查找，直到项目根目录为止，并且会采用最近的配置文件。在以下示例中，格式化工具会用两个空格表示一级缩进，并且会为每行代码额外添加至多六个空格以对齐各列。

```toml
indent_width = 2
max_padding = 6
```

你在 VS Code 中显式设置的选项会覆盖项目中的对应值。其余选项会继续使用项目配置。你可以在 VS Code 的设置中重置某一项，恢复项目为该项指定的值。

| VS Code 设置 | 项目配置 | 默认值 | 取值范围 |
| --- | --- | --- | --- |
| `eidos.format.align` | `align` | `true` | `true` 或 `false` |
| `eidos.format.maxPadding` | `max_padding` | 12 | 额外添加 0 至 40 个空格 |
| `eidos.format.lineWidth` | `line_width` | 100 | 40 至 240 列 |
| `eidos.format.indentWidth` | `indent_width` | 4 | 每级 1 至 8 个空格 |

当你将 `align` 设为 `false` 或将 `max_padding` 设为 `0` 时，格式化工具会关闭列对齐。格式化工具会根据目标行宽选择换行位置，但是较长的字符串或注释仍然可能超过这个宽度。

部分旧版语言服务只能格式化整个文件，并且可能会忽略格式化设置。如果你需要使用选区格式化和项目配置，可以运行 `Eidos: Use Bundled SDK` 切换到内置的 SDK。

## 检查和运行项目

你可以运行 `Eidos: Check Project` 检查尚未保存的修改。运行项目或测试以前，你需要先保存源文件。你可以在 VS Code 的测试视图中运行单项测试，也可以运行 `Eidos: Run Project Tests` 执行整个项目的测试。

如果编辑器无法跳转到定义，你可以先将鼠标移到状态栏的 **Eidos** 上，核对当前使用的标准库和语言服务路径，再运行 `Eidos: Show Language Server Output` 查看错误信息。
