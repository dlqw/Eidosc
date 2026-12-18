"""Exercise the optional HTTPS client against a private loopback registry.

The test uses OpenSSL only to create a disposable certificate. Nothing is
installed into the user's trust store. Supply OPENSSL and EIDOS_CURL to
select the tools explicitly.
"""
import argparse
import http.server
import os
from pathlib import Path
import ssl
import subprocess
import tempfile
import threading
import unittest


class RegistryTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory(prefix="eidos registry ")
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.env = dict(os.environ, EIDOS_SYSROOT=str(Path(__file__).resolve().parents[2]))
        self.env.pop("EIDOS_REGISTRY_CA_FILE", None)
        self.key = self.root / "server.key"
        self.ca = self.root / "private test.pem"
        subprocess.run([os.getenv("OPENSSL", "openssl"), "req", "-x509", "-nodes",
                        "-newkey", "rsa:2048", "-keyout", self.key, "-out", self.ca,
                        "-days", "1", "-subj", "/CN=localhost",
                        "-addext", "subjectAltName=IP:127.0.0.1",
                        "-addext", "extendedKeyUsage=serverAuth"],
                       check=True, capture_output=True, timeout=30)
        lib = self.root / "lib"
        lib.mkdir()
        (lib / "Eidos.toml").write_text(
            "[package]\nname='lib'\nversion='1.0.0'\nentry='lib.eidos'\n", encoding="utf-8")
        (lib / "lib.eidos").write_text("pub answer :: () -> i32 { () => 42 }", encoding="utf-8")
        folder = self.root / "packages"
        self.invoke("package", lib, "-o", folder)
        paths = self.paths = []

        class Handler(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                paths.append(self.path)
                if self.path == "/redirect/lib/index.json":
                    self.send_response(302)
                    self.send_header("Location", "/lib/index.json")
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                if self.path not in ["/lib/index.json", "/lib/1.0.0.json"]:
                    self.send_error(404)
                    return
                body = (folder / self.path[1:]).read_bytes()
                self.send_response(200)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def log_message(self, *_):
                pass

        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(self.ca, self.key)
        server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
        self.addCleanup(server.server_close)
        server.socket = context.wrap_socket(server.socket, server_side=True)
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        self.addCleanup(worker.join, 5)
        self.addCleanup(server.shutdown)
        self.url = "https://127.0.0.1:" + str(server.server_port)
        (self.root / "main.eidos").write_text("main :: () => Lib.answer();", encoding="utf-8")

    def invoke(self, *args, expected=0):
        p = subprocess.run([self.compiler, *args], env=self.env, cwd=self.root,
                           timeout=50, capture_output=True)
        self.assertEqual(p.returncode, expected, (args, p.stdout, p.stderr))
        self.assertEqual(list(self.root.rglob(".eidos-*")), [])
        return p

    def manifest(self, suffix):
        (self.root / "Eidos.toml").write_text(
            "[package]\nname='app'\nversion='1.0.0'\nentry='main.eidos'\n"
            f"registry='{self.url}{suffix}'\n[dependencies]\nLib={{package='lib',version='1'}}",
            encoding="utf-8")

    def test_certificate_redirect_download_and_offline(self):
        self.manifest("")
        self.invoke("lock", ".", expected=1)
        self.assertEqual(self.paths, [])
        self.assertFalse((self.root / "Eidos.lock").exists())
        self.env["EIDOS_REGISTRY_CA_FILE"] = str(self.ca)
        self.manifest("/redirect")
        self.assertIn(b"302", self.invoke("lock", ".", expected=1).stderr)
        self.assertEqual(self.paths, ["/redirect/lib/index.json"])
        self.assertFalse((self.root / "Eidos.lock").exists())
        self.manifest("")
        self.invoke("lock", ".")
        self.env["EIDOS_CURL"] = str(self.root / "missing")
        self.assertEqual(self.invoke("interpret", ".", "--locked", "--offline").stdout, b"42\n")
        self.assertEqual(self.paths, ["/redirect/lib/index.json", "/lib/index.json", "/lib/1.0.0.json"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("compiler", type=Path)
    cli, remaining = parser.parse_known_args()
    RegistryTest.compiler = cli.compiler.resolve(strict=True)
    unittest.main(argv=[__file__, *remaining])
