// Return a one-based handle so unknown names have an unambiguous sentinel.
type Rule = (i32, i32, [(i32, i32); 14]);

pub fn resolve(name: &str) -> usize {
    NAMES.binary_search(&name).map_or(0, |i| i + 1)
}

pub fn offset(handle: usize, millis: i64) -> i32 {
    let (initial, start, len, tail) = ZONES[handle - 1];
    let secs = millis.div_euclid(1000);
    let past = &STAMPS[start..start + len];
    if past.last().is_some_and(|&last| secs <= last) {
        return match past.partition_point(|&s| s <= secs) {
            0 => initial,
            n => OFFSETS[start + n - 1],
        };
    }
    let (standard, summer, calendar) = &TAILS[tail];
    if standard == summer {
        return *standard;
    }
    // 400 Gregorian years contain 146097 days. Anchor the cycle on
    // 2000-01-01 UTC and use the precomputed schedule for this year shape.
    let cycle = (secs - 946684800).rem_euclid(146097 * 86400);
    let year = YEARS.partition_point(|&s| s <= cycle) - 1;
    let (a, b) = calendar[SHAPES[year]];
    let t = (cycle - YEARS[year]) as i32;
    let in_summer = if a < b {
        a <= t && t < b
    } else {
        t >= a || t < b
    };
    if in_summer { *summer } else { *standard }
}
