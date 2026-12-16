#[path = "../runtime/deflate.rs"]
mod deflate;
#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn constants_and_both_native_backends() {
    for output in outputs(include_str!("../examples/compression.eidos")) {
        assert_eq!(output, "(Ok(true), Ok(true))");
    }
}

#[test]
fn structured_errors_and_empty_inputs() {
    let source = r#"
        check :: Compression.Format -> Result(Compression.Error, bool) {
            (format) => {
                coded := Compression.compress(format, [])?;
                plain := Compression.decompress(format, 0, coded)?;
                Ok(Array.size(plain) == 0)
            },
        }
        main :: () {
            (check(Compression.Deflate), check(Compression.Zlib), check(Compression.Gzip),
            Compression.decompress(Compression.Deflate, 0, [3]) == Err(Compression.At(1,Compression.Truncated)),
            Compression.decompress(Compression.Gzip, 0, [0,0,0,0,0,0,0,0,0,0]) == Err(Compression.At(0,Compression.InvalidHeader)),
            Compression.decompress(Compression.Zlib, 0, [120,32]) == Err(Compression.At(1,Compression.UnsupportedDictionary)),
            Compression.decompress(Compression.Deflate, 0, [7]) == Err(Compression.At(0,Compression.InvalidBlock)),
            Compression.decompress(Compression.Deflate, 0, [253,0,0]) == Err(Compression.At(2,Compression.InvalidTree)),
            Compression.decompress(Compression.Deflate, 10, [3,2,0]) == Err(Compression.At(1,Compression.InvalidDistance)),
            Compression.decompress(Compression.Deflate, 0, [1,1,0,254,255,42]) == Err(Compression.At(5,Compression.OutputLimit)),
            Compression.decompress(Compression.Deflate, 0, [3,0,1]) == Err(Compression.At(2,Compression.TrailingInput)))
        }
    "#;
    for output in outputs(source) {
        assert_eq!(
            output,
            format!("(Ok(true), Ok(true), Ok(true), {})", ["true"; 8].join(", "))
        );
    }
}

fn codec(mode: i32, input: &[u8], limit: usize) -> Result<Vec<u8>, deflate::Failure> {
    let mut out = vec![0; deflate::plan(mode, input, limit)?];
    deflate::run(mode, input, &mut out)?;
    Ok(out)
}

#[test]
fn malformed_blocks_and_member_limits() {
    let data = vec![42; 131072];
    let first = codec(2, &data, usize::MAX).unwrap();
    let stream = first.repeat(2);
    assert_eq!(codec(5, &stream, data.len() * 2).unwrap(), data.repeat(2));
    assert_eq!(codec(5, &stream, data.len() * 2 - 1).unwrap_err().0, 7);
    for end in 0..first.len() {
        assert!(codec(5, &first[..end], data.len()).is_err());
    }
    let mut seed = 42u64;
    for n in 0..10000 {
        let mut bytes = vec![0; n % 128];
        for b in &mut bytes {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            *b = (seed >> 56) as u8;
        }
        let _ = codec(3, &bytes, 4096);
        let mode = n as i32 % 3;
        let coded = codec(mode, &bytes, usize::MAX).unwrap();
        assert_eq!(codec(mode + 3, &coded, bytes.len()).unwrap(), bytes);
    }
}
