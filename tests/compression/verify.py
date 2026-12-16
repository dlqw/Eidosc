"""Run with a path to the compiled verify.rs helper."""
import gzip
import random
import struct
import subprocess
import sys
import zlib


def check(worker):
    tests = 0

    def call(mode, data, limit=1 << 22, error=0):
        nonlocal tests
        worker.stdin.write(struct.pack("<BII", mode, len(data), limit) + data)
        worker.stdin.flush()
        code, n = struct.unpack("<BI", worker.stdout.read(5))
        assert code == error, (mode, len(data), limit, code, error, n)
        tests += 1
        if not code:
            result = worker.stdout.read(n)
            assert len(result) == n
            return result

    rng = random.Random(1951)
    inputs = [b"", b"a", bytes(range(256)), b"abcdef" * 100000,
              b"a" * 1000000, rng.randbytes(200000), rng.randbytes(65535),
              rng.randbytes(65536), rng.randbytes(32768) * 2]
    for i in range(80):
        seq = rng.randbytes(rng.randint(1, 199))
        inputs.append((seq * 80 + rng.randbytes(i)) * rng.randint(1, 6))
    types = set()
    for mode, bits in enumerate((-15, 15, 31)):
        for data in inputs:
            encoded = call(mode, data)
            assert zlib.decompress(encoded, bits) == data
            for level, strategy in [(0, 0), (9, 0), (6, zlib.Z_FIXED),
                                    (3, zlib.Z_HUFFMAN_ONLY), (6, zlib.Z_RLE)]:
                encoder = zlib.compressobj(level, zlib.DEFLATED, bits, 8, strategy)
                middle = len(data) // 2
                stream = (encoder.compress(data[:middle]) + encoder.flush(zlib.Z_SYNC_FLUSH)
                          + encoder.compress(data[middle:]) + encoder.flush())
                if not mode:
                    types.add((stream[0] >> 1) & 3)
                assert call(mode + 3, stream, len(data)) == data
                if data:
                    call(mode + 3, stream, len(data) - 1, 7)
    assert types == {0, 1, 2}
    data = b"x" * 10000
    header = b"\x1f\x8b\x08\x1e" + bytes(6) + b"\x02\x00ABfile.txt\0comment\0"
    hcrc = struct.pack("<H", zlib.crc32(header) & 65535)
    payload = gzip.compress(data, mtime=0)[10:]
    member = header + hcrc + payload
    assert call(5, member * 3) == data * 3
    call(5, header + bytes(b ^ 1 for b in hcrc) + payload, error=8)
    call(5, member[:-1] + b"\xff", error=8)
    call(5, member + b"\x00", error=9)
    call(5, member + gzip.compress(b"")[:10] + b"\x03\x02\x00" + bytes(8), error=6)
    print(f"{tests} comparisons with zlib {zlib.ZLIB_RUNTIME_VERSION} passed")


if __name__ == "__main__":
    with subprocess.Popen([sys.argv[1]], stdout=subprocess.PIPE, stdin=subprocess.PIPE) as child:
        check(child)
        child.stdin.close()
        assert child.wait() == 0
