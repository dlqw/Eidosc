# 程序怎样保存和验证记录

一份订单的二进制格式可能完全正确，但是其中的商品数量可能为零。我们可以在同一份类型声明中写明数据格式和业务规则。程序会在读取时检查格式，并且会在调用 `validate` 时检查业务规则。

```eidos
@derive(Binary, Json, Validate, Updates)
Line :: union {
    Line(@nonEmpty @maxLength(12) sku: Text, @min(1) quantity: u16)
}

@derive(Binary, Json, Validate)
Order :: union {
    Order(@nonEmpty lines: Array(Line))
}

main :: () {
    item := Line("A", 2);
    order := Order([item, Line.withQuantity(item, 0)]);
    bytes := Binary.encode(order);
    saved: Result(Binary.Error, Order) = Binary.decode(bytes);
    problem := map(Validation.path, Result.error(validate(order)));
    (bytes, saved, problem, serialize(item))
}
```

程序会生成 `[2, 1, 65, 2, 0, 1, 65, 0, 0]`。第一个字节表示订单中有两行。每一行都会依次保存商品编号的字节数、编号的 UTF-8 字节和两个字节的数量。`saved` 的结果类型会告诉 `Binary.decode` 应该读取哪一种值。解码器会还原两行记录，包括数量为零的第二行。

`validate(order)` 会返回第一个违反规则的位置，所以 `problem` 的值为 `Some("lines[1].quantity")`。因为 `Line.withQuantity` 保留了原来的商品记录，所以 `serialize(item)` 仍然会返回 JSON 文本 `{"Line":{"sku":"A","quantity":2}}`。

## 程序怎样检查字段

```eidos
positive :: u64 -> bool { (x) => x > 0 }

@derive(Validate)
User :: union {
    User(@validate(positive) id: u64, @minLength(2) name: Text, @min(1) @max(120) age: u8)
}

main :: () {
    (validate(User(1, "林😀", 18)), validate(User(0, "Li", 18)))
}
```

第一次调用会返回 `Ok(())`。第二次调用会在字段 `id` 上返回 `Validation.Rejected`。自定义的判断函数会接收一个字段值并返回布尔值。这个函数必须是纯函数。

| 字段标注 | 验证器会检查哪些条件 |
| --- | --- |
| `@min(k)` 和 `@max(k)` | 验证器会检查可排序的值是否在指定范围内。上下边界都包含在范围内。 |
| `@nonEmpty` | 验证器会检查长度是否大于零。 |
| `@minLength(n)` 和 `@maxLength(n)` | 验证器会检查长度是否在包含上下边界的范围内。文本会按 Unicode 标量值计数。其他字段会使用 `Collections.size`。 |
| `@validate(predicate)` | 验证器会检查 `predicate(value)` 是否返回 `true`。 |

派生的验证器会按声明顺序检查字段。它会先检查当前字段上的规则，再检查嵌套的值。构造、更新和解码都不会自动触发验证。程序应当在需要保证数据有效时调用 `validate`。

`Validation.At(segments, reason)` 会保留路径和原因。`Validation.path` 会用字段名和从零开始的下标显示路径。未命名的字段会依次使用 `field0`、`field1` 等名称。映射条目的下标后面还会带有 `key` 或 `value`。因为下标取决于遍历顺序，所以哈希映射中的下标可能会改变。`None` 会通过验证。`Some`、`Ok` 和 `Err` 会检查各自携带的值。嵌套的自定义类型也需要实现 `Validate`。

## 程序怎样读取一条完整的消息

`@derive(Binary)` 会生成 `BinaryCodec` 的实现。我们也可以写成 `@derive(BinaryCodec)`。`Binary.encode(value)` 会写入一个值。`Binary.decode(bytes)` 会读取一个值，并且会在末尾还有多余字节时返回错误。

如果输入需要更严格的限制，我们可以使用 `Binary.decodeWithLimits(depth, items, bytes)`。解码器默认会允许 256 层嵌套，并且会把所有集合的条目总数限制在 16,777,216 以内。字节数组也会占用条目数。因为条目数不会限制文本字段的字节数或输入缓冲区的大小，所以需要控制内存的程序还应当限制输入本身的长度。

