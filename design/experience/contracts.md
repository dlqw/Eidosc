# 我们怎样在自举代码中表达失败、效果和资源的生命周期

## 哪些错误可以直接传播

[`ExprSyntax.arm`](../../compiler/src/expressions.eidos)在解析一个带守卫的分支时，会依次读取参数、左括号、谓词、右括号、箭头和分支正文。每一步都可能失败。我在这个场景里很喜欢 `?` 的写法，因为读者可以沿着成功路径读完语法规则，出错的位置也已经被每一步保留了。

```eidos
condition := Tree.expect(Tree.advance(after), "(")?;
(predicate, close) := expression(condition)?;
rest := Tree.expect(close, ")")?;
```

以上三行是函数内部的摘录。我们还观察到了以下差别。

| 场景 | 已经减少的工作 | 仍然需要注意的地方 |
| --- | --- | --- |
| 在相同错误类型的函数之间传播失败 | 编译器有 162 个文件使用了 `?`，共 1,838 处。返回成功时，我们可以直接解构节点和下一位置。 | 人工审查代码时，短小的 `?` 也容易被忽略。我们需要知道提前返回会越过哪些清理操作。可以在编辑器中显示传播目标，尤其是在嵌套回调里。 |
| 给底层错误补上源码位置 | [`Typing.constrain`](../../compiler/src/typing.eidos)用 `Result.mapError(report(scope, node), update)?` 让通用求解器不必知道项目和文件。 | 编译器里有 72 个文件直接调用了 `Result.mapError`。如果不同层过早调用 `show`，上层就很难再对路径、错误种类和原因分别处理。 |
| 区分缺值与失败 | [`Option.toResult` 和 `Option.toResultElse`](../../stdlib/option_result.eidos)允许调用方决定缺失值的含义，以及是否延迟构造错误。 | 重复转换通常意味着调用方反复选择同一种政策。我们可以先给“找不到模块”和“缺少运行时对象”这类稳定的错误命名，再判断是否需要语言层面的转换。 |
| 延迟计算备用值 | 我们实际运行了 `main :: () => Some(42) orelse trace(9);`。解释器只输出了 `42`，没有执行备用日志。 | 在内部代码中，`orelse` 既用于合法的默认值，也用于理论上不会缺失的值。[`Llvm.physical`](../../compiler/src/llvm.eidos)在下标失效时会给出 `Ty.Hole`。如果这个位置不允许缺失，更早返回带寄存器号的错误会更容易定位。 |
| 决定由哪一层格式化错误 | [`Driver.Failure`](../../compiler/src/driver.eidos)已经区分了进程错误和含位置的 `Issue`。输出和退出状态集中在 `finish` 中处理。 | `Issue` 同时携带了原始位置、消息和渲染文本。[`Source.issue`](../../compiler/src/source.eidos)构造错误时已经生成了显示文本。以后可以检查哪些消费者只需要结构化字段，避免不同界面各自重算和提前拼接。 |

下面两个单文件程序都经过了复测。第一个程序在 `read()?` 附近报告了 `E202 expected i32, found Text`。第二个程序明确选择了错误转换，解释器输出了 `Err(7)`。

```eidos
read :: () -> Result(Text, i32) { () => Err("bad") }
main :: () -> Result(i32, i32) { () => Ok(read()?) }
```

```eidos
read :: () -> Result(Text, i32) { () => Err("bad") }
main :: () -> Result(i32, i32) { () => Ok(Result.mapError(_ => 7, read())?) }
```

这里我更愿意保留显式转换。因为 `Text` 变成 `i32` 时会丢失信息，所以编译器没有足够的依据猜测该返回哪个数值。我们可以改进诊断，让它指出冲突来自错误分量，并且提示在哪个调用上转换。

当 `read` 返回 `Option(i32)` 时，直接传播到 `Result(Text, i32)` 也会被拒绝。下面的版本已经返回了 `Err("missing")`。

```eidos
read :: () -> Option(i32) { () => None }
main :: () -> Result(Text, i32) { () => Ok(Option.toResult("missing", read())?) }
```

## 为什么提取辅助函数会改变检查结果

