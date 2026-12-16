# 如何用解析组合子读取数组

[解析示例](../examples/parsers.eidos)将会读取若干组字符串。每一组的首项都必须是 `"a"`，随后的一项可以是 `"b"` 或 `"c"`。程序只会保留每一组的第二项。

我们接下来会先运行解释器，再运行 LLVM 后端生成的程序。

```powershell
& .\target\debug\eidosc.exe interpret examples/parsers.eidos
& .\target\debug\eidosc.exe run examples/parsers.eidos
```

两次运行都会输出相同的结果。

```console
(Some(["b", "c"]), None, Some(42), None)
```

## 解析器怎样记录读取位置

[标准库](../stdlib/parser.eidos)已经用 Eidos 函数实现了解析组合子。一个解析器的类型为 `Array(t) -> usize -> Option((a, usize))`。调用方会提供输入数组和第一个未读元素的下标。解析器成功时会返回解析结果和下一个未读元素的下标，失败时会返回 `None`。因为解析器只接受纯回调，所以程序回溯时不会重复执行输入输出操作。

| 函数 | 函数会怎样处理输入 |
| --- | --- |
| `Parser.satisfy(p)` | 解析器会在当前位置存在元素并且谓词成立时读取一个元素。 |
| `Parser.token(x)` | 解析器会读取一个与 `x` 相等的元素。元素类型必须满足 `Equatable` 约束。 |
| `Parser.run(p, xs, pos)` | 函数会从 `pos` 开始解析。起点越界、终点越界或终点小于起点时，函数会返回 `None`。 |
| `Parser.parseAll(p, xs)` | 函数会从下标零开始解析，并且只会在解析器读完整个数组时返回结果。 |
| `Parser.map(f, p)` | 函数会在解析成功时转换结果，并且会保留新的下标。 |
| `Parser.pair(p, q)` | 第二个解析器会从第一个解析器结束的位置继续读取。两次解析都成功时，函数会把两个结果组成元组。 |
| `Parser.bind(p, choose)` | 函数会把第一次解析的结果交给 `choose`，再用它返回的解析器处理剩余输入。 |
| `Parser.choice(p, q)` | 第一个解析器失败后，第二个解析器会从原下标开始读取。 |
| `Parser.many(p)` | 函数会收集连续匹配的结果。子解析器第一次失败时，函数会返回已经收集的数组和失败前的下标。 |

至于示例中的第二组输入 `["a"]`，两个分支都缺少第二项，所以 `many` 会在下标零处返回空数组。因为输入中还剩下一个未读元素，所以外层的 `parseAll` 会拒绝这组输入。后面的整数示例则会通过 `bind` 读取第一个正整数，并且要求第二个整数与它相等。

## 重复解析何时会停止

如果自定义解析器报告了成功，但是返回的下标没有增加，那么 `many` 会立即返回 `None`。这一检查会阻止解析器在同一位置无限重复。越过数组末尾的成功结果也会被拒绝。[原生测试](../tests/specialization.rs)已经验证了这些边界、空数组和十万个连续元素，并且核对了分配与释放次数。[语义测试](../tests/semantics.rs)还比较了编译期和运行时的解析结果。

## 解析器怎样报告错误位置

[带有错误位置的示例](../examples/parser_errors.eidos)会先解析两组有效输入，再解析以 `"a", "d"` 结尾的输入。我们可以用下面的命令查看结果。

```powershell
.\target\release\eidosc.exe run examples/parser_errors.eidos
```

```console
(Ok([("a", "b"), ("a", "c")]), Err(At(3, Expected("b or c"))))
```

因为解析器已经读过了第二组的 `"a"`，所以它会把错误定位到下标为 `3` 的 `"d"`。`Parser.At(i, reason)` 中的 `i` 会按输入数组的元素计数，并且从零开始。只有输入数组以字节为单位时，下标才表示字节偏移量。

[解析器模块](../stdlib/parser.eidos)已经为原来的九个组合子提供了以 `try` 开头的版本。它们会按原来的参数顺序接收 `Array(t) -> usize -> Result(Parser.Error, (a, usize))` 类型的解析器。`Parser.fromOption(message, p)` 可以接入已有的解析器。因为 `None` 没有记录失败位置，所以这个适配器只能在调用起点报告 `Expected(message)`。

| 组合子 | 解析器将怎样处理错误 |
| --- | --- |
| `tryToken` 和 `trySatisfy` | 解析器在末尾会报告 `EndOfInput`，遇到不匹配的元素时会报告 `UnexpectedToken`。 |
| `tryRun` 和 `tryParseAll` | 如果起点越界，解析器会报告 `InvalidPosition`。如果自定义解析器返回了早于起点或越过末尾的成功位置或错误位置，外层解析器会在起点报告 `InvalidCursor` 并保留原下标。完整解析还会在首个未消费的元素处报告 `TrailingInput`。 |
| `tryMap`、`tryPair` 和 `tryBind` | 组合子会保留失败位置和原因，并且会跳过失败之后的计算。 |
| `tryChoice` | 普通匹配失败后，右侧分支会从原来的位置重新开始。两侧都失败时，组合子会报告下标较大的错误。下标相同时，组合子会保留左侧的错误。 |
| `tryMany` | 如果本次匹配在起点失败，组合子会返回已经收集的元素。如果错误位置已经前移，组合子就会保留该错误。如果一次匹配成功后位置没有前移，组合子会报告 `NoProgress`。 |
| `label` | 标签只会替换当前起点的普通匹配错误。组合子会保留更深位置的错误。 |

`InvalidPosition`、`InvalidCursor` 和 `NoProgress` 都表示调用方或解析器违反了位置规则。选择、重复和标签组合子都会直接返回这些错误。[语义测试](../tests/semantics.rs)已经覆盖了回溯、相同位置的错误选择、无效下标和编译期求值。
