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
python tests/cross_linux.py $compiler --out target/cross-linux
```

两个目标都已经在 Windows x86_64 主机上的 Linux 容器内通过了六十八个用例。[容器用例](../tests/fixtures/containers.eidos)已经检查了映射删除后的旧版本、集合去重和队列的出队顺序。[跨平台测试](../tests/cross_linux.py)已经用 Python 的 JSON 库独立构造了[递归记录示例](../examples/serialization.eidos)的预期结果，并且核对了访问器返回的字段和序列化后的文本。测试已经验证了[嵌套量化回调](../tests/fixtures/ranked_effects.eidos)在效果约束不同的调用入口之间传递时的输出和日志顺序。新增的测试已经核对了[解析组合子](../examples/parsers.eidos)、[跨模块递归比较](../tests/fixtures/open_recursion.eidos)和[深链表遍历的栈帧](../tests/fixtures/stack_usage.c)。测试已经核对了[嵌套数组的并行更新](../examples/updates.eidos)、[函数字段的派生](../examples/derived_functions.eidos)、[含有量化字段的泛型记录](../tests/fixtures/open_fields.eidos)、[并行任务返回的闭包](../tests/fixtures/republish.eidos)、[多效果行的部分应用](../tests/fixtures/effect_union.eidos)、[数组查找](../examples/arrays.eidos)、[提前退出时的日志](../tests/fixtures/array_effects.eidos)、[递归值中的函数](../tests/fixtures/nested_functions.eidos)和[高阶类型的比较](../tests/fixtures/nested_constructors.eidos)。测试还覆盖了[参数随递归层次变化的类型](../tests/fixtures/nested_types.eidos)、[含量化字段的元组](../tests/fixtures/quantified_tuple.eidos)、[多态返回值](../tests/fixtures/quantified_results.eidos)、[协议方法的约束](../examples/constraints.eidos)和[共享数组的读取](../tests/fixtures/shared_read.eidos)。测试已经核对了[区间折叠](../examples/ranges.eidos)的边界和[共享树](../tests/fixtures/shared_tree.eidos)在两个线程返回不同构造器时的内容。测试已经核对了[定长二进制读取](../tests/fixtures/bytes.eidos)和[分块复制](../tests/fixtures/stream.eidos)生成的文件与原文件的每个字节。测试也已经验证了[高阶回调与提前返回](../tests/fixtures/higher_order.eidos)、[跨协议的动态分派](../examples/dictionaries.eidos)、[文本的切片与转换](../examples/text.eidos)、[链表的映射与折叠](../examples/collections.eidos)、[分阶段宏](../examples/staged.eidos)、[反射接口的名称解析](../examples/reflection.eidos)和[深层分支树的比较与显示](../tests/fixtures/deep_compare.eidos)。测试已经覆盖了并行计算、向量输出、两组 C 布局测试、[外部回调的登记和注销](callbacks.md)、浮点舍入、动态分派、[嵌套量化和共享回调](../examples/nested_calls.eidos)、图的不可变更新和 Unicode 文件读写。文件测试会同时核对显示文本与原始字节。因为 AArch64 程序使用了指令模拟，所以这次运行只能说明这些用例的功能结果，无法给出 AArch64 真机上的性能结论。

## 标准库扩展怎样在 Linux 上验证

[跨平台测试](../tests/cross_linux.py)已经在两种架构上分别通过了 78 项测试。[混合整数记录](../tests/fixtures/integer_layout.eidos)已经核对了跨模块传递后的字段值。[最大位宽除法](../tests/fixtures/wide_division.eidos)已经验证了负数余数和商的取整方向。这 35 项新增测试已经覆盖了 65535 位整数、通用位宽、非整字节转换、运行时任意精度、十进制舍入、可选值、结果、序列、哈希容器、解析位置、日历和宿主系统接口。测试还覆盖了 [JSON 反序列化](../examples/json_decode.eidos)、[数值舍入](../tests/fixtures/json_numbers.eidos)、[正则表达式](../examples/regex.eidos)、[Unicode](../examples/unicode.eidos)、[网络回环](../examples/network.eidos)、[异步数据报](../examples/async_datagram.eidos)、[异步任务](../examples/async_tasks.eidos)、[取消竞争](../tests/fixtures/async_race.eidos)、[地区格式](../examples/locale.eidos)、[压缩和解压](../examples/compression.eidos)、[编码转换](../examples/encoding.eidos)、[地区时区](../examples/time_zones.eidos)、[百万节点映射](../tests/fixtures/forward_list.eidos)、[带有引用的元素](../tests/fixtures/forward_ownership.eidos)、[跨线程的共享尾部](../tests/fixtures/parallel_list.eidos)、[队列的提前返回](../tests/fixtures/pattern_borrow.eidos)和[不同位宽的链表映射](../tests/fixtures/mixed_list.eidos)。

本次测试已经使用了 Windows x86_64 主机、Rust 1.95.0、Zig 0.16.0 和本地的 `rust:1.83-bookworm` 镜像。我们会分别为 `x86_64-unknown-linux-musl` 和 `aarch64-unknown-linux-musl` 编译运行时，并且会在禁用网络的只读容器中运行静态链接的测试程序。AArch64 程序会通过模拟执行。因为模拟器会影响耗时，所以这些结果只能用来判断功能是否正确。

[宿主接口用例](../tests/fixtures/host_services.eidos)会在临时目录中创建和删除中文文件名的文件，并核对环境变量、时钟、随机种子、子进程退出码和文件句柄的作用域。Linux 运行时会通过 [fopen](https://man7.org/linux/man-pages/man3/fopen.3.html) 的 `e` 标记阻止子进程继承文件流。[权限用例](../tests/fixtures/host_permissions.eidos)会单独使用非特权用户，检查不可访问目录、不存在的路径以及不符合 UTF-8 编码的文件名。

至于内存和线程检查，我们接下来会先为 x86_64 Linux 的 GNU 目标准备运行时，再分别运行两套测试。开发者需要在本机安装相应目标的 Rust 标准库，并且需要使用已经包含 GCC 和检查工具的镜像。

```powershell
$env:EIDOS_RUNTIME_TARGETS = "x86_64-unknown-linux-gnu"
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
python tests/cross_linux.py $compiler --asan --out target/cross-linux
python tests/cross_linux.py $compiler --tsan --out target/cross-linux
```

[地址和泄漏检查](../tests/cross_linux.py)已经通过了 24 项测试，覆盖了日历、解析错误、哈希容器、宿主接口、文件复制、共享队列、混合位宽的链表和记录以及最大位宽的除法。检测工具会检查 Eidos 生成的 LLVM 代码，并且会报告进程退出时仍然可达范围之外的堆分配。预编译的 Rust 运行时本身没有被插入地址检查指令。线程检查已经通过了 10 项测试，其中包括从 24 位整数到 65 位整数的并行转换、异步网络通信、共享链表的并行映射、异步任务的数据传递和取消竞争。其他用例还覆盖了并行计算、共享数据、更新操作和回调。

线程测试会让编译器为每个用例生成静态库。因为部分程序在打印结果时还需要宽整数和浮点数的格式化函数，所以测试会使用编译器为这个程序选择的运行时依赖。测试程序本身仍然会接受线程检查。
