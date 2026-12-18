"""Compare all CLDR aliases and representative plural, ordinal, date and grouping rules."""
import re

from runtime_cases import ROOT, compare, inputs


if __name__ == "__main__":
    source = (ROOT / "runtime/locales_data.rs").read_text(encoding="utf-8")
    tags = re.findall(r'^\("([^"]+)",\d+\),$', source, re.M)
    if len(tags) != 1758:
        raise ValueError("unexpected CLDR 49 alias count")
    tags.extend(["EN_us", "ZH_hAnt_Tw", "fr_FR", "DE", "iw_IL", "", "a"*33, "雪", "en\0"])
    samples = [str(i) for i in range(32)] + [
        "40", "61", "74", "80", "99", "100", "101", "102", "103", "111", "112",
        "123", "1000", "9999", "10000", "1000000", "2000001", "0.0001", "1.1",
        "0.04", "-1.01", "2.12345", "3.3", "-1234567.8", "9999999999999999.00002001",
    ]
    data = (" ".join(samples) + "\n" + "\n".join(tags)).encode()
    old, new = compare("runtime_locales.eidos", "regional.txt", data, *inputs())
    for i, (tag, a, b) in enumerate(zip(tags, old.splitlines(), new.splitlines(), strict=True)):
        if a != b or b"invalid" in b or (i < 1758 and b"missing" in b):
            j = next((j for j,(x,y) in enumerate(zip(a,b)) if x!=y), min(len(a), len(b)))
            raise ValueError(f"{tag} at byte {j}: {a[j:j+90]!r} != {b[j:j+90]!r}")
    print(f"verified {len(tags)} locale keys with {len(samples)} samples and three dates")
