"""Check arbitrary widths against both the seed and Python's unbounded integers."""
import random
import sys

from runtime_cases import compare, inputs

SOURCE = """
read :: Text -> Result(Int.ParseError, WIDTH) { (s) => Int.parse(s) }

amount :: Text -> Result(Int.ParseError, usize) { (s) => Int.parse(s) }

probe :: Text -> Text -> Text ->{IO} () {
    (a, b, shift) => match {
        ((Ok(x), Ok(y), Ok(k))) => {
            _ := println(x);
            _ := println(y);
            _ := println(x+y);
            _ := println(x-y);
            _ := println(x*y);
            _ := println(x/y);
            _ := println(x%y);
            _ := println(saturatingAdd(x,y));
            _ := println(saturatingSub(x,y));
            _ := println(saturatingMul(x,y));
            _ := println(Int.shiftLeft(x,k));
            _ := println(Int.shiftRight(x,k));
            ()
        },
        ((Err(e),_,_)) => { _ := println(e); () },
        (_) => (),
    }((read(a), read(b), amount(shift))),
}

@tailrec
test :: Array(Text) -> usize ->{IO} u8 {
    (xs,i) if (i==Array.size(xs)) => 0,
    (xs,i) => {
        _ := probe(Array.get(xs,i) orelse "",Array.get(xs,i+1) orelse "",Array.get(xs,i+2) orelse "");
        test(xs,i+3)
    },
}

main :: () => Process.status(
    match {
        (Ok(text)) => test(Text.lines(text),0),
        (Err(_)) => 1,
    }(File.readAllText("integers.txt"))
);
"""


def check(width, drivers):
    bits = int(width[1:])
    signed = width.startswith("i")
    modulus = 1 << bits
    lo = -modulus // 2 if signed else 0
    hi = lo + modulus - 1

    def wrap(x):
        return (x-lo) % modulus + lo

    def sat(x):
        return min(hi, max(lo, x))

    rng = random.Random(4321)
    triples = [(hi, hi, bits), (lo, 1, 0), (hi, 1, 2**64-1), (hi, 3, bits-1)]
    if signed:
        triples += [(lo, -2, 1), (lo, lo, bits+1), (hi, -1, 9)]
    for i in range(3 if bits > 4096 else 30 if bits > 512 else 1000):
        x = rng.randint(lo, hi)
        y = rng.getrandbits(rng.randint(1, bits-1)) or 1
        if signed and i % 2 and (x != lo or y != 1):
            y = -y
        triples.append((x, y, rng.randrange(bits+4)))
    lines = []
    reference = []
    for x, y, k in triples:
        lines.extend(map(str, [x, y, k]))
        q = (abs(x) // abs(y)) * (-1 if (x < 0) != (y < 0) else 1)
        reference.extend(map(str, (x, y, wrap(x+y), wrap(x-y), wrap(x*y), q, x-q*y,
                                   sat(x+y), sat(x-y), sat(x*y), wrap(x << min(k, bits)),
                                   x >> min(k, bits))))
    for bad in [str(hi+1), str(lo-1), "+", "-", "++", " ", "1x", "", "0"*1024+"海",
                str(hi) + "0x", "-0" if not signed else "-999"+"9"*bits]:
        lines.extend([bad, "1", "0"])
    old, new = compare(SOURCE.replace("WIDTH", width), "integers.txt",
                       "\n".join(lines).encode(), *drivers)
    results = new.decode().splitlines()
    if len(results) != len(reference)+11:
        raise ValueError(f"{width}: missing results: {len(results)}")
    for i, (a, b) in enumerate(zip(old.decode().splitlines(), results, strict=True)):
        if a != b or (i < len(reference) and b != reference[i]):
            expected = reference[i] if i < len(reference) else a
            raise ValueError(f"{width} case {i//12} item {i%12}: {a[:80]} != {b[:80]}, "
                             f"expected {expected[:80]}")
    print(f"{width}: verified {len(results)} results", flush=True)


if __name__ == "__main__":
    if hasattr(sys, "set_int_max_str_digits"):
        sys.set_int_max_str_digits(70000)
    drivers = inputs()
    for width in ("i257", "u129", "i65", "u32", "i7", "u4097", "i65535", "u65535"):
        check(width, drivers)
