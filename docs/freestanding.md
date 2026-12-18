# 如何为没有操作系统的目标提供运行时服务

如果程序将会运行在 Windows 或 Linux 上，并且需要编译器提供程序入口和系统服务，我们可以直接使用[独立链接模式](compiler.md#操作系统上的程序怎样独立链接)。本章将会介绍调用方自行提供这些服务的方式。

当目标为 `x86_64-unknown-none-elf` 或 `aarch64-none-elf` 时，[LLVM 后端](../src/llvm/host.rs)会自动使用[宿主接口](../runtime/eidos_host.h)。在有操作系统的主机上，我们也可以通过 `--freestanding` 或 `LlvmOptions::freestanding` 选择同一组接口。宿主可以使用 C 调用约定调用带有 `@export` 的公开函数。

## 系统编程接口的设计原则

Eidos 的系统编程目标是让开发者能够直接使用 Eidos 编写操作系统和驱动程序，并且逐步消除程序对 C 源码和 C 运行库的依赖。我们将按照下表划分各层的职责。

| 角色 | 这部分代码将承担的职责 |
| --- | --- |
| 编译器 | 编译器将检查类型、访问权限和目标架构，并且会为硬件操作选择机器指令。 |
| 标准库和设备驱动 | 模块将封装平台差异，在内部管理原生句柄、地址和资源的生命周期，并且会将需要调用方保证安全的操作限制在 `unsafe` 中。 |
| 应用程序 | 应用程序将通过有类型检查的 Eidos 接口表达操作和处理错误。应用程序无须声明系统符号或自行拼写汇编指令。 |

例如，[进程接口](system.md)已经隐藏了操作系统的函数名，而[串口驱动](../examples/freestanding/virt/main.eidos)已经将寄存器地址保留在模块内部。我们将分别验证模块的访问限制、生成的机器指令、最终程序的外部依赖和目标设备上的执行结果。

## 如何在没有 C 运行库的情况下启动程序

[AArch64 示例](../examples/freestanding/virt/main.eidos)会在 QEMU 的 `virt` 虚拟机上通过串口输出 `Eidos` 和换行符，随后处理器会等待中断。[启动汇编](../examples/freestanding/virt/start.S)会先设置栈指针，再调用 Eidos 导出的 `ed_boot`。[链接脚本](../examples/freestanding/virt/virt.ld)会为栈预留 16 KiB。因为入口函数已经通过了 `@noalloc` 检查，并且程序只会读写设备寄存器和操作处理器，所以这个示例不需要 C 源码、libc 或宿主分配器。

我们接下来会在仓库根目录中构建编译器，再使用 Clang 的汇编器和 LLD 生成 ELF 文件。最后，QEMU 会把虚拟串口的输出写入终端。

```powershell
cargo build --release --locked
$board = "examples/freestanding/virt"
$compiler = ".\target\release\eidosc.exe"
& $compiler emit "$board/main.eidos" --emit obj --target aarch64-none-elf -o target/boot.o
clang --target=aarch64-none-elf -c "$board/start.S" -o target/start.o
ld.lld --no-undefined -T "$board/virt.ld" target/start.o target/boot.o -o target/virt.elf
llvm-nm --undefined-only target/virt.elf
qemu-system-aarch64 -M virt -cpu cortex-a53 -display none -monitor none -serial stdio -nic none -kernel target/virt.elf
```

因为程序会在输出结束后继续等待，所以我们可以按下 `Ctrl+C` 结束模拟。如果我们将环境变量 `QEMU_SYSTEM_AARCH64` 设为模拟器的可执行文件路径，那么 `cargo test --locked --test freestanding` 还会自动启动虚拟机，核对串口输出并结束模拟。没有设置这个变量时，[测试](../tests/freestanding.rs)仍会检查目标文件、链接结果和机器指令。

## 两种架构怎样处理定时器中断

[定时器示例](../examples/freestanding/timer/schedule.eidos)会在一个虚拟处理器上使用两个独立的内核栈。[链接脚本](../examples/freestanding/timer/kernel.ld)已经为每个栈预留了 16 KiB。启动代码会设置栈底的检查值，并且会在中断入口保存寄存器。中断被屏蔽后，Eidos 函数 `switchFrame` 会交换两个栈的上下文地址。这个函数已经通过了 `@noalloc` 检查。

| 目标 | 启动和中断入口 | 栈和返回方式 |
| --- | --- | --- |
| [x86_64](../examples/freestanding/timer/x86_64.S) | QEMU 会按 Multiboot 协议加载映像。入口会启用长模式，并且会将定时器中断映射到向量 32。 | 入口会保存通用寄存器和 `FXSAVE64` 覆盖的浮点与向量状态。编译器已经为裸机函数禁用了栈指针下方的红区。处理程序会通过 `iretq` 返回。 |
| [AArch64](../examples/freestanding/timer/aarch64.S) | QEMU 会在 `virt` 机器上启动 EL1 内核。入口会安装异常向量表，并且会通过 GICv2 接收编号为 30 的定时器中断。 | 入口会保存通用寄存器、浮点与向量寄存器、返回地址和处理器状态。处理程序会通过 `eret` 返回。 |

我们接下来会在安装了 LLVM 工具和 QEMU 的环境中运行[自动化测试](../tests/freestanding.rs)。如果我们没有设置某个模拟器的路径，测试将会跳过对应的启动步骤，并且会继续检查编译与链接结果。

```powershell
$env:QEMU_SYSTEM_AARCH64 = (Get-Command qemu-system-aarch64).Source
$env:QEMU_SYSTEM_X86_64 = (Get-Command qemu-system-x86_64).Source
cargo test --locked --test freestanding
```

第一次中断会启动第二个任务，后两次中断会依次恢复第一个任务和第二个任务。示例会核对通用寄存器、部分向量寄存器、条件标志、栈指针和栈底的检查值。所有检查通过后，虚拟机会输出 `OK`。这个示例只会在指定的等待位置接收定时器中断，并且只支持单核。其他异常和多核调度没有经过这项测试。

## 应用程序怎样通过驱动访问设备

示例中的 `boot` 函数会调用 `Serial.putByte` 发送字节。只有 `Serial` 模块会使用 [QEMU 的设备地址表](https://github.com/qemu/qemu/blob/master/hw/arm/virt.c)中的串口地址。驱动会先读取发送队列的状态，等到队列有空位时再写入数据。至于中断控制，`Board` 模块会在启动时屏蔽普通中断，并且会在输出完成后等待处理器唤醒。这个示例没有安装中断处理程序。

[标准库接口](api.md#处理器与设备寄存器)会为下列操作记录 `IO` 效果。[LLVM 后端](../src/llvm/hardware.rs)会根据目标架构选择指令。驱动作者需要把中断操作和寄存器访问放在 `unsafe` 块中。解释器、Rust 源码后端和面向操作系统的 LLVM 目标都会拒绝这些受限操作。单独指定 `--freestanding` 只会改变宿主接口。

| 接口 | x86_64 目标会执行的操作 | AArch64 目标会执行的操作 |
| --- | --- | --- |
| `Cpu.spinHint()` | 处理器会执行 `pause`。 | 处理器会执行 `yield`。 |
| `Cpu.memoryBarrier()` | 处理器会执行 `mfence`。 | 处理器会执行 `dmb sy`。 |
| `Cpu.disableInterrupts()` 和 `Cpu.enableInterrupts()` | 处理器会通过 `cli` 和 `sti` 控制可屏蔽中断。 | 处理器会通过 `DAIFSet` 和 `DAIFClr` 修改 IRQ 屏蔽位。 |
| `Cpu.waitForInterrupt()` | 处理器会执行 `hlt`。 | 处理器会执行 `wfi`。 |
| `Mmio.readN(address)` 和 `Mmio.writeN(address, value)` | 编译器会生成指定位宽的易失读写指令。 | 编译器会生成指定位宽的易失读写指令。 |
| `IoPort.readN(port)` 和 `IoPort.writeN(port, value)` | 处理器会执行 `in` 或 `out`。 | 编译器会拒绝端口操作。 |

其中，`Mmio` 的位宽可以是 8、16、32 或 64，`IoPort` 的位宽可以是 8、16 或 32。调用方必须保证设备地址已经映射、地址已经按访问宽度自然对齐，并且设备允许相应的读写操作。因为易失访问不会自动提供原子性或设备所要求的内存顺序，所以驱动仍然需要按设备规范使用内存屏障。调用方在开启中断前还必须配置有效的异常向量和处理程序。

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

[自动化测试](../tests/freestanding.rs)已经在上述两个目标上检查了 `ed_adjust` 所在的目标文件。两个目标文件都没有未解析的符号。接下来我们会编译[需要动态存储的函数](../examples/freestanding/managed.eidos)，再把它与 [Eidos 编写的单线程分配器](../examples/freestanding/arena.eidos)链接在一起。

```powershell
& $compiler emit examples/freestanding/managed.eidos --emit obj --target $target -o target/managed.o
llvm-nm --undefined-only target/managed.o
& $compiler emit examples/freestanding/arena.eidos --emit obj --target $target -o target/arena.o
ld.lld --no-undefined -e ed_total target/managed.o target/arena.o -o target/managed.elf
llvm-nm --undefined-only target/managed.elf
```

这组命令会把普通函数设为链接入口，以便检查符号解析。生成的 ELF 文件没有板级启动代码。实际系统还需要为目标设备设置内存布局、栈和启动入口。我们已经在 Windows x86_64 主机上执行了[独立的 C 宿主测试](../tests/fixtures/host.c)，并且已经在 QEMU 中启动了上面的 AArch64 串口示例。我们还没有在实体设备上验证启动过程。

[分配器测试](../tests/fixtures/arena.c)会分别调用 Eidos 分配器和原有的 [C 参考实现](../examples/freestanding/arena.c)。测试会让相邻的存储块阻止原地扩容，并且会在扩容失败后逐字节检查旧数据。程序会重复执行 4,096 次分配和释放，随后会一次申请全部 64 KiB 的存储空间，以便检查分配器是否已经回收了全部存储。

## 驱动怎样声明和访问内存

独立模式下的 LLVM 后端已经支持两种私有地址声明。驱动可以用 `@storage(字节数, 对齐字节数)` 申请静态存储，也可以用 `@linkAddress(符号名)` 引用链接器或其他目标文件提供的地址。两种声明都需要使用 `() ->{IO} usize` 签名。因为链接符号只提供地址，所以驱动必须另行确认可用长度。链接脚本定义的栈顶或区域末尾通常指向可用范围之外，驱动不能直接解引用这些地址。

```eidos
Buffer :: module {
    @storage(64, 16)
    bytes :: () ->{IO} usize;

    pub first :: () ->{IO} Option(u32) {
        () => {
            memory := unsafe { Memory.region(bytes(), 64) }?;
            Memory.read32(memory, 0)
        },
    }
}
```

编译器会为同一条 `@storage` 声明保留一块零初始化的存储。字节数必须为正整数，对齐字节数必须是 2 的幂。启动代码或加载器必须在首次使用前将 `.bss` 段清零。上面的模块会将原始地址转换成带有长度的 [`Memory.Address`](api.md#裸机内存)，并且只向调用方公开读取结果。

因为 `Memory.region` 只能检查数值范围，所以调用方必须保证整个区域在所有引用的使用期间都有效，保证读取的内容已经初始化，并且防止并发访问产生数据竞争。模块会按字节偏移检查访问宽度和地址对齐。普通内存读写不会使用设备寄存器所需的易失访问语义。

## 宿主怎样用 Eidos 实现运行时服务

编译器会将带有 `@host` 的私有函数转换为[宿主接口](../runtime/eidos_host.h)要求的外部符号。每个函数都必须声明 `@noalloc`，以免分配器在执行过程中再次调用自身。分配器和调用方可以位于同一个编译单元，也可以分别编译后链接。

| 属性 | 函数签名 | 编译器会生成的符号 |
| --- | --- | --- |
| `@host(alloc)` | `usize ->{IO} usize` | `eidos_host_alloc` |
| `@host(realloc)` | `usize -> usize ->{IO} usize` | `eidos_host_realloc` |
| `@host(free)` | `usize ->{IO} ()` | `eidos_host_free` |
| `@host(abort)` | `() ->{IO} ()` | `eidos_host_abort` |
| `@host(putchar)` | `i32 ->{IO} i32` | `eidos_host_putchar` |

分配函数会用零表示空指针。重新分配函数会先接收旧地址，再接收新的字节数。如果终止函数返回，编译器生成的代码会执行陷阱指令。示例分配器使用了 64 KiB 的数据区和 8 KiB 的记录表。因为记录表没有同步机制，所以多个处理器、线程或中断处理程序不能同时使用这个分配器。

## 宿主需要提供哪些服务

| 接口 | 调用约定 |
| --- | --- |
| `eidos_host_alloc` | 宿主会按字节数分配独占存储，并且会保证首地址至少按 16 字节对齐。如果分配失败，宿主会返回空指针。 |
| `eidos_host_realloc` | 宿主会保留新旧长度中较短的一段数据。如果调整失败，宿主会返回空指针，并且会保留原存储的有效性。 |
| `eidos_host_free` | 宿主会回收来自同一分配器的存储。 |
| `eidos_host_abort` | 当程序遇到无法恢复的错误时，运行时会调用这个函数。这个函数不能返回。 |
| `eidos_host_putchar` | 宿主会接收提升为 `int32_t` 的无符号字节，并且会返回输出状态。当前的打印操作会忽略这个返回值。 |

分配器会以 16 字节为单位查找连续空间，并且会优先在原处调整长度。如果相邻空间已经被占用，分配器会先申请新空间，再复制内容。只有在复制成功后，分配器才会释放旧空间。

至于额外的运行时服务，编译器不会在这种模式下自动打包主机的格式化和文件运行时。使用文件、浮点格式化、压缩、地区格式、网络或部分文本操作的程序还会引用对应的 `eidos_rt_` 函数。宿主可以通过 `EIDOS_FORMAT_OBJECT` 指定与目标兼容的实现，也可以在链接时提供这些符号。不同的程序还可能需要目标平台的内存复制或数学函数。我们会使用 `llvm-nm --undefined-only` 检查每个目标文件的实际依赖。
