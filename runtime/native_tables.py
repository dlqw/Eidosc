"""Emit aligned read-only tables for the three little-endian targets."""
import hashlib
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
    (root / "data" / (name + ".hex")).write_text(payload + "\n", encoding="ascii", newline="\n")
    source = f"""// {license_note}
@linkAddress({symbol})
base :: () ->{{IO}} usize;
"""
    (root / (name + "_tables.eidos")).write_text(
        source + "".join(methods), encoding="utf-8", newline="\n")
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
