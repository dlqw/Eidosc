#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn hosted_operations_preserve_effects_in_all_execution_modes() {
    let readings = outputs(
        r#"
        main :: () {
            id := Process.id();
            _ := Cpu.spinHint();
            _ := Cpu.memoryBarrier();
            _ := Thread.sleepMillis(1);
            (id, id == Process.id())
        }
    "#,
    );
    for (index, line) in readings.iter().enumerate() {
        let id = line
            .strip_prefix('(')
            .unwrap()
            .strip_suffix(", true)")
            .unwrap()
            .parse::<u32>()
            .unwrap();
        assert_ne!(id, 0);
        if index == 0 {
            assert_eq!(id, std::process::id());
        }
    }
    for call in [
        "Process.id()",
        "Thread.sleepMillis(0)",
        "Cpu.spinHint()",
        "Cpu.memoryBarrier()",
    ] {
        assert!(eidosc::check(&format!("main :: () => @eval({call});")).is_err());
    }
}

#[test]
fn clocks_use_host_time_and_are_unavailable_to_constants() {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
    };
    let before = now();
    let readings = outputs(
        r#"
        main :: () {
            start := Clock.monotonicNanos()?;
            wall := Clock.unixMillis()?;
            finish := Clock.monotonicNanos()?;
            Some((wall, finish >= start))
        }
    "#,
    );
    let after = now();
    for line in readings {
        let millis = line
            .strip_prefix("Some((")
            .unwrap()
            .strip_suffix(", true))")
            .unwrap()
            .parse::<i64>()
            .unwrap();
        assert!(
            (before..=after).contains(&millis),
            "{before} {millis} {after}"
        );
    }
    for name in ["unixMillis", "monotonicNanos"] {
        let source = format!("main :: () => @eval(Clock.{name}());");
        assert!(eidosc::check(&source).is_err());
    }
}

#[test]
fn calendar_round_trips_negative_epochs_leap_years_and_offset_changes() {
    let source = r#"
        sample :: () {
            early := Calendar.fromUnixMillis(-1,0)?;
            leap := Calendar.date(2000,2,29)?;
            end := Calendar.addDays(leap,1)?;
            local := Calendar.dateTime(leap,8,0,0,17,28800)?;
            epoch := Calendar.toUnixMillis(local);
            zone := TimeZone.fromTransitions(0,[(1000,3600),(5000,-3600)])?;
            a := TimeZone.at(zone,1000)?;
            b := TimeZone.at(zone,5000)?;
            Ok(((Calendar.parts(Calendar.datePart(early)),Calendar.timeParts(early),Calendar.toUnixMillis(early)),
                (Calendar.dayOfYear(leap),Calendar.weekday(leap),Calendar.parts(end),Calendar.daysBetween(end,leap)),
                (epoch,Calendar.fromUnixMillis(epoch,28800)==Ok(local),TimeZone.offsetAt(zone,999)),
                (Calendar.timeParts(a),Calendar.timeParts(b),Calendar.toUnixMillis(b))))
        }
        main :: () => (sample(),@eval(sample()));
    "#;
    let expected = "Ok((((1969, 12, 31), (23, 59, 59, 999, 0), -1), (60, 2, (2000, 3, 1), -1), (951782400017, true, 0), ((1, 0, 1, 0, 3600), (23, 0, 5, 0, -3600), 5000)))";
    for output in outputs(source) {
        assert_eq!(output, format!("({expected}, {expected})"))
    }
}

#[test]
fn invalid_dates_times_and_transitions_are_rejected_without_wrapping() {
    let source = r#"
        main :: () {
            first := Calendar.date(1,1,1)?;
            last := Calendar.date(9999,12,31)?;
            Ok(((Result.error(Calendar.date(1900,2,29)),Result.error(Calendar.date(2024,0,1)),
                Result.error(Calendar.dateTime(first,24,0,0,0,0)),Result.error(TimeZone.fixed(86400))),
                (Result.error(Calendar.addDays(first,-1)),Result.error(Calendar.addDays(last,2147483647)),
                Result.error(Calendar.fromUnixMillis(9223372036854775807,0)),Result.error(Calendar.fromUnixMillis(-9223372036854775808,0))),
                (Result.error(TimeZone.fromTransitions(0,[(1,0),(1,60)])),
                Result.error(TimeZone.fromTransitions(0,[(2,0),(1,60)])),
                Result.error(TimeZone.fromTransitions(0,[(1,-86400)])))))
        }
    "#;
    for output in outputs(source) {
        assert_eq!(
            output,
            "Ok(((Some(InvalidDate), Some(InvalidDate), Some(InvalidTime), Some(InvalidOffset)), (Some(OutOfRange), Some(OutOfRange), Some(OutOfRange), Some(OutOfRange)), (Some(InvalidTransition(1)), Some(InvalidTransition(1)), Some(InvalidTransition(0)))))"
        );
    }
}

#[test]
fn random_numbers_are_reproducible_and_keep_shared_arrays() {
    let source = r#"
        trial :: () {
            s := Random.seed(0);
            (a,t) := Random.nextU64(s);
            (b,u) := Random.nextU64(t);
            xs := [1,2,3,4,5,6,7,8];
            (ys,v) := Random.shuffle(xs,u);
            (z,w) := Random.shuffle(xs,u);
            ((a,b,Option.isNone(Random.below(0,t)),Option.isNone(Random.choose(Array.take(0,xs),u))),
             (ys == z,v == w,Array.sort(ys) == xs,xs == [1,2,3,4,5,6,7,8],xs != ys))
        }
        main :: () => (trial(),@eval(trial()),Option.isSome(Random.fromSystem()));
    "#;
    let expected =
        "((16294208416658607535, 7960286522194355700, true, true), (true, true, true, true, true))";
    for output in outputs(source) {
        assert_eq!(output, format!("({expected}, {expected}, true)"))
    }
    assert!(eidosc::check("main :: () => @eval(Random.fromSystem());").is_err());
}

#[test]
fn iana_named_zones_use_the_same_rules_in_constants_and_at_runtime() {
    let expected = r#"Some(("2026f", -18000, -14400, 27000, 28800, 39600, -18000, true))"#;
    for output in outputs(include_str!("../examples/time_zones.eidos")) {
        assert_eq!(output, format!("({expected}, {expected})"));
    }
}
