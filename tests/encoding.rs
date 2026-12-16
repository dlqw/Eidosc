#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn byte_encodings_in_constants_and_native_code() {
    for output in outputs(include_str!("../examples/encoding.eidos")) {
        let result = r#"Ok(("%E6%B5%B7%20%2B%2F", true, Some("foobar"), true))"#;
        assert_eq!(output, format!("({result}, {result})"));
    }
}

#[test]
fn every_byte_and_rfc4648_examples() {
    let source = r#"
        check :: Encoding.Alphabet -> Array(u8) -> Text -> bool {
            (alphabet, xs, s) => Encoding.encode(alphabet, xs) == s && Encoding.decode(alphabet,s) == Ok(xs),
        }
        main :: () {
            xs := range(0,256).map(n => Int.wrapCast(n));
            abc := Text.bytes("foobar");
            (check(Encoding.Base16,abc,"666F6F626172"),
             check(Encoding.Base32,abc,"MZXW6YTBOI======"),
             check(Encoding.Base64,abc,"Zm9vYmFy"),
             check(Encoding.Base64Url,[251,255],"-_8"),
             check(Encoding.Base32,[],""),check(Encoding.Base64,[],""),
             check(Encoding.Base64,Text.bytes("f"),"Zg=="),
             check(Encoding.Base64,Text.bytes("fo"),"Zm8="),
             check(Encoding.Base32,Text.bytes("fo"),"MZXQ===="),
             check(Encoding.Base16,xs,"000102030405060708090A0B0C0D0E0F101112131415161718191A1B1C1D1E1F202122232425262728292A2B2C2D2E2F303132333435363738393A3B3C3D3E3F404142434445464748494A4B4C4D4E4F505152535455565758595A5B5C5D5E5F606162636465666768696A6B6C6D6E6F707172737475767778797A7B7C7D7E7F808182838485868788898A8B8C8D8E8F909192939495969798999A9B9C9D9E9FA0A1A2A3A4A5A6A7A8A9AAABACADAEAFB0B1B2B3B4B5B6B7B8B9BABBBCBDBEBFC0C1C2C3C4C5C6C7C8C9CACBCCCDCECFD0D1D2D3D4D5D6D7D8D9DADBDCDDDEDFE0E1E2E3E4E5E6E7E8E9EAEBECEDEEEFF0F1F2F3F4F5F6F7F8F9FAFBFCFDFEFF"),
             check(Encoding.Base32,xs,"AAAQEAYEAUDAOCAJBIFQYDIOB4IBCEQTCQKRMFYYDENBWHA5DYPSAIJCEMSCKJRHFAUSUKZMFUXC6MBRGIZTINJWG44DSOR3HQ6T4P2AIFBEGRCFIZDUQSKKJNGE2TSPKBIVEU2UKVLFOWCZLJNVYXK6L5QGCYTDMRSWMZ3INFVGW3DNNZXXA4LSON2HK5TXPB4XU634PV7H7AEBQKBYJBMGQ6EITCULRSGY5D4QSGJJHFEVS2LZRGM2TOOJ3HU7UCQ2FI5EUWTKPKFJVKV2ZLNOV6YLDMVTWS23NN5YXG5LXPF5X274BQOCYPCMLRWHZDE4VS6MZXHM7UGR2LJ5JVOW27MNTWW33TO55X7A4HROHZHF43T6R2PK5PWO33XP6DY7F47U6X3PP6HZ7L57Z7P674======"),
             check(Encoding.Base64,xs,"AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMzQ1Njc4OTo7PD0+P0BBQkNERUZHSElKS0xNTk9QUVJTVFVWV1hZWltcXV5fYGFiY2RlZmdoaWprbG1ub3BxcnN0dXZ3eHl6e3x9fn+AgYKDhIWGh4iJiouMjY6PkJGSk5SVlpeYmZqbnJ2en6ChoqOkpaanqKmqq6ytrq+wsbKztLW2t7i5uru8vb6/wMHCw8TFxsfIycrLzM3Oz9DR0tPU1dbX2Nna29zd3t/g4eLj5OXm5+jp6uvs7e7v8PHy8/T19vf4+fr7/P3+/w=="),
             check(Encoding.Base64Url,xs,"AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMzQ1Njc4OTo7PD0-P0BBQkNERUZHSElKS0xNTk9QUVJTVFVWV1hZWltcXV5fYGFiY2RlZmdoaWprbG1ub3BxcnN0dXZ3eHl6e3x9fn-AgYKDhIWGh4iJiouMjY6PkJGSk5SVlpeYmZqbnJ2en6ChoqOkpaanqKmqq6ytrq-wsbKztLW2t7i5uru8vb6_wMHCw8TFxsfIycrLzM3Oz9DR0tPU1dbX2Nna29zd3t_g4eLj5OXm5-jp6uvs7e7v8PHy8_T19vf4-fr7_P3-_w"),
             Encoding.percentDecode(Encoding.percentEncode(xs)) == Ok(xs),
             Encoding.percentDecode("+%00") == Ok([43,0]))
        }
    "#;
    for output in outputs(source) {
        assert_eq!(output, format!("({})", ["true"; 15].join(", ")));
    }
}

#[test]
fn padding_surrogates_and_error_offsets() {
    let source = r#"
        main :: () {
            x := Encoding.utf16BE("A😀");
            y := Encoding.utf16LE("A😀");
            (x == [0,65,216,61,222,0], y == [65,0,61,216,0,222],
             Encoding.fromUtf16BE(x) == Ok("A😀"),
             Encoding.fromUtf16BE([0,65,216,0]) == Err(Encoding.At(2,Encoding.InvalidSurrogate)),
             Encoding.fromUtf16LE([0,0,1]) == Err(Encoding.At(2,Encoding.InvalidLength)),
             Encoding.decode(Encoding.Base64,"Zh==") == Err(Encoding.At(1,Encoding.NonZeroPadBits)),
             Encoding.decode(Encoding.Base32,"MZ======") == Err(Encoding.At(1,Encoding.NonZeroPadBits)),
             Encoding.decode(Encoding.Base64,"Zg=A") == Err(Encoding.At(3,Encoding.InvalidPadding)),
             Encoding.decode(Encoding.Base64,"Zg") == Err(Encoding.At(2,Encoding.InvalidPadding)),
             Encoding.decode(Encoding.Base64Url,"Zg==") == Err(Encoding.At(2,Encoding.InvalidPadding)),
             Encoding.decode(Encoding.Base16,"FFF") == Err(Encoding.At(3,Encoding.InvalidLength)),
             Encoding.decode(Encoding.Base16,"ff") == Ok([255]),
             Encoding.decode(Encoding.Base64,"abc ") == Err(Encoding.At(3,Encoding.InvalidCharacter)),
             Encoding.percentDecode("海%0z") == Err(Encoding.At(5,Encoding.InvalidCharacter)),
             Encoding.percentDecode("a%0") == Err(Encoding.At(1,Encoding.InvalidLength)))
        }
    "#;
    for output in outputs(source) {
        assert_eq!(output, format!("({})", ["true"; 15].join(", ")));
    }
}
