# 如何从生成的绑定调用 C 函数

当前仓库中的生成器会读取描述 C 头文件的 JSON 数据，并且生成 Eidos 声明。我们可以自行编写这份 JSON 文件，也可以用支持相同格式的工具提取声明。如果我们直接传入 C 头文件，生成器就会报告错误。

下面的示例将使用 Eidos 1.11.0 开发版编译器、.NET 10 SDK 和 Clang。生成器会独立于编译器进行构建。我们接下来将先[配置编译器](compiler.md)，再从仓库的根目录执行命令。

## 我们怎样描述 C 接口

我们将创建 `target/points` 目录，并且把下面三个文件保存在该目录中。示例中的 C 函数将按值接收一个点并返回修改后的点。

`point.h`

```c
struct point { int x; int y; };
struct point move_x(struct point p, int dx);
```

`point.c`

```c
#include "point.h"

struct point move_x(struct point p, int dx) {
    p.x += dx;
    return p;
}
```

`point.json`

```json
{
  "header": "point.h",
  "structs": [
    {
      "name": "point",
      "size": 8,
      "alignment": 4,
      "fields": [
        {"name": "x", "offset": 0, "type": {"kind": "primitive", "name": "int"}},
        {"name": "y", "offset": 4, "type": {"kind": "primitive", "name": "int"}}
      ]
    }
  ],
  "functions": [
    {
      "name": "move_x",
      "return_type": {"kind": "struct", "spelling": "struct point"},
      "params": [
        {"name": "p", "type": {"kind": "struct", "spelling": "struct point"}},
        {"name": "dx", "type": {"kind": "primitive", "name": "int"}}
      ]
    }
  ]
}
```

## 我们怎样生成声明并检查布局

```sh
dotnet run --project src/Eidosc.Bindgen -- target/points/point.json --output target/points
clang -std=c11 -ffreestanding -c target/points/point_shim.c -o target/points/check.o
clang -std=c11 -ffreestanding -c target/points/point.c -o target/points/point.o
```

生成器会在 `point_ffi.eidos` 中声明公开的 `Point_ffi` 模块。随后，Clang 会编译配套的 `point_shim.c`，并根据头文件检查结构体的大小、对齐要求和字段偏移量。我们需要使用与原库一致的目标平台、头文件搜索路径和编译选项。如果布局不一致，我们将先修正声明，再进行链接。因为布局检查不会提供运行时符号，所以程序只需要链接 `point.o`。

## 我们怎样调用原来的 C 函数

接下来，我们将把下面两个文件也保存在 `target/points` 中。

`Eidos.toml`

```toml
[package]
name = "points"
version = "0.1.0"
entry = "main.eidos"

[modules]
Bind = "point_ffi.eidos"
```

`main.eidos`

```text
main :: () => unsafe {
    p := Bind.Point_ffi.move_x(Bind.Point_ffi.Point(40, 7), 2);
    (p.x, p.y)
};
```

```sh
eidosc run target/points --standalone --offline --link target/points/point.o
```

程序会打印 `(42, 7)`。项目已经将生成的文件映射到 `Bind` 模块，而该文件又声明了 `Point_ffi` 子模块。外部声明会保留 C 符号原有的拼写和大小写。调用者需要在 `unsafe` 块中调用外部函数，并且这次调用会产生 `FFI` 效果。

## 我们怎样描述其他库

| 输入 | 生成器的处理方式 |
| --- | --- |
| 库名 | 生成器默认会采用去掉扩展名的头文件名。指定 `--library my-lib` 后，生成器会把 `My_lib_ffi` 模块写入 `my-lib_ffi.eidos`。我们仍需用 `--link` 向 `eidosc` 提供实际的库或目标文件。 |
| 目标平台 | 我们可以用 `--target` 或 JSON 中的 `target` 指定 `x86_64-pc-windows-msvc`、`x86_64-unknown-linux-gnu` 或 `aarch64-unknown-linux-gnu`。两处指定的目标必须一致。当宿主平台属于这三个目标之一时，我们可以省略两处设置，生成器会采用宿主平台的数据模型。其他平台上的用户需要明确指定目标。C 的 `long` 在 Windows x64 上占用四个字节，在这两个 Linux 平台上占用八个字节。如果库更改了 `char` 的默认符号属性，我们需要用 `is_unsigned` 记录实际设置。 |
| 整数与别名 | 我们可以用 `{"kind":"typedef","spelling":"uint64_t"}` 指定固定宽度的整数。对于自定义别名，我们可以在 `typedefs` 中加入 `{"name":"Byte","underlying":"unsigned char"}`。生成器会以字节为单位读取大小、对齐要求和偏移量。 |
| 枚举 | 我们需要在 `values` 中提供每个枚举项的 `name` 和 `value`。生成器会为每个枚举项生成一个无参函数。如果我们省略了 `size` 和 `underlying_is_signed`，生成器就会采用四字节的有符号整数。如果 C 编译器报告了枚举的符号属性不符，我们需要把 `underlying_is_signed` 改成与库一致的值。 |
| 指针 | 生成器会把数据指针映射为 `usize`。调用者需要保证指针指向的内存在使用期间始终有效。 |

至于回调参数，我们可以提供 `{"kind":"functionPtr","spelling":"int (*)(int)"}` 这样的原型，也可以同时填写 `return_type` 和 `params`。如果我们同时提供了多个描述，原型、别名和这两个字段必须表示同一个函数签名。如果 C 函数名为 `applyOne`，生成器还会提供 `apply_one_with_callback`。它的回调参数将接受 `Memory.FunctionAddress(i32 ->{FFI} i32)`。我们可以用 `@callbackAddress` 获取本模块内签名匹配的 `@export` 函数的地址。[闭包登记句柄](callbacks.md)不能用作 C 函数指针。

生成器会在写入文件之前拒绝可变参数函数、数组、联合体、位域和紧凑布局的结构体。如果只需要受支持的声明，我们可以添加 `--allow-partial`，再查看标准错误流中列出的跳过项。如果输入包含[数据模型](../src/Eidosc.Bindgen/Models.cs)无法识别的字段，生成器就会拒绝整份输入。`--allow-partial` 也无法忽略这些字段。名称冲突也可能导致生成失败。因为生成失败后目录中可能保留了上次的文件，所以我们需要使用本次成功执行时列出的文件。
