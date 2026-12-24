# Eidos 程序如何读取 JSON 和转换 Unicode 文本

## 我们将怎样选择解码接口

如果输入的数据结构已经确定，我们就可以为联合类型派生 `Deserialize`。我们接下来先在函数签名中声明结果类型，再用 `Json.decode` 解析文本。因为解码器会根据返回类型选择实例，所以程序可以直接把 JSON 中的整数读成 `u257`。[完整示例](../examples/json_decode.eidos)还演示了泛型和递归构造器的用法。

```eidos
@derive(Serialize, Deserialize)
Counter :: union { Counter(total: u257) }

read :: Text -> Result(Json.Error, Counter) {
    (text) => Json.decode(text),
}

main :: () => read("{\"Counter\":{\"total\":340282366920938463463374607431768211459}}");
```

如果程序需要根据输入内容选择类型，我们就可以先调用 `Json.parse`。解析器会返回一个 `Json.Value`。随后，程序可以用 `Json.kind` 检查种类，用 `Json.field` 按名称取值，或者用 `Json.entries` 按输入顺序读取键名、键名起始位置和值。`Json.asArray` 会返回数组，`Json.asNumber` 会保留数字原文。程序在确认类型后可以调用 `deserialize`。`Json.render` 会保留对象的键序和数字的原文，并且会重新编码字符串和去掉多余的空白。

## 我们怎样兼容旧数据

在 1.6.0 中，`@derive(Json)` 会为同一种类型生成序列化和反序列化实例。如果程序只需要写数据，我们仍然可以单独使用 `@derive(Serialize)`。下面的声明来自[计分示例](../examples/scoreboard.eidos)。

```eidos
@derive(Json)
Player :: union {
    Player(
        @jsonName("display_name") @jsonAlias("name") name: Text,
        @jsonDefault(0) score: i32,
        @jsonSkip cache: Option(Text)
    )
}
```

解码器会把旧数据 `{"Player":{"name":"Lin"}}` 读成 `Player("Lin", 0, None)`。如果我们立即写回这条记录，编码器就会生成 `{"Player":{"display_name":"Lin","score":0}}`。

| 字段标注 | [派生宏](../stdlib/derive.eidos)和[解码器](../stdlib/json.eidos)会怎样处理 |
| --- | --- |
| `@jsonName("display_name")` | 编码器会使用指定的键名。Eidos 代码仍然会通过 `player.name` 读取字段。 |
| `@jsonAlias("name", "nickname")` | 解码器会接受列出的旧名称。如果输入同时提供了同一字段的两个名称，解码器就会在第二个键的位置报告 `DuplicateKey`。 |
| `@jsonDefault(0)` | 解码器只会在字段缺失时计算默认表达式。如果字段已经存在，解码器就会按声明的类型检查实际值。错误类型和不符合类型的 `null` 仍会导致解码失败。 |
| `@jsonSkip` | 编码器会省略这个字段。解码器会忽略旧数据中同名的值，并且会使用声明的默认值。`Option` 字段可以省略默认值，此时解码器会填入 `None`。其他字段在派生反序列化时必须提供默认值。 |

同一个构造器的 JSON 键名和别名必须互不重复。因为跳过的字段只会保留原名以便读取旧数据，所以编译器会拒绝在该字段上同时使用 `@jsonName` 或 `@jsonAlias`。解码器仍然会拒绝未知字段。程序员需要明确选择允许兼容的变化。

## 解码器会怎样处理错误

[解析器](../stdlib/json.eidos)会从零开始计算 UTF-8 字节偏移量。`Json.position` 会返回值的首字节位置，`Json.offset` 会返回错误位置。`Json.path` 会按从外到内的顺序返回字段名和数组下标。`Json.reason` 会返回具体原因。当输入中出现重复键时，解析器会在字符串转义处理后比较键名，并且会报告第二个键的起始位置。

例如，程序将 `{"Row":{"items":[null,{"Ok":128}]}}` 中的成功值读成 `u7` 时，解码器会在第 30 号字节报告溢出。路径会依次经过 `Row`、`items`、下标 1 和 `Ok`。因为缺失的字段没有对应的源文本，所以解码器会把错误位置指向所属对象的起始位置，并且会把缺失的字段名加入路径。

`Json.parse` 和 `Json.decode` 会允许最多 128 层对象或数组。`Json.parseWithDepth` 会使用调用方提供的上限。上限为零时，解析器仍然会接受标量。解析器和 `Json.render` 已经使用了显式的栈。递归类型的自定义解码器和派生方法仍然会受运行栈和解释器调用深度的限制。

## 数值和构造器会怎样转换

| 目标类型 | 解码器已经采用的规则 |
| --- | --- |
| 定宽整数和 `BigInt.BigInt` | 解码器会直接解析整数的十进制文本。小数点、指数以及超出目标范围的值会产生 `Json.IntegerError`。 |
| `Decimal.Decimal` | 解码器会精确调整十进制小数位数。因为短输入可以要求巨大的输出，所以默认实例会把指数的绝对值限制在 65535 以内。程序可以调用 `Json.asDecimalWithLimit` 指定上限。 |
| `f32` 和 `f64` | 解码器会直接按目标精度舍入。上溢到无穷大的数值会产生 `Json.OutOfRange`，足够小的绝对值会被舍入为零。 |
| `Option(a)` | 解码器会把 `null` 读成 `None`。因为原有编码会把 `Some(None)` 和非有限浮点数也写成 `null`，所以程序无法从这个值恢复原来的区别。 |
| `Result(e, a)` | 解码器会要求一个只含 `Ok` 或 `Err` 键的对象，并且会按相应类型读取键值。 |
| 派生的联合类型 | 解码器会要求最外层对象恰好包含一个构造器名称。内层对象默认会使用声明中的字段名或 `field0` 等位置名称。无字段的构造器会使用空对象。未知构造器、额外字段和缺少的必填字段都会引发错误。 |

## Unicode 转换会怎样计算位置

[Unicode 模块](../stdlib/unicode.eidos)会用 `u32` 表示标量值，用 `u16` 表示 UTF-16 码元。`Unicode.decodeAt` 会返回当前标量和下一个字节位置。输入位置落在 UTF-8 序列内部时，函数会返回 `InvalidBoundary`。输入位置恰好落在末尾时，函数会返回 `EndOfInput`。`Unicode.foldScalars` 会按文本顺序访问标量，并且会传递回调的效果。

`Unicode.fromScalars` 会报告非法标量的数组下标和值。`Unicode.fromUtf16` 会把有效的代理对合并成一个标量，并且会报告未配对的代理码元下标。JSON 字符串中的转义序列也会被检查。程序可以在[对照测试](../tests/json.rs)中查看各个编码边界和失败用例。
