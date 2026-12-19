# 日常代码中的语法糖

我们会先用一段校准程序说明这些简写怎样配合。假设 `parsePair` 会返回 `Option((i32, i32))`，其中两个整数分别代表读数和偏移量。程序调用 `display` 时，如果解析成功，它将会显示校准后的数值。如果解析失败，它才会计算备用值。

```text
calibrated :: Text -> Option(i32) {
    (input) => {
        (value, offset) := parsePair(input)?;
        Some(value + offset)
    },
}

display :: (input) => calibrated(input) orelse defaultValue();

adjustAll :: (xs, offset) => xs.map(x => x + offset);
```

例如，当 `parsePair(input)` 返回 `Some((40, 2))` 时，`display(input)` 将会得到 `42`。下面的完整写法会保留同样的求值顺序。

```text
calibrated :: Text -> Option(i32) {
    (input) => {
        finish := match {
            (Some((value, offset))) => Some(value + offset),
            (None)                  => None,
        };
        finish(parsePair(input))
    },
}

display :: (input) {
    choose := match {
        (Some(value)) => value,
        (None)        => defaultValue(),
    };
    choose(calibrated(input))
}

adjustAll :: (xs, offset) {
    source := xs;
    map(fn(x) { x + offset }, source)
}
```

## 1. 简写将会省去哪些重复内容

| 作者写下的代码 | 编译器将会怎样解释 |
| --- | --- |
| `square :: (x) => x * x;` | 编译器将会生成 `square :: (x) { x * x }`，随后把形参转换为一个分支。 |
| `xs.map(x => x * x)` | 编译器将会把回调展开为 `fn(x) { x * x }`，并且从调用处推断它的类型。 |
| `xs.map(add(2)).map(square)` | 程序将会先计算 `xs`，然后执行第一次映射，最后才会把映射结果传给第二次调用。 |
| `(lo, hi) := bounds(xs);` | 程序将会调用一次 `bounds(xs)`，随后把两个字段分别绑定到 `lo` 和 `hi`。 |
| `parse(input)?` | 程序将会取出成功值。如果解析失败，当前函数就会直接返回相同的失败值。 |
| `lookup(key) orelse compute()` | 程序只会在 `lookup(key)` 返回 `None` 时调用 `compute()`。 |

单表达式声明将会以分号结束，因此解析器不必依靠换行判断声明的边界。单参数的匿名函数可以直接使用 `x => expr`。多参数匿名函数将会保留 `fn(x, y) { expr }`，避免把元组表达式误解为参数列表。需要公开类型时，作者仍然会使用[箭头签名](language.md)。

