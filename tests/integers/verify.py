"""Check the native integer ABI at every supported width with Python integers."""
import argparse
import ctypes as ct
from pathlib import Path
import random


def test(fixed, rng, bits, signed):
    modulus = 1 << bits
    mask = modulus - 1
    low = -(modulus >> 1) if signed else 0
    high = low + mask
    size = (bits + 7) // 8
    pad = (1 << (8 * size)) - modulus
    width = -bits if signed else bits

    def operand(value):
        # Deliberately set bits outside the logical width.
        return ct.create_string_buffer(((value & mask) | pad).to_bytes(size, "little"), size)

    def check(op, a, b, saturate=False):
        out, rem = operand(-1), operand(-1)
        flag = fixed(width, ord(op) | (256 if saturate else 0), operand(a), operand(b), out, rem)
        if op == "/":
            invalid = b == 0 or (signed and a == low and b == -1)
            if flag != int(invalid):
                raise AssertionError((width, op, "domain"))
            if invalid:
                return
            value, remainder = divmod(abs(a), abs(b))
            if (a < 0) != (b < 0):
                value = -value
            if a < 0:
                remainder = -remainder
            if int.from_bytes(rem.raw, "little") != (remainder & mask):
                raise AssertionError((width, op, "remainder"))
        else:
            value = a * b if op == "*" else a + b if op == "+" else a - b
            if flag != int(not low <= value <= high):
                raise AssertionError((width, op, "overflow"))
            if saturate:
                value = min(high, max(low, value))
        if int.from_bytes(out.raw, "little") != (value & mask):
            raise AssertionError((width, op, "result", saturate))

    a = rng.getrandbits(bits) + low
    n = rng.randrange(1, bits + 1)
    b = rng.getrandbits(n) or 1
    if signed:
        b = min(b, high) if rng.randrange(2) else -min(b, -low)
    check("/", a, b)
    check("/", low, -1 if signed else 0)
    check("*", a, b)
    # A complementary pair of lengths also exercises products that fit.
    x = rng.getrandbits(bits - n)
    check("*", -x if signed else x, b, True)
    check("+", a, b)
    check("-", a, b, True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("library", type=Path)
    args = parser.parse_args()
    library = ct.CDLL(str(args.library.resolve(strict=True)))
    fixed = library.eidos_rt_fixed
    fixed.argtypes = [ct.c_int32, ct.c_uint32] + [ct.c_void_p] * 4
    fixed.restype = ct.c_uint32
    rng = random.Random(0xE1D05)
    for bits in range(1, 65536):
        for signed in (False, True):
            test(fixed, rng, bits, signed)
        if bits % 8192 == 0 or bits == 65535:
            print(f"verified {2*bits} integer types, {12*bits} native calls", flush=True)


if __name__ == "__main__":
    main()
