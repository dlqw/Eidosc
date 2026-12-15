use eidosc::{Build, Emit};
use std::process::Command;

#[test]
fn cross_target_saturating_and_fused_vectors_use_native_instructions() {
    let dir = tempfile::tempdir().unwrap();
    let integers = "
        @requireSimd @noalloc pub clamp :: Simd(i16,8) -> Simd(i16,8) -> Simd(i16,8) {
            (x,y) => saturatingAdd(x,y)
        }
        @requireSimd @noalloc pub floorSub :: Simd(u8,16) -> Simd(u8,16) -> Simd(u8,16) {
            (x,y) => saturatingSub(x,y)
        }";
    let fused="
        @requireSimd @noalloc pub fused :: Simd(f32,4) -> Simd(f32,4) -> Simd(f32,4) -> Simd(f32,4) {
            (a,b,c) => fma(a,b,c)
        }";
    for target in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"] {
        let src = if target.starts_with("aarch64") {
            format!("{integers}{fused}")
        } else {
            integers.into()
        };
        let unit = eidosc::CheckedProgram::analyze(&src)
            .unwrap()
            .compile_llvm(None, Some(target))
            .unwrap();
        assert!(unit.source.contains("@llvm.sadd.sat.v8i16"));
        assert!(unit.source.contains("@llvm.usub.sat.v16i8"));
        let cfg = Build {
            emit: Emit::Object,
            output: dir.path().join("numeric.o"),
            native_cpu: false,
            scalar: false,
            links: vec![],
        };
        cfg.write_llvm(&unit).unwrap();
    }
}

#[test]
fn exhaustive_eight_bit_arithmetic_matches_wide_c_reference() {
    use std::fmt::Write;
    let mut source = String::from(
        "extern \"C\" verify_arithmetic: () ->{FFI} i32;
         verify :: () => unsafe { verify_arithmetic() };\n",
    );
    for (ty, record, prefix) in [("i8", "Signed", "signed"), ("u8", "Unsigned", "unsigned")] {
        writeln!(
            source,
            "@repr(C) pub {record} :: union {{ {record}({ty},{ty},{ty}) }}"
        )
        .unwrap();
        for op in ["Add", "Sub", "Mul"] {
            writeln!(
                source,
                "@export @noalloc pub {prefix}{op} :: {ty} -> {ty} -> {record} {{
                (x,y) => {{
                    result := checked{op}(x,y);
                    {record}(result orelse 0, result orelse 1, saturating{op}(x,y))
                }}
            }}"
            )
            .unwrap();
        }
    }
    verify_with_c(&source, "tests/fixtures/arithmetic.c");
}

#[test]
fn direct_vector_rounding_matches_c_scalar_bits() {
    let source = concat!(
        include_str!("../examples/simd.eidos"),
        "\n",
        include_str!("fixtures/rounding.eidos")
    );
    verify_with_c(source, "tests/fixtures/rounding.c");
}

fn verify_with_c(source: &str, fixture: &str) {
    let dir = tempfile::tempdir().unwrap();
    let obj = dir.path().join("oracle.o");
    let status = Command::new(std::env::var_os("CLANG").unwrap_or_else(|| "clang".into()))
        .args(["-std=c11", "-ffp-contract=off", "-c", fixture, "-o"])
        .arg(&obj)
        .status()
        .unwrap();
    assert!(status.success());
    let unit = eidosc::CheckedProgram::analyze(source)
        .unwrap()
        .compile_llvm(Some("verify"), None)
        .unwrap();
    let path = dir
        .path()
        .join("rounding")
        .with_extension(Emit::Exe.extension());
    Build {
        emit: Emit::Exe,
        output: path.clone(),
        native_cpu: false,
        scalar: false,
        links: vec![obj],
    }
    .write_llvm(&unit)
    .unwrap();
    let output = Command::new(path).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "1",
        "{output:?}"
    );
}

#[test]
fn vector_lane_rounding_matches_scalars() {
    let source = include_str!("../examples/simd.eidos");
    let mut unit = eidosc::compile(source, None).unwrap();
    // Supply bit-exact operands that are awkward to express as decimal literals.
    unit.source.push_str(
        r#"
 fn main(){
   let cases=[
     ([0.0f32,-0.0,f32::INFINITY,f32::NEG_INFINITY], 1.0, -0.0),
     ([f32::NAN,f32::MAX,f32::MIN_POSITIVE,f32::from_bits(1)], 0.0, -1.0),
     ([1.0-f32::EPSILON,1.0,2.0,3.0], 1.0+f32::EPSILON,-1.0),
   ];
   for (values,gain,bias) in std::hint::black_box(cases){
     let actual=ed_affine4(gain,bias,Simd(values)).0;
     for (x,y) in values.into_iter().zip(actual){
        let expected=std::hint::black_box(x*gain)+bias;
        assert!(expected.is_nan()&&y.is_nan() || expected.to_bits()==y.to_bits());
     }
   }
 }
 "#,
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir
        .path()
        .join("rounding")
        .with_extension(Emit::Exe.extension());
    Build {
        emit: Emit::Exe,
        output: path.clone(),
        native_cpu: false,
        scalar: false,
        links: vec![],
    }
    .write(&unit)
    .unwrap();
    assert!(Command::new(path).status().unwrap().success());
}
