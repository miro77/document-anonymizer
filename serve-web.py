#!/usr/bin/env python3
"""Serves dist/ on http://localhost:8080 for development, with the headers
the production server should send (see nginx.conf). Service workers and
installation need a secure context: localhost counts, anything else needs
HTTPS.   ./serve-web.py [port]"""
import sys
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

CSP = ("default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; "
       "connect-src 'self'; img-src 'self' blob: data:; style-src 'self'; "
       "object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'")

class Handler(SimpleHTTPRequestHandler):
    extensions_map = {
        **SimpleHTTPRequestHandler.extensions_map,
        ".wasm": "application/wasm",
        ".js": "text/javascript",
        ".mjs": "text/javascript",
        ".json": "application/json",
        ".onnx": "application/octet-stream",
    }

    def end_headers(self):
        self.send_header("Content-Security-Policy", CSP)
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("X-Content-Type-Options", "nosniff")
        # Always revalidate; offline use comes from the service worker's cache.
        self.send_header("Cache-Control", "no-cache")
        super().end_headers()

    def guess_type(self, path):
        if path.endswith("manifest.json"):
            return "application/manifest+json"
        return super().guess_type(path)

port = int(sys.argv[1]) if len(sys.argv) > 1 else 8080
dist = Path(__file__).resolve().parent / "dist"
if not (dist / "index.html").exists():
    sys.exit("dist/ is empty: run ./build-web.sh first")
print(f"serving {dist} on http://localhost:{port}")
ThreadingHTTPServer(("127.0.0.1", port), partial(Handler, directory=str(dist))).serve_forever()
