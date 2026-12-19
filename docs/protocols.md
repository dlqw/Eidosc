# 协议方法的约束

[读数示例](../examples/constraints.eidos)已经定义了 `Reading` 协议。程序可以检查某个样本是否已经就绪，也可以根据它的权重计算总数。因为只有计算总数时才需要权重，所以作者把 `Metric` 约束写在了 `total` 的签名中。

```text
Reading :: protocol(t: Type) {
    total: t -> i32 where Metric(t);
    ready: t -> bool;
}

impl Reading(Sample(a)) {
    total :: (x) => weight(x) * 2;
    ready :: (_) => true;
}
```

我们接下来会先在仓库根目录构建编译器，再分别解释执行和原生运行这个示例。

```powershell
cargo build --release --locked
.\target\release\eidosc.exe interpret examples/constraints.eidos
.\target\release\eidosc.exe run examples/constraints.eidos
```

两个命令都会输出 `(42, 24, 42, 6, true, 42, 2.5)`。至于前五个结果，程序会按下表中的方式选择实例。

| 表达式 | 检查器将会核对哪些条件 |
| --- | --- |
| `forward(packed)` | 因为 `packed` 已经封装了 `Sample(21)` 和所有方法，所以编译器会在封装处检查 `Metric(Sample(i32))`。随后，`forward` 和 `read` 会通过动态对象调用 `total`。 |
| `forward(Sample(12))` | 编译器会选用 `Reading(Sample(a))`，并且会根据 `Metric(Sample(a))` 的前提继续查找 `Metric(i32)`。 |
| `method(wrap(packed))` | 因为传入的值已经具有 `dyn Reading` 类型，所以再次封装会沿用原有的方法表。 |
| `method(Sample(3))` | 局部绑定 `method` 已经保留了 `total` 的约束。编译器会根据这次调用的实参选择静态实例。 |
| `ready(Sample(true))` | 编译器只会检查 `Reading(Sample(bool))`。因为程序没有调用 `total`，所以它无需提供 `Metric(bool)`。 |

如果我们把最后一项改成 `ready(wrap(Sample(true)))`，检查器就会报告 `E303`。因为接收动态对象的其他函数也可以调用 `total`，所以封装时必须能为每个方法找到所需的实例。反过来，如果转发函数自己还要调用 `weight(packed)`，那么它就需要单独的 `Metric(dyn Reading)` 实例。原来的方法表只会提供 `Reading` 声明的方法。

## 集合操作怎样选择实现

自举编译器已经把[集合协议](../stdlib/collections.eidos)中的七个操作加入了默认可见的名称。因为这些操作都把集合放在了最后一个参数的位置，所以我们可以先保存部分应用的结果，再把它用于不同的集合。下面的程序将会返回 `(Some(2), Some("a"), true, 6)`。

```eidos
main :: () {
    first := at(0);
    xs := [1, 2];
    (first(reverse(xs)), first(["a"]), xs.contains(2), xs.append(3).foldLeft(fn(s, x) { s + x }, 0))
}
```

| 协议 | 普通调用 | 链式调用 | 标准库已经提供的实现 |
| --- | --- | --- | --- |
| `Collections.Sized` | `size(xs)`、`isEmpty(xs)` | `xs.size()`、`xs.isEmpty()` | 数组、列表、队列、字典、集合、哈希表、哈希集合和图。 |
| `Collections.Reversible` | `reverse(xs)` | `xs.reverse()` | 数组和列表。 |
| `Collections.Appendable` | `append(x, xs)` | `xs.append(x)` | 数组、列表和队列。 |
| `Collections.Foldable` | `foldLeft(f, z, xs)` | `xs.foldLeft(f, z)` | 数组、列表、队列和有序集合。回调的效果会传递到结果中。 |
| `Collections.Indexable` | `at(i, xs)` | `xs.at(i)` | 数组、列表和键为 `usize` 的字典与哈希表。查找失败时，函数会返回 `None`。 |
| `Collections.Contains` | `contains(k, xs)` | `xs.contains(k)` | 数组、列表、有序集合、哈希集合、字典和哈希表。字典和哈希表会按键判断成员关系。 |

当容器类型已经确定时，检查器会在给数字字面量选择默认类型之前，先用成员判断的唯一匹配实例确定键与元素之间的类型关系。因此，`k` 已经被标注为 `usize` 时，`contains(k, [1, 2])` 会把两个数字也推断为 `usize`。

