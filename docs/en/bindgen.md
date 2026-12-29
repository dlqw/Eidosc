# Call a C function from generated Eidos bindings

The generator in this checkout reads a JSON description of a C header and writes Eidos declarations. Supply the JSON yourself or use an extractor that produces the same format. Passing a C header directly will fail.

This example uses the Eidos 1.11.0 development compiler, the .NET 10 SDK and Clang. The generator builds separately from the compiler. [Set up the compiler](compiler.md) and run the commands from the repository root.

## Describe a C interface

Create `target/points` and save the following files there. The example passes a point by value and gets a new point back.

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

## Generate and check the declarations

```sh
dotnet run --project src/Eidosc.Bindgen -- target/points/point.json --output target/points
clang -std=c11 -ffreestanding -c target/points/point_shim.c -o target/points/check.o
clang -std=c11 -ffreestanding -c target/points/point.c -o target/points/point.o
```

The generator writes a public `Point_ffi` module to `point_ffi.eidos`. The companion `point_shim.c` checks the sizes, alignment and field offsets against the header at compile time. Use the same target, include paths and compiler flags as the library. Correct any layout mismatch before linking. The layout check supplies no runtime symbols, so the application only needs `point.o`.

## Call the original symbol

Save these files in `target/points` alongside the generated source.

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

The program prints `(42, 7)`. The project exposes the generated file as `Bind`, and `Point_ffi` is the module declared inside it. An extern keeps the exact C symbol, including case. Calls require an `unsafe` block and carry the `FFI` effect.

## Describe another library

- The generator uses the header stem as its output prefix. Use `--library my-lib` to generate `my-lib_ffi.eidos` with module `My_lib_ffi`. Pass the actual library or object to `eidosc` with `--link`.
- For cross-compilation, set `--target` or the JSON `target` to `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu` or `aarch64-unknown-linux-gnu`. If both are present they must agree. On these three hosts, omitting both settings selects the host data model. On other hosts, specify a target explicitly. A C `long` occupies four bytes on Windows x64 and eight on the Linux targets. Record plain `char` signedness with `is_unsigned` when the library overrides its target default.
- Specify fixed-width integers by spelling, for example `{"kind":"typedef","spelling":"uint64_t"}`. For a custom alias, add an entry such as `{"name":"Byte","underlying":"unsigned char"}` to `typedefs`. Sizes, alignments and offsets use bytes.
- For enums, supply `values` containing `name` and `value` pairs. The defaults for `size` and `underlying_is_signed` describe a signed four-byte type. If the C layout check reports a signedness mismatch, set `underlying_is_signed` to match the library. The generator exposes each enumerator as a zero-argument function. Data pointers map to `usize`. The caller must keep the pointed-to storage alive.
- For a callback parameter, supply a prototype such as `{"kind":"functionPtr","spelling":"int (*)(int)"}` or provide both `return_type` and `params`. If you provide more than one description, the prototype, typedef and structured fields must agree. For a C symbol named `applyOne`, the generator also provides `apply_one_with_callback`. Its callback parameter takes a `Memory.FunctionAddress(i32 ->{FFI} i32)` produced with `@callbackAddress` for a matching local `@export`. A closure registration token cannot serve as a C function pointer.

The generator rejects unsupported declarations such as variadic functions, arrays, unions, bit-fields and packed records before publishing output. To keep only supported declarations, pass `--allow-partial` and check the skipped entries on standard error. Fields that the [input model](../../src/Eidosc.Bindgen/Models.cs) does not recognize cause the entire input to fail, even with `--allow-partial`. Name conflicts can also stop generation. A failed generation can leave files from a previous run in place. Use the files listed by the successful command.
