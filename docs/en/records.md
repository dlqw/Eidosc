# Save and validate records

An order can be well formed and still have an invalid quantity. Keep the data format and the business rules on the same declaration, then choose when to apply each operation.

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

The bytes are `[2, 1, 65, 2, 0, 1, 65, 0, 0]`. The first byte counts the two lines. Each line contains a byte count, the UTF-8 bytes of its SKU and a two-byte quantity. `Binary.decode` reconstructs both lines, including the zero quantity. The result annotation chooses the type to read.

`validate(order)` reports the first broken rule. `problem` is `Some("lines[1].quantity")`. `Line.withQuantity` leaves the original item unchanged, so `serialize(item)` still returns `{"Line":{"sku":"A","quantity":2}}` as JSON text.

## Choose a rule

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

The first call returns `Ok(())`. The second returns `Validation.Rejected` at `id`. A custom predicate takes the field value and returns a boolean without effects.

| Field attribute | What passes |
| --- | --- |
| `@min(k)` and `@max(k)` | A value that meets the inclusive lower and upper bounds. The type must support ordering. |
| `@nonEmpty` | A length greater than zero. |
| `@minLength(n)` and `@maxLength(n)` | A length within the inclusive bounds. Text uses Unicode scalar values. Other fields use `Collections.size`. |
| `@validate(predicate)` | A value for which `predicate(value)` returns `true`. |

The derived implementation checks fields in declaration order, applies each field's rules and visits its nested values. Construction, updates and decoding stay independent of validation. Call `validate` at the boundary where you need the guarantee.

`Validation.At(segments, reason)` carries a structured path. `Validation.path` renders field names and zero-based positions. Unnamed fields use `field0`, `field1` and so on. Map entries have an index followed by `key` or `value`. The index follows traversal order and can change in a hash map. `None` succeeds. `Some`, `Ok` and `Err` validate their payloads. A user-defined nested type needs its own `Validate` instance.

## Read a complete message

`@derive(Binary)` generates an implementation of `BinaryCodec`. `@derive(BinaryCodec)` is another spelling. `Binary.encode(value)` writes one value. `Binary.decode(bytes)` requires exactly one value and rejects trailing bytes. For input with tighter bounds, use `Binary.decodeWithLimits(depth, items, bytes)`. The defaults are 256 levels and 16,777,216 collection entries in total. The item count includes byte arrays. It does not bound the byte length of a text field or the size of the input buffer. Limit the input itself when those sizes matter.

An error has the form `Binary.At(offset, reason)`. The offset counts bytes starting at zero. Reasons distinguish incomplete data, invalid integers, unknown tags, invalid UTF-8, invalid values, trailing data and the two limits. Match the reason to decide whether more bytes could help.

## Read fields in sequence

Use the input returned by each successful read for the next field. `readBinary` follows the same convention for any `BinaryCodec` type. `writeBinary(out, value)` appends to an existing byte array.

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

The first call reads `("A", 513)`. The second returns `Err(At(2, Truncated))` because the integer starts at byte 2 and only one byte remains.

## Choose a compatible format

| Value | Encoding |
| --- | --- |
| A union | One constructor needs no tag. Multiple constructors use a zero-based tag in declaration order. Fields follow in declaration order. |
| `usize`, tags and lengths | Six payload bits per byte, least significant group first. Bit 6 indicates another group. Bit 7 stays zero. Redundant leading groups and overflow are invalid. |
| Fixed-width integers and `isize` | Little-endian bytes, rounded up to the next whole byte. Unused high bits must be zero. |
| `f32` and `f64` | The exact 32 or 64 bits in little-endian order, including signed zero and NaN payloads. |
| `bool`, `Option` and `Result` | Byte 0 denotes `false`, `None` or `Err`. Byte 1 denotes `true`, `Some` or `Ok`. Any payload follows the byte. |
| `Text` | UTF-8 byte count followed by the bytes. |
| Arrays, lists and queues | Item count followed by elements in iteration order. Byte arrays use a bulk copy. |
| `Dict` and `Set` | Entry count followed by strictly increasing keys. Each dictionary key precedes its value. Duplicate and unordered keys are invalid. |
| Unit and tuples of two to four fields | Unit takes no bytes. Tuple fields follow one another in order. |

For lists of fixed-width integers that occupy whole bytes, the decoder checks the length and builds the list directly. For example, reading a `List(u16)` avoids an intermediate array. If the third element is incomplete, the error still points to its first byte. The decoder reads variable-length values such as `usize` and integers with padding bits such as `u13` in order.

The byte stream contains no field names or schema version. JSON attributes such as `@jsonSkip` only affect JSON. If files outlive the program version that writes them, store a format version and keep a reader for each supported layout. Reordering fields or constructors can change the meaning of old data without causing a decoding error. Convert hash containers to an agreed ordered representation before encoding them.

See the [API reference](api.md) for signatures and [macro guide](macros.md) for JSON names, aliases and defaults.
