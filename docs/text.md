# Eidos 程序怎样处理 UTF-8 文本

[文本示例](../examples/text.eidos)会从两行数据中去掉首尾的空白字符，随后将两行合并成一段文字。我们接下来会先在解释器中执行示例，再运行独立后端生成的程序。

```powershell
cargo build --release --locked
$compiler = ".\target\release\eidosc.exe"
& $compiler interpret examples/text.eidos
& $compiler run examples/text.eidos
```

两个程序都会输出相同的结果。

```text
("海 风 / 🌱 雨", Some("海"), 9, 18, true)
```

## 程序怎样确定切片的位置

因为 UTF-8 会用不同数量的字节表示不同的 Unicode 标量值，所以示例中的 9 个标量值占用了 18 个字节。程序可以用 `Text.byteLength(s)` 读取字节数，也可以用 `Text.scalarCount(s)` 统计标量值。一个字母和随后的组合附加符号可能会共同显示成一个字形，但是程序仍会统计到两个标量值。

`Text.slice(s, start, end)` 会保留从起始字节到结束位置之前的内容。两个位置的类型都是 `usize`。因为汉字“海”占用了前三个字节，所以示例中的 `Text.slice(names, 0, 3)` 会返回 `Some("海")`。如果程序把结束位置改成 2，函数就会返回 `None`。起始位置超过结束位置、结束位置越界或者任一位置落在多字节编码内部时，函数也会返回 `None`。相同的合法位置会得到 `Some("")`。

## 程序怎样查找和组合文本

| 调用方式 | 函数将会怎样处理输入 |
| --- | --- |
| `Text.isEmpty(s)` | 函数会检查字节数是否为零。 |
| `Text.startsWith(p, s)`、`Text.endsWith(p, s)`、`Text.contains(p, s)` | 函数会按照原始的 UTF-8 内容匹配前缀、后缀或子串。空模式总会匹配成功。 |
| `Text.trim(s)` | 函数会删除两端的 Unicode 空白字符，并且会保留中间的空白字符。 |
| `Text.lines(s)` | 函数会按换行符或回车加换行符分行。末尾的换行符不会额外产生一行。空文本会得到空数组。 |
| `Text.split(p, s)` | 函数会从左到右匹配互不重叠的分隔符，并且会保留空字段。空分隔符会在每个标量值的边界处拆分文本，因此两端都会出现空字段。 |
| `Text.join(sep, parts)`、`Text.concat(parts)` | 前一个函数会在相邻的两段文本之间插入分隔符，后一个函数会直接拼接。空数组会得到空文本。 |
| `Text.replace(p, replacement, s)` | [标准库](../stdlib/text.eidos)会先按模式拆分输入，再用替换文本拼接各段。 |

## 程序怎样转换字节数组

`Text.bytes(s)` 会返回 `Array(u8)`。数组会保留文本中间的零字节。`Text.fromBytes(xs)` 会检查整个数组，并且会在遇到无效的 UTF-8 序列时返回 `None`。

[原生后端](../src/llvm/text/operations.rs)会在转换时转移同一块存储空间的所有权。因为[数组更新操作](../src/llvm/update.rs)会在修改共享数组或静态数组之前复制数据，所以程序追加字节后仍然可以读取原来的文本。[分配计数测试](../tests/direct_llvm.rs)已经验证了静态文本、类型名称和已有文本的字节往返转换都不会申请堆内存。

[编译期求值器](../src/eval/text.rs)也能执行这些纯函数。因为拼接时分隔符可能会出现多次，所以求值器会在申请结果缓冲区之前把所有分隔符的长度计入预算。如果总开销超过了编译期的求值预算，编译器就会报告 `E503`。
