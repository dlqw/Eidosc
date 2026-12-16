#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn dates_and_exact_decimals() {
    for result in outputs(include_str!("../examples/locale.eidos")) {
        let value =
            r#"Some(("-12,34,567.80", "-1\u{202f}234\u{202f}567,80", "2026/3/4", "3/4/26", true))"#;
        assert_eq!(result, format!("({value}, {value})"));
    }
}

#[test]
fn language_tags_digits_and_plural_operands() {
    let source = r#"
        main :: () {
            en := Locale.named("EN_us")?;
            ru := Locale.named("ru")?;
            ar := Locale.named("ar-EG")?;
            es := Locale.named("es-ES")?;
            pt := Locale.named("pt-PT")?;
            br := Locale.named("pt-BR")?;
            bn := Locale.named("bn")?;
            haw := Locale.named("haw")?;
            zh := Locale.named("zh-TW")?;
            date := Result.toOption(Calendar.date(7, 12, 4))?;
            one := Result.toOption(Decimal.parse("1.0"))?;
            huge := Result.toOption(Decimal.parse("1000000000000000000000000000000000000000000000000000000000000000000000021"))?;
            Some((
                Option.isNone(Locale.named("zz-ZZ")),
                Locale.name(zh) == "zh-Hant",
                Locale.cardinal(en, one) == Locale.Other,
                Locale.cardinal(en, Decimal.fromInt(-1)) == Locale.One,
                Locale.cardinal(ru, huge) == Locale.One,
                Locale.cardinal(ru, Decimal.fromInt(11)) == Locale.Many,
                Locale.cardinal(ar, Decimal.fromInt(0)) == Locale.Zero,
                Locale.cardinal(ar, Decimal.fromInt(2)) == Locale.Two,
                Locale.cardinal(ar, Decimal.fromInt(105)) == Locale.Few,
                Locale.cardinal(br, Decimal.fromInt(0)) == Locale.One,
                Locale.cardinal(pt, Decimal.fromInt(0)) == Locale.Other,
                Locale.ordinal(en, Decimal.fromInt(13)) == Locale.Other,
                Locale.ordinal(en, Decimal.fromInt(22)) == Locale.Two,
                Locale.integer(ar, 1234) == "١٬٢٣٤",
                Locale.integer(bn, 1234567) == "১২,৩৪,৫৬৭",
                Locale.integer(es, 1234) == "1234",
                Locale.shortDate(haw, date) == "4/xii/07",
                Locale.shortDate(en, date) == "12/4/07"
            ))
        }
    "#;
    for result in outputs(source) {
        assert_eq!(result, format!("Some(({}))", ["true"; 18].join(", ")));
    }
}
