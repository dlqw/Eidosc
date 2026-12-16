# Integer widths, overflow and rounding

Run the [arithmetic example](../../examples/arithmetic.eidos) from the repository root. It scales two bytes and brightens four pixels.

```powershell
cargo run --locked -- run examples/arithmetic.eidos
```

The program prints the following result.

```text
((Some(84), 84), (None, 255), [20, 120, 255, 255], 7.0)
```

## Overflow policies

Ordinary integer addition, subtraction and multiplication wrap at the operand width. Multiplying `200` by `2` as `u8` gives `144`. Use a checked or saturating operation when wrapping is unsuitable.

| Operation | Detect overflow | Clamp to range |
| --- | --- | --- |
| Addition | `checkedAdd(x, y)` | `saturatingAdd(x, y)` |
| Subtraction | `checkedSub(x, y)` | `saturatingSub(x, y)` |
| Multiplication | `checkedMul(x, y)` | `saturatingMul(x, y)` |

Both arguments must have the same type. Checked functions return `Some(result)` on success and `None` on overflow. Saturating functions return the closest representable value.

Checked vector arithmetic returns one option for the entire vector. One overflowing lane returns `None`. Saturating arithmetic clamps each lane independently. The last pixel in the example stops at 255.

## Choosing a width

Write `iN` for a signed integer and `uN` for an unsigned integer. The decimal width ranges from 1 to 65,535. Zero and leading zeros are invalid.

| Type | Minimum | Maximum |
| --- | --- | --- |
| `i1` | −1 | 0 |
| `u1` | 0 | 1 |
| `i7` | −64 | 63 |
| `u24` | 0 | 16,777,215 |
| `i65` | −18,446,744,073,709,551,616 | 18,446,744,073,709,551,615 |

Signed integers use two's complement. Literals must fit their contextual type and default to `i32`. Division truncates toward zero. A nonzero remainder has the sign of the dividend. Division and remainder both fail when the divisor is zero or when dividing the minimum signed value by negative one.

The [width example](../../examples/integer_widths.eidos) applies a width-polymorphic function to a 24-bit value.

```eidos
twice :: UInt(n) -> UInt(n) {
    (x) => x + x,
}

sample :: u24 -> (u24, Option(u24), u24) {
    (x) => (twice(x), checkedAdd(x, x), saturatingAdd(x, x)),
}
```

Doubling 8,388,608 exceeds `u24` by one, so `sample(8388608)` returns `(0, None, 16777215)`. The same program squares 2 to the power of 128 using `u257`. Compare the interpreter and native results with these commands.

```powershell
cargo run --locked -- interpret examples/integer_widths.eidos
cargo run --locked -- run examples/integer_widths.eidos
```

A generic literal must fit every permitted width. `UInt(n)` admits `x + 1` because even `u1` can represent one. The same expression is invalid for unconstrained `Int(n)` because `i1` represents only negative one and zero.

Width determines range. Alignment also affects array stride. Only ABI-compatible integer types can cross the C interface directly. Integer SIMD lanes have widths of 8, 16, 32 or 64 bits.

`isize` and `usize` use the target's pointer width. `Integer(a)` and `Floating(a)` allow the respective scalar and vector operations. A user protocol with the same name follows normal scope rules and cannot add built-in arithmetic to new types.

## Converting integers

The [byte conversion example](../../examples/integer_bytes.eidos) parses `1193046` as `u24`, writes the big-endian bytes `[18, 52, 86]` and reads the value back. Converting it to `u8` illustrates three narrowing policies.

| Function | Rule | Result |
| --- | --- | --- |
| `Int.checkedCast` | Require exact representation in the target type. | `None` |
| `Int.wrapCast` | Keep low bits on narrowing. On widening, extend according to source signedness before interpreting the target bits. | `86` |
| `Int.saturatingCast` | Clamp to the nearest target bound. | `255` |

The result type determines the integer type of `Int.minValue()` and `Int.maxValue()`. `Int.width(x)` returns the number of value bits as `usize`. `Int.bitAnd`, `Int.bitOr`, `Int.bitXor` and `Int.bitNot` operate only within that width.

