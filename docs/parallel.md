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
