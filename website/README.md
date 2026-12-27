# Eidos 语言官网

[English](README.en.md)

## 我们怎样离线阅读文档

你可以在安装了 Node.js 22 或更高版本后，从仓库根目录运行下面的命令。构建程序会生成中英文页面，并且会将字体和示例保存在本机。

```sh
npm --prefix website ci
npm --prefix website run build -- --release
```

浏览器可以直接打开 `website/dist-release/index.html` 和 `website/dist-release/en/index.html`。如果你使用静态服务器，就可以将 `website/dist-release` 目录中的内容放在站点的根目录或子目录下。

你可以从首页打开[二进制编解码与数据验证指南](../docs/records.md)，也可以在 `examples.html` 中下载示例。示例页和[《Ion Relay》教程](../docs/game-tui.md)会播放同一局游戏。离线版的 `examples/ion-relay.zip` 已经包含了游戏源码、终端框架和使用说明。

## 我们怎样在浏览器里运行示例

你可以打开 `website/dist-release/playground.html`，选择一个示例或输入自己的程序，再按 **Ctrl + Enter** 运行。你也可以用 **查看类型** 查询 `main` 的推断类型，用 **格式化** 整理代码，或者用 **下载源码** 保存 `.eidos` 文件。

浏览器会在本机运行 1.1.0 版解释器。每次运行的时间上限为 10 秒，内存上限为 256 MiB。如果程序需要读写文件、访问网络或调用本机接口，你就需要使用[本地编译器](../docs/compiler.md)。如果程序使用了 `@derive(Binary, Validate)`，你就需要使用 1.10.0 或后续版本的工具包。

**复制链接** 会将源码保存在网址的片段中。因为源码会随链接一起分享，所以你需要先检查其中是否包含私密信息。接收者打开链接时，浏览器会显示源码，并且会等到接收者选择运行后才执行程序。本地文件的链接只有在接收者也能访问相同路径时才能打开。
