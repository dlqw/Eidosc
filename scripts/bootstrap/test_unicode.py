"""Check UCD normalization, grapheme boundaries and every assigned or unassigned scalar."""
import hashlib
import struct
from zipfile import ZipFile

from runtime_cases import compare, inputs


def rows(ucd, name):
    for line in ucd.read(name).decode().splitlines():
        data = line.partition("#")[0].strip()
        if data and not data.startswith("@"):
            yield data


def chars(source):
    return "".join(chr(int(s, 16)) for s in source.split())


def cases(ucd):
    for line in rows(ucd, "NormalizationTest.txt"):
        s, c, d, kc, kd = map(chars, line.split(";")[:5])
        for text in (s, c, d):
            yield 0, text, [c, d, kc, kd]
        for text in (kc, kd):
            yield 0, text, [kc, kd, kc, kd]
    for line in rows(ucd, "auxiliary/GraphemeBreakTest.txt"):
        clusters = [chars(c.replace("×", " ")) for c in line.strip("÷").split("÷")]
        yield 1, "".join(clusters), ["|".join(clusters)]
    for start in range(0, 0x110000, 1024):
        if not 0xD800 <= start <= 0xDFFF:
            yield 2, "".join(map(chr, range(start, start+1024))), [None]*4
    yield 2, "ΟΣ ἈΣΑ ИΣ\u0301 Σ\u0301α İẞ", [None]*4
    yield 0, "a" + "\u0301\u0323"*20000, [None]*4
    for s in ("", "  ", "☀", "  aa海aa\0aaa海", "\u3000\u0085海☃\u2028",
              "a"*10001, "\u2009a\na\t "):
        yield 3, s, [s.strip(), s.replace("", "a"), s.replace("aa", "雪"),
                     s.replace("海", ""), str(len(s))]
    for raw in (b"\xc0\x80", b"\xe0\x80\x80", b"\xf4\x90\x80\x80", b"\xed\xa0\x80",
                b"\xf0\x90\x80", b"\xf5", b"abc\x80"):
        yield 3, raw, ["invalid"]


def records(raw, expected):
    i = 0
    for _ in expected:
        n, = struct.unpack_from("<I", raw, i)
        yield raw[i+4:i+4+n]
        i += 4+n
    if i != len(raw):
        raise ValueError("wrong output size")


if __name__ == "__main__":
    seed, compiler, runtime, archive = inputs("ucd")
    if hashlib.sha256(archive.read_bytes()).hexdigest() != "2066d1909b2ea93916ce092da1c0ee4808ea3ef8407c94b4f14f5b7eb263d28e":
        raise ValueError("expected the UCD 17.0.0 zip archive")
    data = bytearray()
    expected = []
    with ZipFile(archive) as ucd:
        for mode, s, items in cases(ucd):
            raw = s.encode() if isinstance(s, str) else s
            data.extend(struct.pack("<BI", mode, len(raw)))
            data.extend(raw)
            expected.extend(items)
    out = compare("runtime_unicode.eidos", "unicode.dat", data, seed, compiler, runtime)
    for i, (e, a, b) in enumerate(zip(expected, *(records(r, expected) for r in out), strict=True)):
        if a != b or (e is not None and b != e.encode()):
            j = next((k for k, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b)))
            raise ValueError(f"case {i} byte {j}: {a[j:j+40]!r} != {b[j:j+40]!r}, expected {e!r}")
    print(f"verified {len(expected)} Unicode results")
