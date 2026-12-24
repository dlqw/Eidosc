# 如何读懂原生程序的行为

开发者可以使用[编译器](../docs/compiler.md)查看生成的代码。下列示例分别说明了值的使用方式、分配约束和外部调用。

函数 `keepBoth` 会同时返回原来的点和移动后的点。调用者仍然可以读取原来的坐标。

```text
Point :: union { Point(i32, i32) }

shift :: match {
    (dx, Point(x, y)) => Point(x + dx, y),
}

keepBoth :: (p) {
    (p, shift(1, p))
}
```

函数 `bumpHead` 会修改非空列表的第一个值，并且会保留其余的元素。

```text
bumpHead :: List(i32) -> List(i32) {
    (Nil)         => Nil,
    (Cons(x, xs)) => Cons(x + 1, xs),
}
```

`@noalloc` 会要求编译器检查函数中的分配。`affine4` 会同时处理四个数值，而 `adjust` 会处理整个数组。

```text
@noalloc
pub affine4 :: f32 -> f32 -> Simd(f32, 4) -> Simd(f32, 4) {
    (gain, bias, v) => splat(gain) * v + splat(bias),
}

pub adjust :: f32 -> f32 -> Array(f32) -> Array(f32) {
    (gain, bias, xs) => xs.map(x => gain * x + bias),
}
```

`@repr(C)` 会为结构指定与 C 兼容的布局。调用者需要在 `unsafe` 表达式中调用外部函数。

```text
@repr(C)
pub Size :: union { Size(u32, u32) }

extern "C" device_size: u32 ->{FFI} Size;

pub query :: u32 ->{FFI} Size {
    (id) => unsafe { device_size(id) },
}
```
