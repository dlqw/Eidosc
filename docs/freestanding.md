# 如何为没有操作系统的目标提供运行时服务

当目标为 `x86_64-unknown-none-elf` 或 `aarch64-none-elf` 时，[LLVM 后端](../src/llvm/host.rs)会自动使用[宿主接口](../runtime/eidos_host.h)。在有操作系统的主机上，我们也可以通过 `--freestanding` 或 `LlvmOptions::freestanding` 选择同一组接口。宿主可以使用 C 调用约定调用带有 `@export` 的公开函数。

## 如何检查链接结果

我们接下来会先编译[只使用整数的函数](../examples/freestanding/adjust.eidos)，再检查它是否引用了外部符号。以下命令会使用 Clang、LLVM 的目标文件工具和 LLD，并且会在项目根目录中运行。

```powershell
New-Item -ItemType Directory -Force target | Out-Null
cargo build --locked --release
$target = "aarch64-none-elf"
$compiler = ".\target\release\eidosc.exe"
& $compiler emit examples/freestanding/adjust.eidos --emit obj --target $target -o target/adjust.o
llvm-nm --undefined-only target/adjust.o
llvm-objdump -d target/adjust.o
ld.lld --no-undefined -e ed_adjust target/adjust.o -o target/adjust.elf
```

[自动化测试](../tests/freestanding.rs)已经在上述两个目标上检查了 `ed_adjust` 所在的目标文件。两个目标文件都没有未解析的符号。接下来我们会编译[需要动态存储的函数](../examples/freestanding/managed.eidos)，再把它与[单线程分配器](../examples/freestanding/arena.c)链接在一起。

```powershell
& $compiler emit examples/freestanding/managed.eidos --emit obj --target $target -o target/managed.o
llvm-nm --undefined-only target/managed.o
clang --target=$target -ffreestanding -fno-builtin -O2 -c examples/freestanding/arena.c -o target/arena.o
ld.lld --no-undefined -e ed_total target/managed.o target/arena.o -o target/managed.elf
llvm-nm --undefined-only target/managed.elf
```

这组命令会把普通函数设为链接入口，以便检查符号解析。生成的 ELF 文件没有板级启动代码。实际系统还需要为目标设备设置内存布局、栈和启动入口。我们已经在 Windows x86_64 主机上执行了[独立的 C 宿主测试](../tests/fixtures/host.c)，但是还没有在这两个无操作系统的目标设备上启动程序。

[分配器测试](../tests/fixtures/arena.c)会在主机上调用同一个示例分配器。测试会让相邻的存储块阻止原地扩容，并且会在扩容失败后逐字节检查旧数据。程序会重复执行 4,096 次分配和释放，随后会一次申请全部 64 KiB 的存储空间，以便检查分配器是否已经回收了全部存储。

## 宿主需要提供哪些服务

| 接口 | 调用约定 |
| --- | --- |
| `eidos_host_alloc` | 宿主会按字节数分配独占存储，并且会保证首地址至少按 16 字节对齐。如果分配失败，宿主会返回空指针。 |
| `eidos_host_realloc` | 宿主会保留新旧长度中较短的一段数据。如果调整失败，宿主会返回空指针，并且会保留原存储的有效性。 |
| `eidos_host_free` | 宿主会回收来自同一分配器的存储。 |
| `eidos_host_abort` | 当程序遇到无法恢复的错误时，运行时会调用这个函数。这个函数不能返回。 |
| `eidos_host_putchar` | 宿主会接收提升为 `int32_t` 的无符号字节，并且会返回输出状态。当前的打印操作会忽略这个返回值。 |

示例分配器会在 64 KiB 的静态缓冲区中寻找连续空间，并且会优先在原处调整长度。它只适用于单线程。跨线程使用时，宿主需要提供线程安全的分配器。

至于额外的运行时服务，编译器不会在这种模式下自动打包主机的格式化和文件运行时。使用文件、浮点格式化、压缩、地区格式、网络或部分文本操作的程序还会引用对应的 `eidos_rt_` 函数。宿主可以通过 `EIDOS_FORMAT_OBJECT` 指定与目标兼容的实现，也可以在链接时提供这些符号。不同的程序还可能需要目标平台的内存复制或数学函数。我们会使用 `llvm-nm --undefined-only` 检查每个目标文件的实际依赖。