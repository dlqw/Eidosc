<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/brand/eidos-lockup-dark.svg">
    <img src="docs/brand/eidos-lockup.svg" width="216" alt="Eidos">
  </picture>
</p>

<p align="center">
  <a href="README.md">English</a> · 简体中文 · <a href="https://rdququ.top/Eidosc/">官网</a> · <a href="https://rdququ.top/Eidosc/playground.html">Playground</a> · <a href="docs/compiler.md">编译器</a> · <a href="docs/api.md">标准库</a>
</p>

**Eidos 是一门静态类型的函数式编程语言。** 你可以用解释器直接运行 Eidos 程序，也可以通过 LLVM 将它编译成原生可执行文件。

**我们希望程序员用更短的代码写清业务规则。** 编译器会推导能够可靠确定的类型，并且会检查程序是否处理了所有情况。标准库会负责集合遍历和数据转换。程序员仍然会决定哪些输入有效，以及程序遇到错误时应该怎样处理。

例如，[库存程序](examples/inventory/movement/parse.eidos)用 `[id, item, quantity]` 表达了每行必须包含三个字段的规则。编译器会检查长度并取出字段，业务代码只需要决定数量是否有效。我们已经在[语言指南](design/language.md#简洁的写法会产生哪些开销)中说明了这项设计原则。

这个仓库已经收录了[自举的 Eidos 编译器](compiler)、[原生运行时](runtime/native)、[标准库](stdlib)、[语言设计文档](design/language.md)和 [VS Code 扩展](editors/vscode/README.zh-CN.md)。

我们可以从 [Eidos 1.10.0 发布页](https://github.com/dlqw/Eidosc/releases/tag/eidosc-v1.10.0)下载适用于 Windows x64、Linux x64 或 Linux ARM64 的工具包。我们[启用工具包](docs/compiler.md#我们怎样使用独立工具包)后，就可以使用解释器。如果我们要运行标有 1.11.0 的示例，就需要用 LLVM 和 LLD 从当前仓库的源码[构建开发版编译器和运行时](docs/compiler.md#我们怎样用-eidos-重建编译器)。

我们在修改代码后可以再次运行 `eidosc check .`。[编译器](docs/compiler.md#如何检查执行能力和重复检查的开销)会跨进程复用上一次成功的检查结果。我们可以加上 `--cache-stats` 查看复用情况。

我们还可以运行 `eidosc build examples/inventory --offline --performance-report`。[报告](docs/compiler.md#我们怎样定位表达式的运行开销)会标出库存程序逐行汇总的位置，并且会说明编译器已经省去了存放所有行的临时数组。

我们可以用 `eidosc test . --changed` [重新运行受影响的测试](docs/compiler.md#我们怎样只运行受影响的测试)。编辑器还可以通过[常驻编译服务](docs/compiler.md#编辑器和构建工具怎样共用编译器进程)与测试和构建命令共用项目检查结果。

## 语言特性

- **[类型与副作用](design/language.md)**　函数的类型会标明它能执行哪些外部操作。比如，编译器会拒绝在纯函数中调用 `println`。
- **[编译期计算](docs/macros.md)**　`@eval` 会让编译器提前运行纯函数，并把结果嵌入程序。
- **[记录与数据验证](docs/records.md)**　我们可以在记录上写一次 `@derive(Binary, Json, Validate)`，然后用 `Binary.encode(item)` 编码数据，用 `validate(item)` 检查业务规则。
- **[整数类型](docs/arithmetic.md)**　Eidos 支持 1 到 65,535 位的有符号和无符号整数。如果整数的大小无法事先确定，你可以使用 `BigInt`。
- **[内存分配与向量化](docs/compiler.md)**　编译器会检查 `@noalloc` 函数是否分配堆内存，以及 `@requireSimd` 函数是否生成了向量指令。
- **[裸机编程](docs/freestanding.md)**　驱动可以通过 Eidos 接口访问设备寄存器并控制中断。[AArch64 示例](examples/freestanding/virt/main.eidos)已经在 QEMU 中通过串口输出了文本，整个程序没有链接 C 运行库。
- **[独立程序](docs/compiler.md#操作系统上的程序怎样独立链接)**　编译器已经支持通过 `--standalone` 为 Windows x64、Linux x86_64 和 Linux AArch64 构建[线程同步示例](examples/standalone.eidos)。生成的程序无须链接 C 运行库。

## 类型推导

同一个 `double` 函数可以将二叉树的叶子值或数组中的元素乘以 2。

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

编译器会为 `Tree` 自动派生 `map`，并推导出 `double` 的类型 `f(i32) -> f(i32) where Functor(f)`。这里的 `f` 既可以是 `Tree`，也可以是 `Array`。

## 使用 Eidos

我们[启用工具包](docs/compiler.md#我们怎样使用独立工具包)后，就可以运行 `eidosc learn` 进行交互练习。接下来，我们会用 `eidosc new hello --with-tests` 创建项目，再用 `eidosc test hello` 运行测试，最后用 `eidosc interpret hello` 执行示例程序。如果我们已经有了源文件，就可以用 [`eidosc init` 初始化已有目录](docs/projects.md#如何初始化已有目录)。

你可以在 [Playground](https://rdququ.top/Eidosc/playground.html) 中直接运行代码。[编译器指南](docs/compiler.md)和[项目指南](docs/projects.md)介绍了如何在本地编译程序和管理依赖。

## 示例项目

<p align="center">
  <a href="docs/showcase/ion-relay.gif"><picture>
    <source media="(prefers-reduced-motion: reduce)" srcset="docs/showcase/ion-relay.svg">
    <img src="docs/showcase/ion-relay.gif" width="43%" alt="终端正在回放《Ion Relay》的第一关。"></picture></a>
  <a href="docs/showcase/triangle.png"><img src="docs/showcase/triangle.png" width="32.4%" alt="Direct3D 11 绘制了一个三色渐变的三角形。"></a>
  <a href="docs/showcase/cornell-light.png"><img src="docs/showcase/cornell-light.png" width="21%" alt="Cornell Box 里的两只白色长方体在地面上投下了柔和的阴影。"></a>
</p>

- [Ion Relay](docs/game-tui.md) 用 Eidos 实现了终端坦克大战。
- [Direct3D 11 示例](examples/triangle/README.md)调用了 Win32 和 DXGI，在窗口中绘制了一个彩色三角形。
- [软光栅渲染器](examples/cornell/README.md)完全用 Eidos 编写，在 CPU 上渲染了 Cornell Box。

[版本记录](changelogs/1.10.0.md) · [报告问题](https://github.com/dlqw/Eidosc/issues) · [MIT 许可证](LICENSE)
