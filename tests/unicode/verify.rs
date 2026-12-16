//! Standalone verification against Unicode 17.0.0 conformance data.
#[path = "../../runtime/unicode_core.rs"]
mod ucd;

fn decode(points: &str) -> String {
    points
        .split_whitespace()
        .map(|s| char::from_u32(u32::from_str_radix(s, 16).unwrap()).unwrap())
        .collect()
}

fn main() {
    let root = std::path::PathBuf::from(std::env::args_os().nth(1).expect("UCD directory"));
    let mut checks = 0usize;
    for name in [
        "NormalizationTest.txt",
        "auxiliary/GraphemeBreakTest.txt",
        "CaseFolding.txt",
    ] {
        let data = std::fs::read_to_string(root.join(name)).unwrap();
        assert!(data.lines().next().unwrap().contains("17.0.0"));
        for (i, line) in data.lines().enumerate() {
            let data = line.split('#').next().unwrap().trim();
            if data.is_empty() || data.starts_with('@') {
                continue;
            }
            let mut verify = |mode, input: &str, expected: &str| {
                let mut work = vec![0; ucd::workspace(mode, input)];
                assert_eq!(
                    ucd::convert(mode, input, &mut work),
                    expected,
                    "{name} line {} mode {mode}",
                    i + 1
                );
                checks += 1;
            };
            match name {
                "NormalizationTest.txt" => {
                    let forms = data.split(';').take(5).map(decode).collect::<Vec<_>>();
                    for (j, s) in forms.iter().enumerate() {
                        verify(0, s, &forms[if j < 3 { 2 } else { 4 }]);
                        verify(1, s, &forms[if j < 3 { 1 } else { 3 }]);
                        verify(2, s, &forms[4]);
                        verify(3, s, &forms[3]);
                    }
                }
                "CaseFolding.txt" => {
                    let row = data.split(';').map(str::trim).collect::<Vec<_>>();
                    if matches!(row[1], "C" | "F") {
                        verify(4, &decode(row[0]), &decode(row[2]));
                    }
                }
                _ => {
                    let parts = data
                        .split('÷')
                        .map(|s| decode(&s.replace('×', " ")))
                        .filter(|x| !x.is_empty())
                        .collect::<Vec<_>>();
                    let input = parts.concat();
                    assert_eq!(
                        ucd::graphemes(&input).collect::<Vec<_>>(),
                        parts,
                        "{name} line {}",
                        i + 1
                    );
                    checks += 1;
                }
            }
        }
    }
    println!("{checks} Unicode conformance checks passed");
}
