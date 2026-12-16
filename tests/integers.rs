use eidosc::{check, interpret};

#[test]
fn signed_unsigned_and_evaluation() {
    let s = "
    next :: u24 -> u24 { (x) => x + 1 }
    min :: i7 -> i7 { (x) => x - 1 }
    wide :: u257 -> u257 { (a) => a * a }
    main :: () => (next(16777215), min(-64), @eval(wide(340282366920938463463374607431768211456)), wide(340282366920938463463374607431768211456));";
    let square = "115792089237316195423570985008687907853269984665640564039457584007913129639936";
    assert_eq!(
        interpret(s, "main").unwrap().trim(),
        format!("(0, 63, {square}, {square})")
    );
}

#[test]
fn symbolic_width() {
    let s = "
    twice :: UInt(n) -> UInt(n) { (x) => x + x }
    f :: UInt(7) -> u7 { (x) => twice(x) }
    main :: () => f(100);";
    assert_eq!(interpret(s, "main").unwrap().trim(), "72");
}

#[test]
fn malformed_width_is_never_a_quantifier() {
    for name in ["i0", "u0", "i07", "u65536", "i99999999999999999999999"] {
        let err = check(&format!("f :: {name} -> {name} {{ (x) => x }}")).unwrap_err();
        assert_eq!(err.code, "E301", "{err:?}");
        assert!(err.message.contains("width"), "{err:?}");
    }
}

#[test]
fn bounds_do_not_depend_on_the_host_integer_size() {
    use num_bigint::BigInt;
    for bits in [
        1, 2, 3, 7, 8, 15, 24, 31, 63, 64, 65, 127, 128, 129, 257, 4096, 65535,
    ] {
        let power = BigInt::from(1) << bits as usize;
        let half = &power >> 1usize;
        let source = format!(
            "f :: () -> (i{bits},i{bits},u{bits}) {{ () => ({},{},{}) }}",
            -&half,
            &half - 1,
            &power - 1
        );
        check(&source).unwrap();
        for (prefix, invalid) in [
            ('i', -&half - 1),
            ('i', half),
            ('u', power),
            ('u', BigInt::from(-1)),
        ] {
            let err =
                check(&format!("f :: () -> {prefix}{bits} {{ () => {invalid} }}")).unwrap_err();
            assert_eq!(err.code, "E202", "{err:?}");
        }
    }
}

#[test]
fn named_and_symbolic_integer_widths_are_injective() {
    for bad in [
        "bad :: i7 -> u7 { (x) => x }",
        "bad :: UInt(7) -> u8 { (x) => x }",
        "bad :: Int(n) -> UInt(n) { (x) => x }",
        "bad :: Int(n) -> Int(m) { (x) => x }",
        "bad :: UInt(65536) -> () { (_) => () }",
        "bad :: UInt(0) -> () { (_) => () }",
        "bad :: Int(Text) -> () { (_) => () }",
        "extern \"C\" bad: u24 ->{FFI} i32;",
    ] {
        assert!(check(bad).is_err(), "{bad}");
    }
}

#[path = "../runtime/integer.rs"]
mod runtime;
use runtime::Width;

#[test]
fn exhaustive_small_integer_runtime() {
    for bits in 1..=8 {
        let modulus = 1i32 << bits;
        for signed in [false, true] {
            let width = Width { bits, signed };
            let lo = if signed { -modulus / 2 } else { 0 };
            let hi = lo + modulus - 1;
            let encode = |v: i32| [(v & (modulus - 1)) as u8];
            for a in lo..=hi {
                let mut parsed = [255];
                width.parse(a.to_string().as_bytes(), &mut parsed).unwrap();
                assert_eq!(parsed, encode(a));
                for b in lo..=hi {
                    let (x, y) = (encode(a), encode(b));
                    assert_eq!(width.compare(&x, &y), a.cmp(&b));
                    for (op, v) in [(b'+', a + b), (b'-', a - b), (b'*', a * b)] {
                        let mut result = [0];
                        let ov = width.arithmetic(
                            op,
                            false,
                            &mut encode(a),
                            &mut encode(b),
                            &mut result,
                        );
                        assert_eq!(ov, !(lo..=hi).contains(&v));
                        assert_eq!(result, encode(v));
                        width.arithmetic(op, true, &mut encode(a), &mut encode(b), &mut result);
                        assert_eq!(result, encode(v.clamp(lo, hi)));
                    }
                    let (mut q, mut r) = ([0], [0]);
                    let ok = width.divide(&mut encode(a), &mut encode(b), &mut q, &mut r);
                    assert_eq!(ok, b != 0 && !(signed && a == lo && b == -1));
                    if ok {
                        assert_eq!((q, r), (encode(a / b), encode(a % b)));
                    }
                }
            }
        }
    }
}

