# 如何查找和校验数组元素

我们接下来会先运行[数组示例](../examples/arrays.eidos)，再检查重复值的范围和校验失败时的返回值。

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler interpret examples/arrays.eidos
& $compiler run examples/arrays.eidos
```

这两条运行命令都会输出相同的结果。

```console
((1, 3), Some(4), Some(7), Err(-2), Ok([1, 2, 2, 4, 7]))
```

## 如何确定重复值的范围

数组 `[1, 2, 2, 4, 7]` 已经按升序排列了。因为两个 `2` 连续出现，所以我们可以用两次二分查找确定它们占据的区间。

```text
first := Array.partitionPoint(x => x < 2, values);
past := Array.partitionPoint(x => x <= 2, values);
```

[二分查找函数](../stdlib/array.eidos)会返回第一个不满足谓词的下标。第一次查找会返回 `1`，第二次会返回 `3`。因此，这两个值占据了下标 `1` 和 `2`。如果所有元素都符合条件，函数就会返回 `Array.size(values)`。对于空数组，函数会返回 `0`。

这个函数要求谓词没有外部效果，并且要求所有满足谓词的元素都排在不满足谓词的元素之前。如果输入没有满足这个条件，二分查找就无法保证找到第一个不满足谓词的元素。对于没有排序的输入，我们可以使用 `Array.find`。它会从左到右访问元素，并且会在第一次匹配时返回 `Some`。如果没有匹配项，它会返回 `None`。

`Array.size` 返回的长度和 `Array.get` 接收的下标都采用了 `usize`。示例中的 `Array.get(values, past)` 会返回 `Some(4)`。当下标大于或等于长度时，读取操作会返回 `None`。已有的 `get` 函数会继续接收 `i32` 下标。

## 遇到第一个错误后会发生什么

[示例中的校验函数](../examples/arrays.eidos)会把负数作为错误返回给调用方。对于 `[1, -2, -3]`，`Array.tryMap` 会先处理 `1`，再返回 `Err(-2)`。程序不会调用校验函数处理 `-3`，并且会释放已经构造的部分结果。如果全部校验都成功了，函数就会按输入顺序把每个成功值放进输出数组。

至于只需要一个汇总结果的程序，我们可以用 `Array.tryFold(step, initial, xs)`。函数会把当前状态和下一个元素依次传给 `step`，并且会用每次成功返回的值更新状态。如果回调返回了错误，折叠就会立即返回同一个错误。如果数组为空，折叠就会直接返回 `Ok(initial)`。

[带日志的示例](../tests/fixtures/array_effects.eidos)已经把 `0` 作为终止条件。输入数组为 `[1, 2, 0, 9]`，初始状态为 `10`。折叠会依次记录 `1`、`2` 和 `0`，然后返回 `Err(13)`。因为回调可能记录日志，所以即使输入恰好为空，类型检查器也会保留调用的 `IO` 效果。

## 程序怎样更新一个元素

如果程序已经算出了新值，我们可以使用 `Array.replace(xs, index, value)`。如果新值依赖原来的元素，我们可以使用 [`Array.modify(edit, index, xs)`](../stdlib/array.eidos)。这两个函数都会接收 `usize` 下标，并且会返回 `Option(Array(a))`。

| 输入条件 | `Array.replace` 会怎样处理新值 | `Array.modify` 会怎样调用回调 |
| --- | --- | --- |
| 下标小于长度 | 函数会把新值写入结果数组，并且会返回 `Some`。 | 函数会把原来的元素传给回调一次，然后会用回调的返回值更新数组并返回 `Some`。 |
| 下标大于或等于长度 | 因为调用前程序已经对所有实参求了值，所以即使函数返回了 `None`，计算新值时产生的效果也已经发生了。 | 函数会直接返回 `None`，并且不会调用回调。类型检查器仍然会保留回调可能产生的效果。 |

我们接下来会运行[按天更新读数的示例](../examples/updates.eidos)。程序会先向第二天的记录追加读数，然后会尝试更新尚未记录的第三天。最后，两个并行任务会分别更新原数组中的一天。

```powershell
& $compiler run examples/updates.eidos
```

回调只会输出一次 `42`。最后一项会显示两个任务共享的原始记录。

```text
42
(Some([[10], [20, 42]]), None, Some([[41], [20]]), Some([[10], [20, 7]]), [[10], [20]])
```

至于原生程序的内存使用，[编译器](../src/ir/ownership/overwrite.rs)会检查读取之后的每条执行路径。如果后续操作只会释放数组或覆盖同一下标，并且当前线程独占数组，那么[读取操作](../src/llvm/access.rs)就可以将元素的所有权交给回调。如果其他代码仍然持有这个数组，那么[更新操作](../src/llvm/update.rs)会为结果分配独立的存储空间。其他代码仍然会读到原来的值。
