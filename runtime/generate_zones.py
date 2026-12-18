"""Convert the pinned TZif files to offset tables using CPython 3.13."""
import calendar
import hashlib
import io
import sys
from datetime import date
from pathlib import Path
from zipfile import ZipFile
from zoneinfo import _zoneinfo

from compiler_names import write_names
import native_tables

# https://pypi.org/project/tzdata/2026.6/
DIGEST = "0a10eec6e13ef16b627fabed9a5f2ba61a62b1c67f327305f4e7e412a70b4aec"
archive = Path(sys.argv[1])
if hashlib.sha256(archive.read_bytes()).hexdigest() != DIGEST:
    raise ValueError("expected tzdata-2026.6-py2.py3-none-any.whl")
wheel = ZipFile(archive)
zones = {}
for path in sorted(wheel.namelist()):
    data = wheel.read(path)
    if data.startswith(b"TZif"):
        name = path.removeprefix("tzdata/zoneinfo/")
        zones[name] = _zoneinfo.ZoneInfo.from_file(io.BytesIO(data), key=name)


def seconds(info):
    return int(info.utcoff.total_seconds())


def epoch(year):
    return (date(year, 1, 1) - date(1970, 1, 1)).days * 86400


def shape(year):
    return date(year, 1, 1).weekday() + 7 * calendar.isleap(year)


def recurring(rule):
    if not hasattr(rule, "transitions"):
        return (seconds(rule), seconds(rule), ((0, 0),) * 14)
    std, dst = seconds(rule.std), seconds(rule.dst)
    changes = [None] * 14
    # Validate that the rule is completely specified by Jan 1 weekday and
    # leap status, including transitions outside the usual 00:00..23:59.
    for year in range(2000, 2400):
        a, b = rule.transitions(year)
        first, last = a - std - epoch(year), b - dst - epoch(year)
        limit = epoch(year + 1) - epoch(year)
        assert 0 <= first < limit and 0 <= last < limit
        k = shape(year)
        assert changes[k] in (None, (first, last))
        changes[k] = (first, last)
    return (std, dst, tuple(changes))


rules, offsets, names, history, slices, keys = {}, [], [], [], {}, []
for name, zone in zones.items():
    initial = seconds(zone._tti_before)
    changes = tuple((stamp, seconds(info)) for stamp, info in zip(zone._trans_utc, zone._ttinfos, strict=True))
    if changes not in slices:
        slices[changes] = len(history)
        for stamp, offset in changes:
            history.append(stamp)
            offsets.append(offset)
    tail = recurring(zone._tz_after)
    idx = rules.setdefault(tail, len(rules))
    names.append(name)
    keys.append((initial, slices[changes], len(changes), idx))


def table(name, ty, values, cols=12):
    lines = [f"#[rustfmt::skip]\nstatic {name}: &[{ty}] = &[\n"]
    for i in range(0, len(values), cols):
        lines.append("    " + ",".join(map(str, values[i:i+cols])) + ",\n")
    return "".join(lines) + "];\n"


result = "// Generated from IANA tzdb 2026f by generate_zones.py. See TZDATA-LICENSE.txt.\n"
result += table("NAMES", "&str", [f'"{n}"' for n in names], 4)
result += table("ZONES", "(i32,usize,usize,usize)", keys, 3)
result += table("STAMPS", "i64", history)
result += table("OFFSETS", "i32", offsets)
result += table("YEARS", "i64", [epoch(y)-epoch(2000) for y in range(2000,2400)])
result += table("SHAPES", "usize", [shape(y) for y in range(2000,2400)])
result += table("TAILS", "Rule", [f"({s},{d},{list(r)})" for s,d,r in rules], 1)
Path(__file__).with_name("zones_data.rs").write_text(result, encoding="utf-8", newline="\n")
write_names("zone", names, "IANA tzdb 2026f", "TZDATA-LICENSE.txt")
strings = native_tables.Strings()
native_tables.emit("zone", "ZoneTables", [
    ("names", [strings.add(n) for n in names], "u32"),
    ("pool", strings.pool, "u8"),
    ("zones", [v for key in keys for v in key], "i32"),
    ("stamps", history, "i64"),
    ("offsets", offsets, "i32"),
    ("years", [epoch(y)-epoch(2000) for y in range(2000, 2400)], "i64"),
    ("shapes", [shape(y) for y in range(2000, 2400)], "u8"),
    ("tails", [v for s, d, r in rules for pair in ((s, d), *r) for v in pair], "i32"),
], "Generated from IANA tzdb 2026f by generate_zones.py. See TZDATA-LICENSE.txt.")