#[test]
fn wide_integer_runtime_matches_bigint() {
    use num_bigint::{BigInt, Sign};
    let mut state = 0xa39b582ef032ad91u64;
    for bits in [
        9usize, 15, 24, 33, 63, 65, 72, 127, 128, 129, 257, 511, 1025, 4096,
    ] {
        let modulus = BigInt::from(1) << bits;
        for signed in [false, true] {
            let w = Width { bits, signed };
            let lo = if signed {
                -(&modulus >> 1usize)
            } else {
                0.into()
            };
            let hi = &lo + &modulus - 1;
            let bytes = bits.div_ceil(8);
            let decode = |v: &[u8]| {
                let x = BigInt::from_bytes_le(Sign::Plus, v);
                if x > hi { x - &modulus } else { x }
            };
            let mut sample = || {
                let mut data = vec![0; bytes];
                for x in &mut data {
                    state ^= state << 13;
                    state ^= state >> 7;
                    state ^= state << 17;
                    *x = state as u8;
                }
                w.trim(&mut data);
                data
            };
            for trial in 0..if bits > 1000 { 4 } else { 48 } {
                let (x, mut y) = (sample(), sample());
                // Exercise both single-word factors and partially filled
                // multi-word divisors at every possible byte alignment.
                if trial % 3 != 2 {
                    let used = 1 + (trial * 13) % bytes;
                    y[used..].fill(0);
                }
                let (a, b) = (decode(&x), decode(&y));
                let mut printed = Vec::new();
                w.decimal(&mut x.clone(), |byte| printed.push(byte));
                assert_eq!(printed, a.to_string().as_bytes());
                let mut parsed = vec![255; bytes];
                w.parse(&printed, &mut parsed).unwrap();
                assert_eq!(parsed, x);
                assert_eq!(w.compare(&x, &y), a.cmp(&b));
                for (op, v) in [(b'+', &a + &b), (b'-', &a - &b), (b'*', &a * &b)] {
                    let mut out = vec![0; bytes];
                    let overflow =
                        w.arithmetic(op, false, &mut x.clone(), &mut y.clone(), &mut out);
                    assert_eq!(overflow, v < lo || v > hi);
                    let wrapped = ((&v - &lo) % &modulus + &modulus) % &modulus + &lo;
                    assert_eq!(decode(&out), wrapped);
                    w.arithmetic(op, true, &mut x.clone(), &mut y.clone(), &mut out);
                    assert_eq!(decode(&out), v.clamp(lo.clone(), hi.clone()));
                }
                let (mut q, mut r) = (vec![0; bytes], vec![0; bytes]);
                let valid = w.divide(&mut x.clone(), &mut y.clone(), &mut q, &mut r);
                assert_eq!(
                    valid,
                    b != BigInt::from(0) && !(a == lo && b == BigInt::from(-1))
                );
                if valid {
                    assert_eq!((decode(&q), decode(&r)), (&a / &b, &a % &b));
                }
            }
        }
    }
}