下面这段程序来自我们对[内存作用域](../../stdlib/memory.eidos)的复测。在 Windows x64 上，`check` 已经通过，`run --standalone` 和不带额外选项的 `run` 都输出了 `Some(Some(42))`。

```eidos
main :: () => Memory.withBuffer(8, b => { _ := Memory.blockWrite8(b, 0, 42); Memory.blockRead8(b, 0) });
```

外层 `Option` 表示申请内存的结果，内层表示读取结果。示例为了隔离读取行为，忽略了写入返回的布尔值。实际调用方如果还需要区分写入失败，就应该单独处理这个值。

我们随后写了一个只读的辅助函数。它没有把句柄保存到集合或全局状态中，但是 `check` 还是在第一行的 `b` 处报告了 `E402`。

```eidos
peek :: (b) => Memory.blockRead8(b, 0);
main :: () => Memory.withBuffer(8, b => peek(b));
```

| 我们改变的代码 | 检查结果和理由 | 我们希望保持的约束 |
| --- | --- | --- |
| 回调直接读取 `b` | [能力检查器](../../compiler/src/regions.eidos)能把当前变量与允许的读操作匹配起来，检查已经通过了。 | 允许的直接读取不应增加额外生命周期参数或动态检查。 |
| 回调直接返回 `b` | `main :: () => Memory.withBuffer(8, b => b);` 已经触发了 `E402`。 | 回调退出后，句柄仍然不能被使用。 |
| 回调返回捕获 `b` 的闭包 | `main :: () => Memory.withBuffer(8, b => fn() { Memory.blockRead8(b, 0) });` 也触发了 `E402`。 | 即使调用方尚未执行闭包，检查器仍然需要阻止它逃逸。 |
| 回调调用上面的 `peek` | 当前规则要求作用域变量直接出现在匹配的操作中。普通函数参数没有携带这个来源证明。 | 如果以后允许受限的辅助调用，编译器必须验证被调函数的全部用途，不能仅凭函数名或返回类型放行。 |
| 我们在安全代码里调用 `Memory.region(0, 1)` | 检查器在调用处报告了 `E401 Memory.region requires an unsafe block`。 | 原始地址的来源仍然需要由底层模块负责。普通应用不应为了复用读取逻辑改用原始地址。 |

还有一个独立的困难。第一段程序交给 `interpret` 后，解释器返回了 `E504 unavailable host operation Memory.rawReserve`。它在这个单行文件中把位置标在了第二行第一列。借用检查和宿主服务可用性是两个独立问题。我们需要分别改善辅助函数的可组合性和执行前的能力提示。

## 效果标注在哪些地方值得保留

[内存模块](../../stdlib/memory.eidos)提供了下面这条签名。分配内存自身需要 `IO`，调用方提供的回调还可以携带其他效果。我们不用为每一种回调重新写一个申请函数。

```eidos
pub withBuffer :: usize -> (Block ->{e} a) ->{IO, ..e} Option(a)
```

| 实际场景 | 好用的地方 | 容易遇到的困难和回归条件 |
| --- | --- | --- |
| 在纯分析和输入输出之间划界 | [`Resolve`](../../compiler/src/resolve.eidos)和[`Solve`](../../compiler/src/solve.eidos)中的纯函数可以直接接收数据。我们可以独立构造输入，不必启动文件系统或进程。 | 增加一次 `trace` 就可能让公开签名不再成立。我们希望诊断同时指出引入效果的表达式和限制效果的签名。 |
| 组合两个带效果的回调 | [分次传参测试](../../tests/fixtures/effect_union.eidos)中，`route(trace)` 可以等到后续参数到齐以后再决定由哪一个效果变量接纳 `IO`。 | 如果求解器过早选择其中一项，改变两个实参的位置就会改变结果。[自举测试](../../tests/bootstrap.rs)已经用 4,096 组约束检查了这种关系。今后简化签名时仍需保留这组对照。 |
| 把纯函数交给允许更多效果的参数 | [高阶效果测试](../../tests/fixtures/ranked_effects.eidos)允许纯实现和带效果的实现进入同一组调用。 | [适配器](../../compiler/src/adapters.eidos)必须分别处理静态效果和物理参数位置。曾经发生过检查通过但原生调用崩溃的情况。测试需要覆盖未选分支和不同的传参顺序。 |
| 保留公开 API 的效果承诺 | 我们可以在[类型检查](../../compiler/src/infer.eidos)后，再用[中间表示验证器](../../compiler/src/verify.eidos)核对转换是否改变了调用效果。 | 为了读懂一条复杂签名，开发者常常还需要知道哪些箭头表示继续接收参数，哪些箭头会执行函数体。编辑器可以分组显示已经提供的参数、剩余参数和即将发生的效果。 |

