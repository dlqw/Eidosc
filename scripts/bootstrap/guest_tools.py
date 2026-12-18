"""Reproduce the offline Linux tool archive from pinned Alpine packages."""
import argparse
import hashlib
import io
import json
from pathlib import Path
import struct
import tarfile
import urllib.request
import zlib

from seed import require_equal

LOCK = json.loads(Path(__file__).with_name("alpine.json").read_bytes())
COMMANDS = {
    "bin/busybox.static": "bin/busybox",
    "usr/bin/ld.lld": "tools/ld.lld",
    "usr/bin/strace": "bin/strace",
    "usr/lib/llvm22/bin/opt": "tools/opt",
    "usr/lib/llvm22/bin/llc": "tools/llc",
    "usr/lib/llvm22/bin/llvm-readobj": "bin/llvm-readobj",
    "usr/lib/llvm22/bin/llvm-nm": "bin/llvm-nm",
    "usr/lib/llvm22/bin/llvm-objdump": "regression/llvm-objdump",
}


def checksum(path):
    h = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def obtain(args, rel, sha256, name):
    path = args.cache / name
    if not path.is_file() and args.download:
        url = "https://dl-cdn.alpinelinux.org/alpine/" + rel
        print(url, flush=True)
        with urllib.request.urlopen(url, timeout=120) as response:
            data = response.read()
        require_equal(url, sha256, hashlib.sha256(data).hexdigest())
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    require_equal(str(path), sha256, checksum(path))
    return path


def members(path):
    # APK v2 has distinct gzip members for the signature, control and
    # payload. Read the data tar stream without extracting paths on Windows.
    with path.open("rb") as stream:
        buf = b""
        for _ in range(2):
            member = zlib.decompressobj(31)
            while not member.eof:
                if not buf:
                    buf = stream.read(65536)
                if not buf:
                    raise ValueError("incomplete APK " + str(path))
                member.decompress(buf)
                buf = member.unused_data
        stream.seek(-len(buf), io.SEEK_CUR)
        with tarfile.open(fileobj=stream, mode="r|gz") as source:
            for entry in source:
                name = entry.name
                library = (name.startswith(("lib/", "usr/lib/")) and ".so" in name
                           and "llvm22/" not in name and name.count("/") <= 2)
                if name not in COMMANDS and not library:
                    continue
                info = tarfile.TarInfo(COMMANDS.get(name, name))
                info.mode = 0o755
                if entry.issym():
                    info.type, info.linkname = tarfile.SYMTYPE, entry.linkname
                    yield info, None
                elif entry.isfile():
                    info.size = entry.size
                    yield info, source.extractfile(entry)
                else:
                    raise ValueError(name)


def prepare(args):
    arch = args.arch
    expected = LOCK[arch]
    args.output.mkdir(parents=True, exist_ok=False)
    name = arch + "-vmlinuz"
    image = obtain(args, f"v3.22/releases/{arch}/netboot/vmlinuz-virt",
                   expected["image"], name).read_bytes()
    if arch == "aarch64":
        start, size = struct.unpack_from("<II", image, 8)
        image = zlib.decompress(image[start:start + size], 31)
        name = "Image"
    require_equal("kernel", expected["kernel"], hashlib.sha256(image).hexdigest())
    (args.output / name).write_bytes(image)
    output = args.output / (arch + "-tools.tar")
    with tarfile.open(output, "w", format=tarfile.PAX_FORMAT) as archive:
        for rel, sha256 in expected["packages"].items():
            path = obtain(args, rel, sha256, Path("apk") / arch / Path(rel).name)
            for info, stream in members(path):
                if info.name == "regression/llvm-objdump":
                    # SIMD verification is only used by the test corpus.
                    (args.output / (arch + "-objdump")).write_bytes(stream.read())
                else:
                    archive.addfile(info, stream)
    require_equal("tool archive", expected["tools"], checksum(output))
    print("verified", output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arch", choices=LOCK)
    parser.add_argument("cache", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--download", action="store_true", help="fetch missing files from Alpine")
    prepare(parser.parse_args())
