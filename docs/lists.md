# Eidos 程序怎样处理链表

[链表标准库](../stdlib/list.eidos)已经用 Eidos 实现了链表与数组之间的转换、反转、查找和左折叠。[函子实例](../src/prelude.eidos)还为链表实现了 `map`。这些函数都可以在普通程序和编译期的纯计算中使用。

## 程序怎样查找第一个符合条件的元素

我们接下来会先运行[集合示例](../examples/collections.eidos)，再查看其中的回调执行顺序。

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler interpret examples/collections.eidos
& $compiler run examples/collections.eidos
```

这两条命令都会输出同一个结果。

```console
([2, 4, 6, 8], Some(6), 20, [4, 3, 2, 1])
```

示例先把数组转换成了链表，然后用 `map` 将每个整数乘以二。因为 `List.find` 会在第一个符合条件的元素处停止，所以程序找到 `6` 后就不会再对 `8` 调用谓词。随后，`List.foldLeft` 会从零开始累加全部四个整数。

| 函数 | 程序将会怎样处理元素 |
| --- | --- |
| `List.fromArray(xs)` | 程序会把数组中的元素按原顺序放进链表。 |
| `List.toArray(xs)` | 程序会按链表的顺序向数组末尾追加元素。 |
| `List.reverse(xs)` | 程序会返回元素顺序相反的链表。如果调用方还持有原链表，运行时会保留原来的值。 |
| `map(f, xs)` | 程序会从表头开始调用纯函数 `f`，并且返回顺序不变的映射结果。 |
| `List.mapReverse(f, xs)` | 程序会从表头开始调用 `f`，并且按相反顺序返回结果。函数签名会保留回调的效果。 |
| `List.foldLeft(f, initial, xs)` | 程序会把当前累积值和当前元素依次传给 `f`。如果链表为空，程序会返回初始值。 |
| `List.find(p, xs)` | 程序会返回第一个满足 `p` 的元素。若没有元素满足条件，程序会返回 `None`。 |

## 回调的执行顺序如何影响结果

下面的程序会先输出 `1` 和 `2`，接下来输出 `1`、`2` 和 `3`。最后，程序会输出 `(Some(2), [3, 2, 1])`。

```eidos
main :: () {
    xs := List.fromArray([1, 2, 3]);
    first := List.find(x => trace(x) == 2, xs);
    ys := List.mapReverse(trace, xs);
    (first, List.toArray(ys))
}
```

因为 `trace` 会执行输入输出操作，所以包含这两个调用的函数会带有 `IO` 效果。普通的 `map` 要求纯回调。如果程序需要按输入顺序保存带有效果的映射结果，可以调用 `List.reverse(List.mapReverse(f, xs))`。

## 编译器怎样控制栈和堆的使用

[链表实现](../stdlib/list.eidos)已经为递归遍历函数标注了 `@tailrec`。编译器会验证循环中的递归调用能否直接返回结果。至于映射，程序会把每次回调的结果放在累积链表的表头，随后再把这份链表反转一次。因为用户回调可能执行任意计算，所以[所有权分析器](../src/ir/ownership.rs)不会跨越未知调用保留待复用的节点。反转期间，独占的节点可以被原地复用。

[原生测试](../tests/direct_llvm.rs)已经核对了包含一百万个整数的链表在映射和查找过程中的分配与释放次数。测试中的原始链表和映射结果各分配了一百万个非空节点。因为空构造器 `Nil` 使用了静态存储，所以它没有增加堆分配次数。这项计数针对该测试的回调和数据，其他回调本身也可能分配内存。