解码器会用 `Binary.At(offset, reason)` 返回从零开始的字节偏移和错误原因。程序可以据此区分输入截断、整数编码无效、标签未知、UTF-8 无效、数值不符合要求、末尾有多余数据以及超出嵌套或条目限制等情况。

## 程序怎样依次读取多个字段

我们接下来会把每次读取成功后返回的输入传给下一个读取函数。`readBinary` 也会为实现了 `BinaryCodec` 的类型返回后续输入。写入时，`writeBinary(out, value)` 会把值追加到已有的字节数组中。

```eidos
readPair :: Array(u8) -> Result(Binary.Error, (Text, u16)) {
    (bytes) => {
        (next, name) := Binary.readText(Binary.start(bytes))?;
        (end, n) := Binary.readFixed(next)?;
        match (Binary.done(end)) {
            (true) => Ok((name, n)),
            (false) => Err(Binary.At(Binary.offset(end), Binary.TrailingData)),
        }
    },
}

main :: () {
    n: u16 = 513;
    bytes := Binary.encode(("A", n));
    (readPair(bytes), readPair([1, 65, 1]))
}
```

第一次调用会读到 `("A", 513)`。第二次调用会返回 `Err(At(2, Truncated))`，因为整数从偏移量 2 开始，但是输入只剩下一个字节了。

## 程序怎样保持格式兼容

| 数据类型 | 编码器会写入哪些内容 |
| --- | --- |
| 联合类型 | 单一构造器会省略标签。多个构造器会按声明顺序使用从零开始的标签。编码器会按声明顺序写入字段。 |
| `usize`、标签和长度 | 编码器会从低位开始，每个字节写入六位数据。第 6 位表示后续还有数据，第 7 位始终为零。解码器会拒绝冗余的高位分组和溢出。 |
| 固定位宽的整数和 `isize` | 编码器会按小端顺序写入完整的字节。最后一个字节中没有用到的高位必须为零。 |
| `f32` 和 `f64` | 编码器会按小端顺序保存全部 32 位或 64 位，包括零的符号位和 NaN 的原始位模式。 |
| `bool`、`Option` 和 `Result` | 字节 0 会表示 `false`、`None` 或 `Err`。字节 1 会表示 `true`、`Some` 或 `Ok`。编码器随后会写入构造器携带的值。 |
| `Text` | 编码器会先写入 UTF-8 的字节数，再写入文本的字节。 |
| 数组、链表和队列 | 编码器会先写入元素个数，再按遍历顺序写入元素。字节数组会整段复制。 |
| `Dict` 和 `Set` | 编码器会先写入条目数，再按严格递增的顺序写入键。字典的值会紧跟在对应的键后面。解码器会拒绝重复或乱序的键。 |
| 单位类型以及含有二到四个字段的元组 | 单位类型不会占用字节。编码器会依次写入元组的字段。 |

当链表中的整数采用定长编码，并且位宽是 8 的倍数时，解码器会先检查输入长度，再直接构造链表。例如，程序读取 `List(u16)` 时会省去中间数组。如果输入在第三个元素中途结束，错误位置仍会指向第三个元素的起始字节。`usize` 使用了变长编码，`u13` 需要检查高位，所以解码器会按原顺序逐个读取这两种类型的元素。

字节流本身不包含字段名和格式版本号。`@jsonSkip` 等 JSON 标注只会影响 JSON。如果文件需要跨版本使用，程序应当保存格式版本，并且为需要支持的每种布局保留读取方法。因为调整字段或构造器的顺序可能会改变旧数据的含义，所以即使解码成功，程序也需要核对格式版本。对于哈希容器，我们可以先把数据转换成约定好的有序表示，再进行编码。

[接口参考](api.md)列出了函数签名。[宏指南](macros.md)说明了程序怎样为 JSON 字段设置名称、别名和默认值。
