"""Emit aligned read-only tables for the three little-endian targets."""
import hashlib
import json
from pathlib import Path
import re


class Strings:
    """Each descriptor contains a byte offset and an eight-bit UTF-8 length."""

    def __init__(self):
        self.pool = bytearray()
        self.refs = {}

    def add(self, text):
        if text not in self.refs:
            raw = text.encode()
            if len(raw) >= 256 or len(self.pool) >= 1 << 24:
                raise ValueError("string descriptor overflow")
            self.refs[text] = len(self.pool) * 256 + len(raw)
            self.pool.extend(raw)
        return self.refs[text]


def inventory(source, payload):
    """Recover entry boundaries from generated accessors, including old versions."""
    raw = bytes.fromhex(payload)
    layout = re.compile(r"pub (\w+) :: usize ->\{IO\} ([ui]\d+) \{\s+"
                        r"\(i\) if \(i < (\d+)\) => [^\n]*?base\(\) \} \+ (\d+) \+ i \* (\d+)")
    tables = {}
    end = 0
    for key, ty, count, offset, stride in layout.findall(source):
        start, size, n = int(offset), int(stride), int(count)
        if (key in tables or not size or size * 8 != int(ty[1:]) or
                start != end + (-end % size) or any(raw[end:start]) or start + n * size > len(raw)):
            raise ValueError(f"invalid generated layout for {key}")
        end = start + n * size
        tables[key] = (ty, memoryview(raw)[start:end], size)
    if end != len(raw):
        raise ValueError("unaccounted native table bytes")
    return tables


def changes(before, after):
    for name in sorted(before.keys() | after.keys()):
        old_type, old, a = before.get(name, (None, b"", 1))
        new_type, new, b = after.get(name, (None, b"", 1))
        if old_type == new_type and old == new:
            continue
        for i in range(max(len(old) // a, len(new) // b)):
            x, y = old[i*a:(i+1)*a], new[i*b:(i+1)*b]
            if old_type != new_type or x != y:
                yield dict(table=name, index=i, before=x.hex(), after=y.hex(),
                           old_type=old_type, new_type=new_type)


def report(name, path, source, payload):
    # Report before overwriting, so a malformed previous file remains intact.
    data = path.parent / "data" / (name + ".hex")
    previous = path.read_text(encoding="utf8") if path.exists() else ""
    prior = data.read_text(encoding="ascii").strip() if data.exists() else ""
    old = inventory(previous, prior)
    current = inventory(source, payload)
    meta = dict(resource=name, version=source.splitlines()[0].removeprefix("// "),
                previous_version=previous.partition("\n")[0].removeprefix("// "),
                sha256=hashlib.sha256(payload.encode("ascii")).hexdigest(),
                previous_sha256=hashlib.sha256(prior.encode("ascii")).hexdigest() if prior else None)
    print(json.dumps(meta, sort_keys=True))
    if previous:
        for change in changes(old, current):
            print(json.dumps(dict(resource=name, **change), sort_keys=True))


def emit(name, module, rows, license_note):
    root = Path(__file__).parent / "native"
    data = bytearray()
    methods = []
    for key, items, ty in rows:
        width, read = {"u32": (4, "int"), "u64": (8, "word"), "u8": (1, "byte"),
                       "i32": (4, "int"), "i64": (8, "word")}[ty]
        data.extend(b"\0" * (-len(data) % width))
        start = len(data)
        for n in items:
            data.extend(n.to_bytes(width, "little", signed=ty.startswith("i")))
        value = f"Ram.{read}(unsafe {{ base() }} + {start} + i * {width})"
        if ty in ("i32", "i64", "u64"):
            value = f"Int.wrapCast({value})"
        if key == "pool" and ty == "u8":
            methods.append(f"""
pub string :: u32 ->{{IO}} (usize,usize) {{
    (descriptor) => (unsafe {{ base() }} + {start} + Int.wrapCast(descriptor/256),Int.wrapCast(descriptor%256)),
}}
""")
        methods.append(f"""
pub {key}Count :: () -> usize {{
    () => {len(items)},
}}
pub {key} :: usize ->{{IO}} {ty} {{
    (i) if (i < {len(items)}) => {value},
    (_) => 0,
}}
""")
    payload = data.hex()
    symbol = "eidos_data_" + hashlib.sha256(payload.encode()).hexdigest()
    (root / "data").mkdir(exist_ok=True)
    source = f"""// {license_note}
@linkAddress({symbol})
base :: () ->{{IO}} usize;
"""
    source += "".join(methods)
    path = root / (name + "_tables.eidos")
    report(name, path, source, payload)
    (root / "data" / (name + ".hex")).write_text(payload + "\n", encoding="ascii", newline="\n")
    path.write_text(source, encoding="utf-8", newline="\n")
    for manifest in sorted(root.glob("*/Eidos.toml")):
        text = manifest.read_text(encoding="utf-8")
        sources, _, resources = text.partition("[resources]")
        sources = sources.rstrip()
        if f"\n{module} =" not in sources:
            sources += f'\n{module} = "../{name}_tables.eidos"'
        resources = re.sub(rf'^eidos_data_\w+ = "\.\./data/{name}\.hex"\n?', "",
                           resources, flags=re.M).strip()
        assets = sorted(resources.splitlines() + [f'{symbol} = "../data/{name}.hex"'])
        manifest.write_text(sources + "\n\n[resources]\n" + "\n".join(assets) + "\n",
                            encoding="utf-8", newline="\n")