## 哪些诊断会把开发者带到错误的位置

下面三份输入都使用了 UTF-8 文本和 LF 换行。我们分别在同一台 Windows x64 主机上执行了自举编译器和 Rust 种子编译器的 `check --offline`。两个编译器都报告了错误，但是它们给出的信息有差异。

```eidos
pub inc :: (x) => x + 1;
main :: () => inc(1);
```

```eidos
pub f :: i32 -> i32 { (x) => trace(x) }
main :: () => f(1);
```

```eidos
main :: () => Array.get([1,2],0)?;
```

| 输入 | 自举编译器的实测结果 | 种子编译器的实测结果 | 我建议以后怎样判定修复 |
| --- | --- | --- | --- |
| 第一份缺少公开签名的函数 | `E003` 指向了第 2 行第 1 列的 `main`。 | `E003` 也指向了第 2 行第 1 列。 | 两者都应指向 `inc` 或它的声明范围。我们还应当交换两条声明的位置并测试文件末尾的情形。 |
| 第二份纯函数调用了 `trace` | 第 1 行第 1 列的消息为 `E304 effects IO exceed`，后面的允许值为空。 | 第 1 行第 5 列的消息为 `E304 effects {"IO"} exceed !`。 | [求解器](../../compiler/src/solve.eidos)和[推断器](../../compiler/src/infer.eidos)可以在独立显示空效果时给出“纯函数”的含义，并附上 `trace(x)` 的范围。 |
| 第三份程序在没有写返回类型时传播了缺值 | `E202` 指向了第 1 行第 26 列。消息包含 `Option(?9)`。 | 同一位置的消息包含 `Option(?6975)`。 | 首要信息应当解释成功值和外层返回类型的关系。测试应检查解释是否稳定，避免依赖内部变量的编号。 |

另外，我们把 `main :: () { text := "汉🙂"; 1 + true }` 交给两个编译器以后，都得到了第 1 行第 28 列的 `E202`。这个位置按 Unicode 标量值计算。终端里的汉字、表情和制表符可能占据不同的显示宽度。[命令行位置](../../compiler/src/source.eidos)和[编辑器位置](../../compiler/src/lsp_text.eidos)还要分别处理标量值与 UTF-16 单元。我们可以在同一份测试里核对字节范围、编辑器位置和实际显示的插入符，不能只比较数字。

## 为什么推断成功以后还需要检查

下面两个例子都能通过 `infer`。第一个例子的推断结果是 `main :: () -> Array(i32)`，第二个例子的推断结果包含 `f :: i32 -> i32`。随后 `check` 分别报告了 `E601` 和 `E603`。

```eidos
@noalloc
main :: () => [1, 2];
```

```eidos
@tailrec
f :: i32 -> i32 { (0) => 0, (n) => 1 + f(n - 1), }
main :: () => f(1);
```

[分配检查器](../../compiler/src/allocation.eidos)指出了数组存储，[尾调用检查器](../../compiler/src/tail_calls.eidos)指出了 `f -> f`。这两条诊断都给出了有用的原因。因为第二个程序在递归返回后还有一次加法，所以直接递归不满足承诺。我们可以把加法转移到累积参数里，再验证长输入的栈空间。

我希望工具继续保留单独查询类型的能力。同时，[命令行](../../compiler/src/main.eidos)和编辑器可以明确显示本次已经执行了哪些检查。这样，开发者在修改性能敏感的代码时就不会把成功返回的类型误读为整项检查已经通过。

[返回自举经验总览](../bootstrap-experience.md)