在块中，作者可以用 `println("one");` 执行返回 `()` 的调用。编译器会在[类型推断结束后](../compiler/src/finalize.eidos)检查结果类型。如果结果仍然未知或者具有其他类型，编译器就会报告 `E306`。作者可以用 `_ := expr;` 明确丢弃结果。至于没有分号的末尾表达式，它的值将会成为[整个块的结果](language.md#块中的分号会怎样影响返回值)。

## 2. 链式调用将会把数据放在哪里

编译器会把点号左侧的值传给最后一个参数。因为 [`Functor.map`](../src/prelude.eidos) 先接收函数，再接收集合，所以 `xs.map(add(10))` 与 `map(add(10), xs)` 会调用同一个协议实现。[语言规范](language.md#map-的参数顺序会影响哪些操作)已经说明了作者怎样分别复用函数和集合，以及读取字段时怎样补充回调函数的类型。

说到求值顺序，`map(makeStep(), readValues())` 会先调用 `makeStep()`。下面的链式调用会先读取数据，展开后的代码会用局部绑定保留这个顺序。

```text
run :: () {
    readValues().map(makeStep()).map(add(1))
}

expanded :: () {
    source := readValues();
    middle := map(makeStep(), source);
    map(add(1), middle)
}
```

这里的 `readValues()` 将会先于 `makeStep()` 执行，并且每个表达式都只会执行一次。展开器将会为接收者生成新的局部名称，避免捕获用户的绑定。`xs.count()` 会展开为 `count(xs)`，空的显式实参列表不会额外插入单位值。普通函数的调用规则仍然适用于展开后的参数列表。

名称解析器会直接解析 `Port.create(0)` 这样的限定调用。对于 `value.f(x)` 和 `f(x, value)`，编译器会先查找局部绑定、当前作用域及外层作用域的声明和[选择性导入](../docs/projects.md#源文件怎样导入名称)，随后会查找内置名称和默认可用的集合操作。只要编译器已经找到了名称，它就会检查该名称对应的签名。即使参数不匹配，编译器也不会改选其他函数或调整接收者的位置。

如果上述查找没有找到名称，[类型检查器](../compiler/src/associated.eidos)会在调用处根据已经确定的名义类型查找关联函数。普通调用会使用已经传入的各个实参的类型，链式调用只会使用接收者的类型。对于 `Samples.Reading`，编译器会检查 `Samples.Reading` 和 `Samples` 中的公开函数。对于 `Array(Samples.Reading)`，编译器只会检查 `Array`。类型实参不会把自己的模块带入作用域。

如果编译器只找到了一个候选函数，它会检查这个函数的签名。如果编译器找到了多个候选函数，它会报告 `E303` 并且列出限定名。如果当前类型信息仍然不足，或者没有可见的候选函数，编译器会报告 `E200`。我们可以补充参数类型、显式导入函数或者使用限定名。因为单独的函数值没有实参，所以只有显式限定、作用域中已经可见的名称和默认名称可以直接作为函数值使用。

## 3. 元组解构将会检查哪些条件

局部解构将会允许嵌套元组、变量和通配符。绑定必须能够覆盖右侧类型的每个值。因为 `Some(x)` 无法匹配 `None`，所以作者需要先处理失败，再绑定其中的值。

```text
span :: (input) {
    ((lo, hi), _) := measure(input);
    hi - lo
}
```

展开器会先计算 `measure(input)`，再用一个必定成功的分支绑定各个字段。检查器将会拒绝重复变量或者字段数量不相符的模式。通配符将会丢弃对应的值，但是不会取消右侧表达式的求值。解构绑定不会引入新的函数返回边界。

## 4. 失败会传播到哪里

| 表达式的类型 | 成功时程序将会得到什么 | 失败时程序将会怎样继续 |
| --- | --- | --- |
| `Option(a)` 后面带有 `?`。 | `Some(x)` 将会提供类型为 `a` 的值 `x`。 | 当前函数必须返回某个 `Option(b)`，程序将会直接返回 `None`。 |
| `Result(e, a)` 后面带有 `?`。 | `Ok(x)` 将会提供类型为 `a` 的值 `x`。 | 当前函数必须返回某个 `Result(e, b)`，程序将会原样返回 `Err(reason)`。 |
| `Option(a)` 后面带有 `orelse fallback`。 | `Some(x)` 将会直接提供 `x`。 | 程序将会在原作用域中求值 `fallback`，它的类型必须为 `a`。 |

后缀 `?` 将会以最近的源代码函数为返回边界，普通花括号不会改变该边界。匿名函数和独立的 `match` 函数都会建立自己的边界。作者在 `xs.map(x => parse(x)?)` 中使用问号时，检查器会要求回调本身返回相应的容器。它不会从调用 `map` 的外层函数返回。成功路径需要显式构造 `Some` 或 `Ok`，编译器不会自动包装结果。分支条件不能提前返回，因此检查器会拒绝直接出现在守卫中的 `?`。

`orelse` 将会向右结合，所以 `a orelse b orelse c` 会解释为 `a orelse (b orelse c)`。即使备用表达式可能不会执行，效果检查器仍然会把它的效果纳入整个表达式。已经失败的 `Result` 可以携带错误信息，因此 `orelse` 只会接收 `Option`。作者可以使用模式匹配明确处理需要保留的错误信息。

## 5. 编译器如何展开这些写法

解析器将会按照[表层文法](language.md)确定边界。标准库的语法宏会负责短函数、链式调用与解构的展开。它们会保留原始名称的作用域、源码位置和用户写下的函数边界。类型检查器会在确定 `Option` 或 `Result` 的具体构造器之后，调用标准库的带类型宏生成匹配分支。

对于 `f(before(), read()?, after())`，编译器会先按普通调用规则处理 `f` 和 `before()`，包含此时必须执行的函数体。随后编译器会将 `read()` 的结果绑定一次，并且把剩余计算放进成功分支。失败分支会跳过 `after()`，同时按原路径释放已经持有的引用。若问号位于短路表达式内部，展开器必须保留原来的执行条件。

因为普通表达式宏只能替换自己的调用位置，所以编译器会先把含有 `?` 的函数体分解为有序的局部绑定和分支，再把已确定的成功、失败分支交给宏组合。生成的表达式仍然会通过内核检查。编译器不会为这些写法增加独立的运行时操作。
