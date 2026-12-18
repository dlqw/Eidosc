"""Emit the stable table order used for opaque values in constant expressions."""
from pathlib import Path
import re


def write_names(kind, names, version, license_file):
    if not all(re.fullmatch(r"[A-Za-z0-9_+./-]+", name) for name in names):
        raise ValueError(f"invalid {kind} name")
    path = Path(__file__).resolve().parents[1] / "compiler" / "src" / f"{kind}_names.eidos"
    source = (
        f"// Generated from {version}. See runtime/{license_file}.\n"
        'pub all :: () -> Array(Text) {\n'
        '    () => Text.split(\n'
        '        "|",\n'
        f'        "{"|".join(names)}"\n'
        '    ),\n'
        '}\n'
    )
    path.write_text(source, encoding="utf-8", newline="\n")
