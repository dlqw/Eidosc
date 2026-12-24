# 如何并行执行两项纯计算

[示例程序](../examples/parallel.eidos)会分别求出数组的元素总和以及每个元素加一之后的总和。两个回调都会读取同一个数组。调用方随后还会读取原数组的首项。

```eidos
sum :: Array(i32) -> i32 {
    (xs) => fold(fn(a, b) { a + b }, 0, xs),
}

main :: () {
    xs := range(0, 10000);
    (total, shifted) := Parallel.join(fn() { sum(xs) }, fn() { sum(xs.map(x => x + 1)) });
    (total, shifted, get(xs, 0))
}
```

我们接下来会在仓库根目录构建编译器，再分别使用解释器和原生程序核对结果。

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler interpret examples/parallel.eidos
& $compiler run examples/parallel.eidos
```

两次运行都会输出 `(49995000, 50005000, Some(0))`。

## 程序会按什么顺序执行

[标准库接口](../src/builtins.txt)已经把 `Parallel.join` 的签名定义为 `(() -> a) -> (() -> b) -> (a, b)`。程序会按从左到右的顺序求出两个函数值。随后，运行时会尝试让工作线程调用左侧的函数，并且让调用线程执行右侧的函数。调用方会等到两项计算都结束之后再取得结果。元组中的位置将由实参顺序决定。

因为两个函数的执行顺序可能发生变化，所以类型检查器会拒绝带有可观察效果的回调。例如，回调直接调用 `trace` 时，编译器会报告 `E304`。[作用域检查器](../src/check/regions.rs)也会阻止普通闭包捕获数组构建器和文件句柄。至于编译期求值，[解释器](../src/eval/parallel.rs)会依次执行两个回调，并且会从同一份求值预算中扣除它们的开销。

[原生调度代码](../src/llvm/parallel_budget.ll)会根据系统报告的处理器数量限制同时借出的工作线程名额。运行时会用原子比较交换操作申请名额。只有申请成功的线程才会增加计数，启动失败后运行时会立即归还这一名额。因为嵌套调用可能已经占用了所有名额，所以运行时在名额用尽或者线程创建失败时会在当前线程依次执行两个回调。Windows 实现会在等待完成后关闭线程句柄。[POSIX 实现](../src/llvm/parallel_posix.ll)会调用 `pthread_join` 回收工作线程。

## 共享对象会怎样被释放

| 对象的状态 | 独立后端生成的操作 |
| --- | --- |
| 程序没有使用并行入口。 | [本地计数代码](../src/llvm/rc_local.ll)会使用普通的整数读写。 |
| 程序即将创建工作线程。 | [发布代码](../src/llvm/rc_parallel.ll)会从左侧闭包的环境开始，沿着托管字段逐个访问对象，并且会设置每个动态对象计数的最高位。同一对象只会入队一次。 |
| 两个线程正在读取共享对象。 | 运行时会用原子操作增加和减少共享对象的引用计数。已经发布的对象会保留共享标记。数组操作需要改写共享数据时，运行时会分配独立的输出。 |
| 共享对象的最后一个引用已经被释放。 | [释放代码](../src/llvm/rc.ll)会把对象加入当前线程的工作队列，并且会迭代处理它的子对象。发布和释放会使用[同一份托管字段描述](../src/llvm/memory.rs)。 |

## 如何验证并发行为

[测试程序](../tests/fixtures/parallel.eidos)会让两个任务调用同一个闭包。闭包捕获的数组会两次引用同一条链表。首轮会构造一百万个节点，随后还会运行六十四轮较短的用例。[计数程序](../tests/fixtures/parallel.c)会核对每轮的结果与分配释放次数，并且会确认其他线程确实执行过分配。

[嵌套并行程序](../tests/fixtures/nested.eidos)会在六层递归中创建 63 个并行调用。每个叶节点都会映射同一个数组。父任务随后会读取两个子任务返回的数组，并且调用方会再次读取原数组。

[测试程序](../tests/direct_llvm.rs)会把处理器数量固定为两个，并且会在操作系统的线程创建接口处注入失败。每轮测试都会分别让全部创建请求失败、让偶数次创建请求失败和正常创建线程。成功的请求都会启动真实的工作线程。[计数程序](../tests/fixtures/nested.c)会核对并发上限、已完成的等待次数、尚未归还的名额、返回结果和内存的分配释放次数。因为失败发生在发布捕获值之后，所以测试也会检查已经发布的对象能否在本地执行路径上正常释放。

[闭包共享测试](../tests/fixtures/republish.eidos)会先让两个任务分别返回一个动态协议值和一个捕获了该值的闭包。随后，调用方会把两个闭包放进同一个数组，并且会把这个数组交给下一轮的两个任务。因为数组中的两个位置还会引用同一个闭包，所以[随机测试](../tests/generated/ownership.rs)会用独立的数组模型检查重复读取、下标越界和追加元素后的结果。测试结束前，调用方还会再次读取原数组并且调用两个闭包。

我们接下来会在具有 Clang 和相应 ThreadSanitizer 运行时的 Linux 环境中执行以下测试。

```sh
cargo test --locked --features tsan-tests --test direct_llvm -- published_closures nested_joins
cargo run --locked --bin eidosc -- run examples/parallel.eidos --sanitize thread
```

编译器会为生成的 LLVM 函数添加 `sanitize_thread` 属性。因为预编译的运行时目标文件已经单独生成，所以这一步不会为其中的文件读写和文本格式化代码添加检查。使用者需要分开运行线程检查和[地址检查](control-flow.md)。这些测试仍然不能证明所有线程交错下的内存安全。

如果开发机已经安装了 Clang、Python 和 Docker，并且本地已有 `rust:1.83-bookworm` 镜像，那么我们也可以通过[跨平台测试脚本](../tests/cross_linux.py)在 x86_64 Linux 容器中运行线程检查。脚本会在容器中使用镜像自带的 ThreadSanitizer 运行时链接程序，并且会同时核对五个程序的输出和退出状态。[外部回调测试](../tests/fixtures/callbacks.c)还会为参与调用的 C 程序启用线程检查。

```powershell
python tests/cross_linux.py target/debug/eidosc.exe --tsan
```

## 如何在任务之间传递数据

[异步示例](../examples/async_tasks.eidos)会先创建容量为一的通道，再在工作线程中发送两个字节数组。调用线程会依次接收这两个数组，并且会读取任务的返回值。因为通道只能容纳一个元素，所以工作线程可能需要等到调用线程取走第一个数组才能发送第二个数组。

`Async.withTask` 的第二个回调会在调用线程上执行。如果工作线程先完成，调用者就能多次读取结果。如果 `Async.cancel` 先把任务的状态从等待改成了取消，后续的 `Async.await` 就会返回 `Err(Async.Cancelled)`。只有第一次成功取消的调用才会返回 `true`。[竞争测试](../tests/fixtures/async_race.eidos)已经检查了这两种情况。

离开任务作用域时，运行时会清除已经保存的结果，并且会通知尚未结束的工作线程取消任务。调用线程会等待工作线程退出，然后才会返回。离开作用域后，保留下来的任务句柄只能观察到取消状态。因为运行时不会强行终止工作线程，所以工作线程必须在长时间的计算中检查 `Async.cancelled`，并且应当给网络操作设置超时。

| 调用者选择的等待方式 | 等待期间会发生什么 |
| --- | --- |
| `Async.NoWait` | 操作无法立即完成时，程序会返回 `WouldBlock`。 |
| `Async.Forever` | 程序会等待结果或关闭通知。调用者需要保证其他线程能够结束等待。 |
| `Async.ForMillis(ms)` | 程序会按照单调时钟计算等待时间，并且会在无法继续等待时返回 `Timeout`。 |
| `Async.UntilCancelled(token)` | 程序在每次尝试操作前都会检查取消状态。 |
| `Async.ForTask(token, ms)` | 程序会同时检查取消状态和等待时间。 |

独立程序会在检查任务或通道之前记录通知次数。等待方准备休眠时，系统会再次比较这个值。因此，在检查状态和休眠之间到达的通知也会被发现。因为取消令牌可能来自另一个任务，所以带有令牌的等待仍然会每隔至多一毫秒请求重新检查。系统调度和资源清理也会花费时间，所以等待时间无法保证整个函数的返回时刻。普通托管模式的 LLVM 后端仍然会在重试前请求休眠一毫秒。

### 程序怎样同步共享的数据

[同步示例](../examples/standalone.eidos)会让工作线程更新一个计数器和一段文本。调用方会在启动工作线程之前调用 `Async.observe`，工作线程会在更新完成后调用 `Async.notifyAll`。随后，调用方会通过 `Async.waitForChange` 等待通知次数发生变化。因为多个更新可能先后完成，所以调用方在收到通知后仍然需要再次检查业务条件。

| 接口 | 调用时会发生什么 |
| --- | --- |
| `Async.atomic` | 调用方会获得一个无符号的 64 位原子计数器。独立程序会使用顺序一致的原子操作。 |
| `Async.exchange`、`Async.fetchAdd` 和 `Async.compareExchange` | 这三个函数都会返回操作之前的值。加法会在溢出时回绕。比较交换只有在旧值等于预期值时才会写入。 |
| `Async.mutex` 和 `Async.modify` | 修改函数会在互斥锁保护下接收旧值，并且会返回新值和本次操作的结果。类型检查器会要求更新函数保持纯净。 |
| `Async.condition` | 条件变量会保存通知次数。等待函数会在计数变化时成功返回，超时后会返回 `Err(Async.Timeout)`。 |

[Windows 实现](../runtime/standalone/windows.rs)会通过 [WaitOnAddress](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-waitonaddress) 等待通知。[Linux 实现](../runtime/standalone/linux.rs)会通过内核的地址等待机制唤醒线程。两个平台都会在作用域结束时等待工作线程退出，然后才会回收资源。

[LLVM 后端](../src/llvm/parallel.rs)会在工作线程启动前把闭包引用的数据标记为线程共享。通道每次写入新值时也会先完成共享标记，再允许其他线程读取。解释器和 Rust 后端会使用互斥锁保护状态。因为异步任务可以互相等待，所以线程创建失败时 `Async.withTask` 会直接返回 `SpawnFailed`。`Parallel.join` 仍然可以在当前线程依次完成两项纯计算。

[作用域检查器](../src/check/regions.rs)会阻止工作线程捕获文件句柄、网络套接字和数组构建器。开发者可以在工作线程内打开资源，并且可以通过通道传递已经读出的数据。

## 服务怎样在等待网络时响应任务取消

程序可以把 `Async.withTask` 提供的令牌传给 [Net 模块](api.md)的 `withAcceptedServiceFor`、`serviceReadFor` 和 `serviceWriteAllFor`。每次调用都会使用以毫秒表示的等待预算。程序收到 `Net.Failed(Net.Cancelled, n)` 时，当前任务已经被取消了。程序收到 `Net.Failed(Net.Timeout, n)` 时，等待预算已经用完了。对于写入操作，`n` 会记录已经发送的字节数。调用方如果决定重试，就需要从尚未发送的部分继续。

因为网络操作会在分段等待之间检查令牌，所以系统调度仍然会影响实际返回时间。取消不会强行终止任意用户回调。开发者可以在[记事服务](../examples/notes/README.md)中查看怎样限制请求长度和读取时间。