`Int.shiftLeft(x, n)` and `Int.shiftRight(x, n)` take a `usize` count. A left shift drops high bits and fills with zeros. A right shift fills with zeros for unsigned integers and the sign bit for signed integers. At or beyond the width, right-shifting a negative value produces negative one. All other cases produce zero.

## Parsing and byte order

`Int.toBytesLE` and `Int.toBytesBE` use little-endian and big-endian order respectively. Round the width up to whole bytes. Unused high bits are zero, so negative one as `i9` becomes `[1, 255]` in big-endian order. `Int.fromBytesLE` and `Int.fromBytesBE` return `None` for a wrong length or nonzero padding.

`Int.parse` accepts ASCII decimal digits, leading zeros and an initial plus. Only signed types accept a minus sign. Errors identify the first invalid UTF-8 byte offset from zero. `parseInt` returns `Option(i32)`.

| Input and type | Result | Reason |
| --- | --- | --- |
| `"-64"` as `i7` | `Ok(-64)` | Lower bound. |
| `""` as `i7` | `Err(Int.EmptyInput)` | Empty input. |
| `"+"` as `i7` | `Err(Int.InvalidDigit(1))` | Missing digit after sign. |
| `"1 "` as `u24` | `Err(Int.InvalidDigit(1))` | Unexpected space. |
| `"64"` as `i7` | `Err(Int.Overflow(1))` | The second digit takes the value above 63. |
| `"-0"` as `u24` | `Err(Int.NegativeUnsigned)` | Unsigned target with a minus sign. |

`Serialize` writes every decimal digit. [Tests](../../tests/semantics.rs) cover records containing `u257` arrays. A JSON consumer that converts those numbers to floating point can lose precision.

## Native implementation

The [runtime](../../runtime/integer.rs) processes little-endian 32-bit words and handles a partial high word separately. Comparisons mask padding. External byte conversion still validates it.

Both native backends perform software division on magnitudes and restore signs afterward. For a one-word divisor the runtime divides from the high word downward. For a wider divisor it normalizes the top bit to bit 31, estimates each quotient digit from two high dividend words, corrects overestimates and shifts the remainder back. It reuses caller-provided buffers.

The [widest division test](../../tests/fixtures/wide_division.eidos) checks signed remainders and reconstruction. The [layout test](../../tests/fixtures/integer_layout.eidos) reads fields of different widths across module boundaries.

### Verify every width

The [verification script](../../tests/integers/verify.py) calls the [native runtime](../../runtime/format.rs) through its C interface and uses Python integers as an independent reference. It sets padding bits and checks both signs at every width. The cases cover division and remainder, wrapped and saturated products, wrapped addition, saturated subtraction, zero divisors, minimum divided by negative one and overflow flags.

The Windows x86_64 reference run covered 786,420 calls over 131,070 types. The script uses a fixed seed and samples inputs for each type. The [integer tests](../../tests/integers.rs) exhaust all input pairs for widths 1 through 8.

```powershell
New-Item -ItemType Directory -Path target -Force | Out-Null
rustc --edition=2024 --crate-name=eidos_format --crate-type=cdylib -Cpanic=abort -Copt-level=s -Ccodegen-units=1 -Clto=fat -o target/wide-verify.dll runtime/format.rs
if ($LASTEXITCODE) { throw "Cannot build the native runtime" }
python -B tests/integers/verify.py target/wide-verify.dll
cargo test --locked --test integers
```

## Integers that grow at runtime

Use [`BigInt.BigInt`](../../stdlib/bigint.eidos) when a fixed width is impractical. The [example](../../examples/bigint.eidos) multiplies, divides and serializes large signed values.

`BigInt.parse` accepts signed decimal text and follows `Int.ParseError` conventions for syntax and byte offsets. It removes leading zeros and normalizes negative zero. `BigInt.toText` and `serialize` preserve all significant digits.

