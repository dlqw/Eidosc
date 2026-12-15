# 如何在其他平台上构建 Linux 程序

[构建脚本](../build.rs)会在编译 `eidosc` 时预编译本机所需的运行时，并且会为 `EIDOS_RUNTIME_TARGETS` 中列出的每个额外目标生成一份目标文件。编译器会按完整的目标三元组选择运行时。

## 构建编译器

我们接下来会在安装了相应 Rust 目标标准库的环境中，先构建支持两个 Linux 目标的编译器，再打包一个带有入口函数的静态库。以下命令会使用 PowerShell。

```powershell
$env:EIDOS_RUNTIME_TARGETS = "x86_64-unknown-linux-musl,aarch64-unknown-linux-musl"
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler emit examples/simd.eidos --target aarch64-unknown-linux-musl --emit lib --entry main -o target/simd.a
zig cc -target aarch64-linux-musl -static target/simd.a -o target/simd -lm -pthread
```

如果额外目标的标准库被单独安装了，开发者可以在构建前把 `EIDOS_RUNTIME_SYSROOT` 设置为包含 `lib/rustlib` 的目录。这个目录只会影响额外目标。它的标准库版本必须与构建时使用的 Rust 编译器匹配。

[编译器](../src/llvm/build.rs)会把静态库所需的运行时一并打包。开发者也可以通过 `EIDOS_FORMAT_OBJECT` 指定外部运行时目标文件。该设置会优先于内置版本生效，所以开发者需要确保文件与本次构建的目标一致。单独输出 `--emit obj` 时，编译器只会生成程序的目标文件。使用 `--emit lib` 或 `--emit obj` 而没有显式指定 `--entry` 时，编译器会保留库的导出方式。

## 运行跨平台测试

[验证脚本](../tests/cross_linux.py)会使用 Python 3、Clang、`llvm-ar`、`llvm-objdump` 和 Zig。Docker 需要能运行两种架构的 Linux 可执行文件，并且本地已经有了包含 `sh` 和 `cmp` 的镜像。脚本默认会使用 `rust:1.83-bookworm`，也可以通过 `--image` 指定其他本地镜像。容器会关闭网络访问，并且只会以只读方式挂载测试产物。文件读写测试会使用容器内的临时目录。

```powershell
python tests/cross_linux.py $compiler
```

两个目标都已经在 Windows x86_64 主机上的 Linux 容器内通过了四十三个用例。[容器用例](../tests/fixtures/containers.eidos)已经检查了映射删除后的旧版本、集合去重和队列的出队顺序。[跨平台测试](../tests/cross_linux.py)已经用 Python 的 JSON 库独立构造了[递归记录示例](../examples/serialization.eidos)的预期结果，并且核对了访问器返回的字段和序列化后的文本。测试已经验证了[嵌套量化回调](../tests/fixtures/ranked_effects.eidos)在效果约束不同的调用入口之间传递时的输出和日志顺序。新增的测试已经核对了[解析组合子](../examples/parsers.eidos)、[跨模块递归比较](../tests/fixtures/open_recursion.eidos)和[深链表遍历的栈帧](../tests/fixtures/stack_usage.c)。测试已经核对了[嵌套数组的并行更新](../examples/updates.eidos)、[函数字段的派生](../examples/derived_functions.eidos)、[含有量化字段的泛型记录](../tests/fixtures/open_fields.eidos)、[并行任务返回的闭包](../tests/fixtures/republish.eidos)、[多效果行的部分应用](../tests/fixtures/effect_union.eidos)、[数组查找](../examples/arrays.eidos)、[提前退出时的日志](../tests/fixtures/array_effects.eidos)、[递归值中的函数](../tests/fixtures/nested_functions.eidos)和[高阶类型的比较](../tests/fixtures/nested_constructors.eidos)。测试还覆盖了[参数随递归层次变化的类型](../tests/fixtures/nested_types.eidos)、[含量化字段的元组](../tests/fixtures/quantified_tuple.eidos)、[多态返回值](../tests/fixtures/quantified_results.eidos)、[协议方法的约束](../examples/constraints.eidos)和[共享数组的读取](../tests/fixtures/shared_read.eidos)。测试已经核对了[区间折叠](../examples/ranges.eidos)的边界和[共享树](../tests/fixtures/shared_tree.eidos)在两个线程返回不同构造器时的内容。测试已经核对了[定长二进制读取](../tests/fixtures/bytes.eidos)和[分块复制](../tests/fixtures/stream.eidos)生成的文件与原文件的每个字节。测试也已经验证了[高阶回调与提前返回](../tests/fixtures/higher_order.eidos)、[跨协议的动态分派](../examples/dictionaries.eidos)、[文本的切片与转换](../examples/text.eidos)、[链表的映射与折叠](../examples/collections.eidos)、[分阶段宏](../examples/staged.eidos)、[反射接口的名称解析](../examples/reflection.eidos)和[深层分支树的比较与显示](../tests/fixtures/deep_compare.eidos)。测试已经覆盖了并行计算、向量输出、两组 C 布局测试、[外部回调的登记和注销](callbacks.md)、浮点舍入、动态分派、[嵌套量化和共享回调](../examples/nested_calls.eidos)、图的不可变更新和 Unicode 文件读写。文件测试会同时核对显示文本与原始字节。因为 AArch64 程序使用了指令模拟，所以这次运行只能说明这些用例的功能结果，无法给出 AArch64 真机上的性能结论。
