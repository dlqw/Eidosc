"""Compare correctly rounded parsing and shortest output at both precisions."""
from decimal import Decimal, localcontext
import math
import random
import struct

from runtime_cases import compare, inputs


def cases():
    rng = random.Random(4242)
    yield from ["0", "-0.0", "0e99999999999999999999999", "-1e-9999999999999999999999",
                "1e1000", "-1e39", "3.4028235e38", "1.7976931348623157e308", "5e-324",
                "1e-4", "1e-5", "1e15", "1e16", "0.000" + "0"*2000 + "1e2004"]
    for kind, bits, frac in (("<d", 64, 52), ("<f", 32, 23)):
        def value(n):
            return struct.unpack(kind, n.to_bytes(bits // 8, "little"))[0]

        for exponent in range((1 << (bits-frac-1))-1):
            for delta in (-1, 0, 1):
                yield repr(value(max(0, (exponent << frac) + delta)))
        for _ in range(25000):
            v = value(rng.getrandbits(bits))
            if math.isfinite(v):
                yield repr(v)
        with localcontext() as ctx:
            ctx.prec = 2500
            for n in (0, 1, 2, (1 << frac)-1, 1 << frac, (1 << frac)+1,
                      ((1 << (bits-frac-2))-1) << frac):
                midpoint = (Decimal(value(n)) + Decimal(value(n+1))) / 2
                for tail in (-1, 0, 1):
                    yield str(midpoint + Decimal(tail) * Decimal("1e-1500"))


if __name__ == "__main__":
    lines = list(cases())
    old, new = compare("runtime_floats.eidos", "floats.txt", "\n".join(lines).encode(), *inputs())
    for i, (v, a, b) in enumerate(zip(lines, old.splitlines(), new.splitlines(), strict=True)):
        if a != b:
            raise ValueError(f"case {i}, {v}: {a!r} != {b!r}")
    print(f"verified {len(lines)} float cases at both precisions")