| Function | Behavior |
| --- | --- |
| `BigInt.fromInt(x)` | Convert a fixed-width integer exactly. |
| `BigInt.checkedCast(x)` | Return `None` outside the target range. |
| `BigInt.wrapCast(x)` | Wrap at the target width. |
| `BigInt.saturatingCast(x)` | Clamp to the target range. |
| `BigInt.compare(x, y)` | Return -1, 0 or 1 for less than, equal or greater than. |
| `BigInt.add`, `BigInt.subtract` and `BigInt.multiply` | Compute the exact sum, difference or product. |
| `BigInt.divRem(x, y)` | Return a quotient truncated toward zero and a remainder with the dividend's sign or zero. |

`BigInt.divide` returns only the quotient and `BigInt.remainder` only the remainder. All three operations return `Err(BigInt.DivisionByZero)` for a zero divisor.

[Long division](../../stdlib/bigint.eidos) uses base one billion. A single-digit divisor fits each step into a `u64` calculation. Otherwise the algorithm scales both operands until the divisor's leading digit is at least half the base. It estimates the quotient from the two leading dividend digits, corrects overestimates using the full divisor and rescales the remainder.

## Decimal precision

[Decimal](../../stdlib/decimal.eidos) stores a signed `BigInt.BigInt` coefficient and a `usize` scale. `"1.2300"` has coefficient 12300 and scale 4. Serialization preserves the trailing zeros. `Decimal.compare` aligns scales, so `1.23` and `1.2300` compare equal.

`Decimal.parse` accepts an optional sign, digits and an optional fractional part. A decimal point requires digits on both sides. Whitespace and exponents are invalid. `InvalidDigit` reports a zero-based UTF-8 byte offset. A lone sign or trailing point places the error at end of input.

Run the [decimal example](../../examples/decimal.eidos) to compare the rounding policies.

```powershell
cargo run --locked -- run examples/decimal.eidos
```

`Decimal.divide` and `Decimal.rescale` take a target scale. `Decimal.roundSignificant` leaves values alone when they already fit. At two significant digits, `HalfEven` rounds `-0.000125` to `-0.00012` and `12345` to `12000`.

| Rounding mode | Inexact result |
| --- | --- |
| `Decimal.TowardZero` | Round toward zero. |
| `Decimal.AwayFromZero` | Round away from zero. |
| `Decimal.Floor` | Round toward negative infinity. |
| `Decimal.Ceiling` | Round toward positive infinity. |
| `Decimal.HalfUp` | Round to nearest, breaking ties away from zero. |
| `Decimal.HalfDown` | Round to nearest, breaking ties toward zero. |
| `Decimal.HalfEven` | Round to nearest, breaking ties toward the even digit. |
| `Decimal.Exact` | Return `Err(Decimal.Inexact)`. |

`Decimal.toBigInt` and `Decimal.toInt` round to an integer first. The latter can return `Err(Decimal.Overflow)`. Other errors include `DivisionByZero`, `ZeroPrecision` and `ScaleOverflow`. Available memory limits practical precision.

## Floating-point rounding

`x * y + z` rounds twice. `fma(x, y, z)` rounds only the final result for `f32`, `f64` and their vector types. A target without fused instructions may use the system math library.

The [LLVM backend](../../src/llvm/arithmetic.rs) preserves this distinction. [Semantic tests](../../tests/semantics.rs) compare the interpreter, compile-time evaluator and native code. A separate [C reference](../../tests/fixtures/arithmetic.c) checks all pairs of 8-bit inputs.

## Boundary cases

The [math module](../../stdlib/math.eidos) includes these integer operations.

| Function | Result |
| --- | --- |
| `Int.checkedAbs` | Return `None` for an unrepresentable magnitude. |
| `Int.gcd` and `Int.lcm` | Nonnegative results, `Some(0)` for two zeros and `None` on overflow. |
| `Int.pow` and `Int.checkedPow` | Take a `usize` exponent. The first wraps and the second returns `None` on overflow. The checked zeroth power of `i1` is `None` because one does not fit. |
| `Int.sqrt` | Return `None` for negative input, otherwise the integer square root. |

`Ord.min` and `Ord.max` preserve NaN. `Ord.clamp(lo, hi, x)` clamps to a closed interval. Reversed bounds or a NaN argument return `None`.
