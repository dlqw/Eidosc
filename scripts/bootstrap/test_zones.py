"""Check the two sides of each TZif transition, UTC extrema and future rules."""
import hashlib
from io import BytesIO
import json
from zipfile import ZipFile
from zoneinfo import _zoneinfo

from runtime_cases import compare, inputs


def samples(wheel):
    for path in sorted(wheel.namelist()):
        data = wheel.read(path)
        if not data.startswith(b"TZif"):
            continue
        name = path.removeprefix("tzdata/zoneinfo/")
        zone = _zoneinfo.ZoneInfo.from_file(BytesIO(data), key=name)
        times = {-2**63, -1001, -1, 0, 1, 2**63-1}
        for instant in zone._trans_utc:
            times.update((instant*1000-1, instant*1000, instant*1000+1))
        rule = zone._tz_after
        if hasattr(rule, "transitions"):
            for year in (2038, 2100, 2400, 2604, 9999):
                for local, base in zip(rule.transitions(year), (rule.std, rule.dst), strict=True):
                    stamp = (local - int(base.utcoff.total_seconds())) * 1000
                    times.update((stamp-1, stamp, stamp+1))
        yield name, sorted(times)
    for name in ("Invalid/Zone", "amErica/New_York", "UTC\0", "Asia/海", ""):
        yield name, [0]


if __name__ == "__main__":
    seed, compiler, runtime, archive = inputs("wheel")
    if hashlib.sha256(archive.read_bytes()).hexdigest() != "0a10eec6e13ef16b627fabed9a5f2ba61a62b1c67f327305f4e7e412a70b4aec":
        raise ValueError("expected tzdata 2026.6")
    with ZipFile(archive) as wheel:
        cases = list(samples(wheel))
    data = "\n".join(" ".join([name, *map(str, times)]) for name, times in cases).encode()
    out = compare("runtime_zones.eidos", "zones.txt", data, seed, compiler, runtime)
    for (name, times), a, b in zip(cases, *(r.splitlines() for r in out), strict=True):
        old, new = json.loads(a), json.loads(b)
        for ms, x, y in zip(times, old[1:], new[1:], strict=True):
            if x != y:
                raise ValueError(f"{name} at {ms}: {x} != {y}")
    print(f"verified {sum(len(times) for _, times in cases)} timezone offsets")