#[test]
fn normalized_division_handles_partial_words_and_trial_digit_corrections() {
    use num_bigint::{BigInt, Sign};
    let verify = |bits: usize, signed: bool, a: &BigInt, b: &BigInt| {
        let width = Width { bits, signed };
        let size = bits.div_ceil(8);
        let modulus = BigInt::from(1) << bits;
        let encode = |n: &BigInt| {
            let mut bytes = ((n + &modulus) % &modulus).to_bytes_le().1;
            bytes.resize(size, 0);
            bytes
        };
        let (mut x, mut y) = (encode(a), encode(b));
        let mut padding = vec![255; size];
        width.trim(&mut padding);
        x[size - 1] |= !padding[size - 1];
        assert_eq!(width.compare(&x, &y), a.cmp(b));
        y[size - 1] |= !padding[size - 1];
        let (mut q, mut r) = (vec![255; size], vec![255; size]);
        assert!(width.divide(&mut x, &mut y, &mut q, &mut r));
        assert_eq!(q, encode(&(a / b)), "quotient at {bits} bits");
        assert_eq!(r, encode(&(a % b)), "remainder at {bits} bits");
    };
    let base = BigInt::from(1u64 << 32);
    for shift in 0..32usize {
        let head = BigInt::from(1) << shift;
        let b = (&head + 1u32) * &base - 1u32;
        for digit in [1u32, 1 << 31, u32::MAX - 1, u32::MAX] {
            // With head = 2^31 and digit = 2^32 - 2 the estimate
            // overshoots the exact quotient by two on the -1 case.
            for delta in [-1, 0, 1] {
                let a: BigInt = &b * digit + delta;
                verify(97, false, &a, &b);
                verify(99, true, &(-&a), &b);
                verify(99, true, &a, &(-&b));
                verify(99, true, &(-&a), &(-&b));
            }
        }
    }
    for bits in [33usize, 63, 65, 73, 95, 129, 257, 4097, 65535] {
        let a = (BigInt::from(1) << bits) - 1u32;
        for b in [
            1u32.into(),
            u32::MAX.into(),
            &base + 1u32,
            &a >> (bits / 2),
            &a - 1u32,
            a.clone(),
        ] {
            verify(bits, false, &a, &b);
            verify(bits, false, &b, &a);
        }
        let mut bytes = vec![0; bits.div_ceil(8)];
        let width = Width {
            bits,
            signed: false,
        };
        let decimal = a.to_string();
        width.parse(decimal.as_bytes(), &mut bytes).unwrap();
        assert_eq!(BigInt::from_bytes_le(Sign::Plus, &bytes), a);
        let mut printed = Vec::new();
        width.decimal(&mut bytes, |c| printed.push(c));
        assert_eq!(printed, decimal.as_bytes());
        let mut factor = vec![0; bytes.len()];
        factor[..4].fill(255);
        let mut result = vec![255; bytes.len()];
        assert!(width.arithmetic(
            b'*',
            false,
            &mut vec![255; bytes.len()],
            &mut factor,
            &mut result
        ));
        assert_eq!(
            BigInt::from_bytes_le(Sign::Plus, &result),
            &a - (u32::MAX - 1)
        );
        let bad = format!("+000000000{decimal}0x");
        assert_eq!(
            width.parse(bad.as_bytes(), &mut bytes),
            Err(runtime::ParseError::Overflow(bad.len() - 2))
        );
    }
}

#[test]
fn scalar_operators_reject_incompatible_domains_and_implicit_count_conversions() {
    for source in [
        "bad :: bool -> bool { (x) => Int.bitNot(x) }",
        "bad :: f32 -> u8 { (x) => Int.wrapCast(x) }",
        "bad :: Text -> Result(Int.ParseError, f32) { (s) => Int.parse(s) }",
        "@noalloc bad :: i7 -> Array(u8) { (x) => Int.toBytesLE(x) }",
        "bad :: i7 -> f64 { (x) => Int.saturatingCast(x) }",
        "bad :: i7 -> Option(bool) { (x) => Int.checkedCast(x) }",
        "bad :: i7 -> i7 { (x) => Int.shiftRight(x,-1) }",
        "bad :: u24 -> i32 -> u24 { (x,n) => Int.shiftLeft(x,n) }",
        "bad :: u8 -> i8 -> u8 { (x,y) => Int.bitXor(x,y) }",
        "bad :: Simd(i8,4) -> usize { (x) => Int.width(x) }",
        "bad :: Array(u8) -> Option(Text) { (x) => Int.fromBytesBE(x) }",
        "bad :: a -> a where Integer(a) { (x) => Int.bitNot(x) }",
        "bad :: u7 -> u7 { (x) => Int.bitOr(x,true) }",
    ] {
        assert!(check(source).is_err(), "{source}");
    }
}

