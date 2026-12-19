"""Run stream fixtures against the archived compiler and the new object."""
import argparse
from pathlib import Path
import tempfile

from test_codec import ROOT, SUFFIX, FLAGS, TARGET, record, run


def compare(source, name, data, seed, compiler, runtime):
    with tempfile.TemporaryDirectory(prefix="runtime ") as work:
        directory = Path(work)
        (directory / name).write_bytes(data)
        if source.endswith(".eidos"):
            path = ROOT / "tests/fixtures" / source
        else:
            path = directory / "generated.eidos"
            path.write_text(source, encoding="utf-8")
        results = []
        for driver, extra in ((seed, []), (compiler, ["--runtime-object", runtime])):
            program = directory / ("probe" + SUFFIX)
            run([driver, "build", path, *FLAGS, "--target", TARGET,
                 *extra, "-o", program], directory)
            results.append(run([program], directory))
            program.unlink()
        if results[0] == results[1]:
            record(path.read_bytes(), name, data, results[0])
        return results


def inputs(*extra):
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("seed", "compiler", "runtime", *extra):
        parser.add_argument(name, type=Path)
    return [path.resolve() for path in vars(parser.parse_args()).values()]
