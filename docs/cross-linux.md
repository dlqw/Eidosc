# 如何在 Windows 上为 Linux 编译程序

我们可以用 Windows 版的 Eidos 工具包为 Linux 的 x86-64 和 AArch64 两种架构生成可执行文件。下面的[读数示例](../examples/readings.eidos)只用到了工具包附带的运行时，因此我们可以直接把生成的单个文件复制到对应的 Linux 系统上。

## 我们怎样选择目标架构

我们将用 `eidosc build` 生成程序，再把它复制到目标系统上运行。因为 `eidosc run` 会在编译器所在的系统上启动程序，所以它只适用于本机目标。即使我们用 `--runtime-object` 指定了 Linux 的运行时对象，1.11.0 开发版也会在编译前拒绝跨平台运行。

我们先按照[编译器指南](compiler.md)在 PowerShell 中启用工具包，再切换到含有 `examples/readings.eidos` 的项目根目录。如果我们单独下载了示例，就需要把命令中的输入路径换成文件的实际位置。编译器将会从命令搜索路径中调用 LLVM 的 `opt`、`llc` 和 `ld.lld`。

```powershell
New-Item -ItemType Directory -Force -Path target | Out-Null
eidosc build examples/readings.eidos --standalone --offline --target x86_64-unknown-linux-gnu -o target/readings-x86_64
eidosc build examples/readings.eidos --standalone --offline --target aarch64-unknown-linux-gnu -o target/readings-aarch64
```

`--target` 会指定运行程序的系统和处理器架构。`--standalone` 会让编译器链接工具包中与目标匹配的运行时。如果程序还引用了外部函数，我们就需要为所选的 Linux 目标提供相应的实现。

## 我们怎样检查并运行程序

我们可以在复制文件之前用 `llvm-readobj` 查看两个文件的架构和动态库依赖。

```powershell
llvm-readobj --file-headers --needed-libs target/readings-x86_64 target/readings-aarch64
```

第一个文件的 `Machine` 字段会显示 `EM_X86_64`，第二个文件会显示 `EM_AARCH64`。这个示例在两个目标上的 `NeededLibraries` 列表都会为空。

我们可以把 `target/readings-aarch64` 复制到 AArch64 Linux 系统上，然后在文件所在目录中赋予执行权限并运行程序。在 x86-64 Linux 系统上，我们需要把两条命令中的文件名换成 `readings-x86_64`。两个程序都会输出相同的结果。

```sh
chmod +x readings-aarch64
./readings-aarch64
```

```text
(42, [3, 7], [42, 43, 44])
```

## 我们怎样单独生成静态库

如果我们要通过其他构建工具链接程序，就可以用 `--emit lib` 生成静态库。这个示例还会用到 `llvm-objcopy` 和 `llvm-ar`。因为下面的命令显式指定了 `--entry main`，所以编译器会把程序的目标文件和运行时的目标文件一起打包。

```powershell
eidosc build examples/readings.eidos --target aarch64-unknown-linux-gnu --emit lib --entry main --offline -o target/readings.a
llvm-ar t target/readings.a
```

`llvm-ar` 会列出 `module.o` 和 `runtime.o`。如果我们需要供其他程序调用的库，就可以省略 `--entry main`，并且按照[编译器指南](compiler.md)声明需要导出的函数。
