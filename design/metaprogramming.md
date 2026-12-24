# 宏怎样处理表达式与声明

[宏指南](../docs/macros.md)已经介绍了宏的用法。下面的例子展示了展开前后的代码。

宏 `duplicate` 会先保存实参的值。因此，`trace` 只会执行一次。

```text
duplicate :: macro Syntax(Expr) -> Syntax(Expr) {
    (input) => quote { saved := $input; (saved, saved) },
}

demo :: i32 ->{IO} (i32, i32) {
    (saved) => @duplicate(trace(saved)),
}
```

展开后的代码会分别绑定参数和局部变量。

```text
demo :: i32 ->{IO} (i32, i32) {
    (saved_0) => {
        saved_1 := trace(saved_0);
        (saved_1, saved_1)
    },
}
```

`bind` 会在上一步成功时继续执行下一步。下面的代码假设调用方已经提供了 `parseNumber` 和 `validatePort`。

```text
Bind :: protocol(m: Type -> Type) {
    bind: m(a) -> (a ->{e} m(b)) ->{e} m(b);
}

impl Bind(Result(err)) {
    bind :: match {
        (Err(reason), _) => Err(reason),
        (Ok(x), next)    => next(x),
    }
}

loadPort :: (input) {
    @do{
        raw <- parseNumber(input);
        port <- validatePort(raw);
        Ok(port)
    }
}
```

展开后的调用会保留错误传播的顺序。

```text
loadPort :: (input) {
    bind(parseNumber(input), fn(raw) {
        bind(validatePort(raw), fn(port) { Ok(port) })
    })
}
```

下面的 `Functor` 实现会保留缺失的原因，并且只会把函数应用到已测得的值上。

```text
impl Functor(Reading) {
    map :: match {
        (_, Missing(reason)) => Missing(reason),
        (g, Measured(value)) => Measured(g(value)),
    }
}
```
