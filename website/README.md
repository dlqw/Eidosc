# Eidos 语言官网

[English](README.en.md)

官网会从当前仓库生成中英文首页、示例页、文档和源码页面。英文 README 引用的指南已经收录在[英文文档目录](../docs/en)中，图形示例的英文说明则保存在各自的项目目录里。网页使用了相对链接和本地字体，所以你可以直接打开构建结果，也可以把它部署到静态服务器的子目录中。

## 本地预览

你需要安装 Node.js 22 或更高版本。我们接下来先在仓库根目录打开 PowerShell，再安装官网依赖并生成页面。

```powershell
Set-Location website
npm ci
npm run build
```

你可以在浏览器中打开 `website/dist/index.html` 查看中文首页，或者打开 `website/dist/en/index.html` 查看英文首页。[构建脚本](src/build.mjs)会从 [Cargo.toml](../Cargo.toml) 读取编译器版本，从[品牌资源目录](../docs/brand)复制标志，并将[文档](../docs)转换成带有目录和源码链接的静态页面。

中文示例页和英文示例页分别位于 `website/dist/examples.html` 和 `website/dist/en/examples.html`。每个示例都提供了可下载的 `.eidos` 源码和运行结果。

[《Ion Relay》教程](../docs/game-tui.md)和中英文示例页会播放同一局游戏。[录制程序](src/record-tanks.c)会代替终端接收原版游戏在演示模式下输出的字符格。网页会按原来的帧间隔重放这些变化。你可以用下方的 `npm run demos` 命令重新录制。网站还会把[游戏](../examples/tanks/main.eidos)、[终端框架](../packages/game-tui/tui.eidos)和使用说明打包到 `dist/examples/ion-relay.zip`。

## Playground

中文和英文的在线编辑器分别位于 `website/dist/playground.html` 和 `website/dist/en/playground.html`。打开页面后，你可以直接修改代码，按 Ctrl + Enter 运行，也可以查看 `main` 的类型、格式化代码或下载源文件。

[浏览器入口](../src/playground.rs)使用了编译器的类型检查器、格式化器和解释器。[编辑器](src/playground.js)会为每次运行创建独立的 Web Worker。程序不会被上传到服务器。单次运行的上限是 10 秒，WebAssembly 内存上限是 256 MiB。文件、网络、系统命令和原生外部函数需要本地工具链。复制的链接会包含源代码，本地文件链接只适用于相同的文件路径。

仓库已经保存了压缩后的解释器，所以普通网站构建只需要 Node.js。修改编译器后，我们会在仓库根目录执行以下命令，重新生成浏览器版本。

```powershell
rustup target add wasm32-unknown-unknown
npm --prefix website run playground
npm --prefix website run build
```

## 图形示例

示例页的最后两项分别展示了 [Direct3D 三角形](../examples/triangle/README.md)和 [Cornell Box](../examples/cornell/README.md)。网页会显示本地程序输出的画面并提供完整源码包。读者可以在同一个位置切换线框、深度和光照三种视图。

## 更新首页演示

[山景程序](demos/valley.eidos)会为七个时刻计算像素的颜色编号，[圆周连线程序](demos/chords.eidos)会为十一种倍数计算线段的端点。网页会给山景应用各时刻的调色板，并根据程序的输出绘制图形。浏览器在交互时会读取预先计算的结果，所以离线浏览时可以直接使用这些演示。

山景和圆周连线会在进入视野后各自播放。读者点击、拖动或用键盘调整滑块后，对应的动画会暂停 5 秒。读者也可以用滑块右侧的按钮暂停或继续播放。如果读者在系统中开启了减少动态效果的选项，两个演示都会默认暂停。

如果你修改了演示程序，我们将先在仓库根目录准备两套编译器。山景和圆周连线仍然会使用 Rust 种子编译器。因为[坦克大战](../docs/game-tui.md)已经采用了 Eidos 1.2 的语法，所以录制程序和测试会使用 1.2 的独立工具包。我们将把 `$sdk` 设为包含 `manifest.json` 的工具包目录的绝对路径，再重新生成[演示数据](data)并验证输出。

```powershell
cargo build --release --locked
$env:EIDOS_RUNTIME_ROOT = $sdk
npm --prefix website run demos
npm --prefix website test
```

## 更新首页的完整示例

读者可以在中英文首页的完整示例区切换五个程序。浏览器会在每次运行时创建独立的 WebAssembly 实例，并显示程序的标准输出。[示例配置](src/programs.mjs)会指定各个程序的源码和标签。首页只在 `@eval` 所在的那一行保留了注释。读者可以在示例详解页复制或下载原始程序。对于编译期计算、自动派生和语法宏，页面还会显示编译器在 `eidosc expand` 中输出的对应定义。

如果你修改了这五个程序中的任何一个，你需要先构建发布版编译器，并准备好支持 WebAssembly 的 Clang 和 `wasm-ld`。接下来，我们会在 `website` 目录运行以下命令。

```powershell
npm run programs
npm test
```

[生成脚本](src/compile-programs.mjs)会调用 Eidos 编译器生成 LLVM IR。因为 Eidos 会在数组头部的链接字段中保存 64 位容量，所以脚本会为这个字段保留八个字节，再用 Clang 生成 wasm32 模块。这项适配只覆盖了首页选用的五个单线程示例。脚本会对照解释器和原生程序的输出，然后保存[模块及源码摘要](data/programs.json)。静态网站的构建脚本会检查源码摘要，并将模块嵌入首页，所以读者可以离线运行示例。

## 验证示例

我们将先按照[编译器说明](../docs/compiler.md)准备 Rust、LLVM、Clang 和本机链接器，并且将 `$sdk` 设为 Eidos 1.2 工具包的绝对路径。接下来，我们会在仓库根目录打开 PowerShell 并运行以下命令。

```powershell
cargo build --release --locked
$env:EIDOS_RUNTIME_ROOT = $sdk
Set-Location website
npm ci
npm test
```

[网站测试](test.mjs)会重新构建网站，并且会用解释器和原生后端运行[校准程序](../examples/calibrate.eidos)、[示例页程序](examples)和[首页演示](demos)。测试会逐一核对两种语言的示例代码、输出、文档链接和锚点。

## 发布文件

静态服务器只需要 `website/dist` 目录里的内容。构建过程会把文档引用的源码一并生成网页，所以发布前需要检查当前版本的文档和源码。网站会把编译器仓库的地址保留为 [dlqw/Eidosc](https://github.com/dlqw/Eidosc)。