程序员可以在自己的包中为自定义类型实现 `Collections.Sized`，并且可以在泛型函数中声明 `where Collections.Sized(t)`。通用的 `isEmpty` 会调用 `size`，因此它会遍历整个链表。只需要判断链表是否为空时，`List.isEmpty` 会直接检查首个构造器。

原有的 `get` 和 `fold` 会保留各自的签名。至于原有的限定调用，`Array.append(xs, x)` 和 `Array.get(xs, i)` 仍然会先接收数组。因为链式调用会先求值接收者，所以把这两种写法改为 `xs.append(x)` 和 `xs.at(i)` 也会保留求值顺序。

## 方法如何引入自己的类型参数

示例的最后两个结果来自同一个局部函数 `twice`。程序已经通过 `adjust(true)` 固定了布尔参数，但是第二个参数的类型仍然可以变化。

```text
Offset :: protocol(t: Type) {
    adjust: t -> a -> a where Num(a);
}
```

[实例检查器](../src/world/methods.rs)会分别处理协议参数、方法参数和实例参数的作用域。实现可以用 `x` 代替签名中的类型变量 `a`，但是实现不能把它固定为 `i32`，也不能要求调用方提供协议没有声明且无法推导出的条件。因为类型变量必须能从参数或结果中确定，所以仅在方法约束中出现的变量也会触发 `E303`。

[类型检查测试](../tests/check.rs)已经覆盖了高阶类型构造器、嵌套量化和模块可见性。[编译期测试](../tests/macros.rs)已经核对了宏展开和常量求值时的错误。[原生测试](../tests/specialization.rs)还会分别使用两种特化预算，并且会核对运行结果和内存分配与释放的次数。

## 高阶回调怎样保留效果约束

[高阶回调示例](../tests/fixtures/ranked_effects.eidos)中的 `pureUse` 只会传入纯函数。因为 `logger` 能接受纯函数和带有 `IO` 效果的函数，所以 `pureUse(logger)` 可以通过检查。反过来，`loggedUse` 会传入 `trace`，因此只能接收纯函数的 `reader` 无法作为它的参数。即使量化参数改了名字，或者回调又接受了另一个量化函数，[类型检查器](../src/effects/application.rs)也会按照参数和返回值各自的方向检查效果约束。

当多个量化回调共用效果行时，检查器会汇总同一组调用中的效果，并且会为部分应用保留后续参数可以增加的效果。局部量化的效果变量仍然只能在原作用域内使用。[调用表生成器](../src/ir/poly.rs)会为调用方和接收方安排相同的实例顺序，并且会在生成每个入口时恢复各自声明的效果。

## 递归字段怎样改变相等性约束

[递归类型示例](../tests/fixtures/open_recursion.eidos)中的 `Nest(f, a)` 会在第一层保存 `f(a)`，在第二层保存 `f(f(a))`。因为单独的 `StructuralEq(f(a))` 无法保证第二层可以比较，所以示例中的公开函数已经为整个类型声明了 `Equatable(Nest(f, a))`。

[约束求解器](../src/check/constraints.rs)会保留这个条件，直到调用方确定了 `f`。随后，[比较检查器](../src/world/comparison.rs)会核对实际保存在字段中的类型。如果构造器从未保存某个类型参数，那么该参数无需支持相等性比较。如果构造器保存了函数值，那么编译器会拒绝比较。至于 `@noalloc`，仅有相等性约束仍然无法证明比较过程无需分配临时存储。

## 遍历怎样保留回调效果

[通用遍历示例](../examples/traverse.eidos)已经给出了 `Traverse(f)` 的泛型用法。`mapEffect` 会从左到右访问数组和链表，并且会把回调的效果传递给调用者。对于可选值和结果，函数只会在遇到 `Some` 或 `Ok` 时执行回调。因为 `Functor` 仍然会要求纯回调，所以原有的 `map` 不会自动获得输入输出效果。

[可选值和结果的示例](../tests/fixtures/option_result.eidos)会通过输出记录哪些回调得到了执行。调用者需要按条件计算默认值时，可以使用 `Option.unwrapOrElse` 传入无参数函数，或者使用 `Result.unwrapOrElse` 传入处理错误值的函数。普通的 `unwrapOr` 会遵守函数实参的求值规则，因此调用前就已经计算了备用值。