#[test]
fn scalar_shifts_and_casts_match_the_mathematical_ranges() {
    use num_bigint::{BigInt, Sign};
    let one = BigInt::from(1);
    for bits in [
        1usize, 2, 7, 8, 9, 15, 16, 17, 24, 31, 32, 63, 64, 65, 127, 128, 129, 257, 1023,
    ] {
        for signed in [false, true] {
            let w = Width { bits, signed };
            let modulus = &one << bits;
            let lo = if signed {
                -(&modulus >> 1usize)
            } else {
                0.into()
            };
            let hi = &lo + &modulus - 1u32;
            for x in [
                lo.clone(),
                &lo + 1u32,
                hi.clone(),
                &hi - 1u32,
                BigInt::from(0),
            ] {
                let mut raw = (&x & (&modulus - 1u32)).to_bytes_le().1;
                raw.resize(bits.div_ceil(8), 0);
                for count in [0, 1, 6, 7, 8, 9, bits - 1, bits, bits + 1, usize::MAX] {
                    for right in [false, true] {
                        let mut data = vec![0; raw.len()];
                        w.shift(&raw, count, right, &mut data);
                        let n = count.min(bits);
                        let expected = if right { &x >> n } else { &x << n };
                        assert_eq!(
                            BigInt::from_bytes_le(Sign::Plus, &data),
                            expected & (&modulus - 1u32)
                        );
                    }
                }
                for n in [1, 7, 8, 9, 16, 23, 24, 64, 65, 128, 129, 257, bits] {
                    for signed in [false, true] {
                        let to = Width { bits: n, signed };
                        let low = if signed { -(&one << (n - 1)) } else { 0.into() };
                        let high = &low + (&one << n) - 1u32;
                        for sat in [false, true] {
                            let mut dest = vec![0; n.div_ceil(8)];
                            let fits = w.cast(&raw, to, &mut dest, sat);
                            assert_eq!(fits, x >= low && x <= high);
                            let expected = if sat {
                                x.clone().clamp(low.clone(), high.clone())
                            } else {
                                x.clone()
                            };
                            assert_eq!(
                                BigInt::from_bytes_le(Sign::Plus, &dest),
                                expected & ((&one << n) - 1u32)
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn scalar_parse_reports_the_first_out_of_range_byte() {
    use num_bigint::{BigInt, Sign};
    use runtime::ParseError::*;
    for bits in [
        1usize, 2, 7, 8, 9, 24, 32, 63, 64, 65, 128, 129, 257, 4096, 65535,
    ] {
        for signed in [false, true] {
            let w = Width { bits, signed };
            let modulus = BigInt::from(1) << bits;
            let low = if signed {
                -(&modulus >> 1usize)
            } else {
                BigInt::from(0)
            };
            let high = &low + &modulus - 1u32;
            let mut raw = vec![255; bits.div_ceil(8)];
            for value in [&low, &high] {
                w.parse(value.to_string().as_bytes(), &mut raw).unwrap();
                assert_eq!(
                    BigInt::from_bytes_le(Sign::Plus, &raw),
                    (value + &modulus) % &modulus
                );
            }
            for value in [&low - 1u32, &high + 1u32] {
                let s = value.to_string();
                let error = if !signed && s.starts_with('-') {
                    NegativeUnsigned
                } else {
                    Overflow(s.len() - 1)
                };
                assert_eq!(w.parse(s.as_bytes(), &mut raw), Err(error));
            }
            assert_eq!(w.parse(b"+00000x", &mut raw), Err(InvalidDigit(6)));
            assert_eq!(w.parse(b"", &mut raw), Err(EmptyInput));
            assert_eq!(w.parse(b"+", &mut raw), Err(InvalidDigit(1)));
        }
    }
}

#[test]
fn scalar_abi_and_vector_boundaries_require_explicit_conversion() {
    for width in ["i1", "i7", "u24", "i65", "u128", "u257", "u65535"] {
        for source in [
            format!(r#"extern "C" read: {width} ->{{FFI}} i32;"#),
            format!(r#"extern "C" read: i32 ->{{FFI}} {width};"#),
            format!("@repr(C) pub Record :: union {{ Record({width},u8) }}"),
        ] {
            assert_eq!(check(&source).unwrap_err().code, "E401", "{source}");
        }
        let err = check(&format!(
            "bad :: Simd({width},4) -> Simd({width},4) {{ (x) => x }}"
        ))
        .unwrap_err();
        assert_eq!(err.code, "E301");
        assert!(err.message.contains("SIMD"), "{err:?}");
    }
    check(
        r#"extern "C" read: u32 ->{FFI} i32;
    widen :: u24 -> u32 { (x) => Int.wrapCast(x) }
    narrow :: i32 -> Option(i7) { (x) => Int.checkedCast(x) }"#,
    )
    .unwrap();
}
