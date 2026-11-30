#!/usr/bin/env python3
"""Serve the florn browser application from this folder, for one person on this computer.

    python3 serve.py            # then open http://127.0.0.1:8765/
    python3 serve.py --port N   # another port (0 picks a free one)

It is shipped inside the application bundle (florn-app-<version>.tar.gz) and serves the folder it
sits in. It listens on 127.0.0.1 only, never on the network, and uses nothing but the Python 3
standard library. It sends the headers the application needs (RFC 005 rule 33) and the media types
of ci/browser/serve.js, the test server of the project's browser checks: a control of
ci/test-gates.sh fails when the two differ. Stop it with Ctrl+C.
"""
import argparse
import http.server
import os
import sys

# The same text as HEADERS in ci/browser/serve.js (the isolation headers and the content policy).
HEADERS = {
    "Cross-Origin-Opener-Policy": "same-origin",
    "Cross-Origin-Embedder-Policy": "require-corp",
    "Content-Security-Policy": "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; worker-src 'self'; style-src 'self'; img-src 'self'",
}

# The same table as TYPES in ci/browser/serve.js; anything else is a plain byte stream. The system's
# own table is not used: it differs between computers and some give a script the wrong type.
TYPES = {
    ".html": "text/html; charset=utf-8",
    ".js": "text/javascript; charset=utf-8",
    ".css": "text/css; charset=utf-8",
    ".wasm": "application/wasm",
    ".toml": "text/plain; charset=utf-8",
    ".json": "application/json",
    ".webmanifest": "application/manifest+json",
    ".png": "image/png",
    ".svg": "image/svg+xml",
}


class Handler(http.server.SimpleHTTPRequestHandler):
    def guess_type(self, path):
        return TYPES.get(os.path.splitext(path)[1], "application/octet-stream")

    def end_headers(self):
        # On every answer, an error included. Revalidated on every request, as a host would serve a
        # versioned path, and storable by the service worker's cache.
        self.send_header("Cache-Control", "no-cache")
        for name, value in HEADERS.items():
            self.send_header(name, value)
        super().end_headers()

    def log_message(self, format, *args):
        pass


def main(argv=None):
    parser = argparse.ArgumentParser(description="Serve the florn browser application from this folder.")
    parser.add_argument("--port", type=int, default=8765, help="the port to listen on (default 8765; 0 picks a free one)")
    args = parser.parse_args(argv)
    folder = os.path.dirname(os.path.abspath(__file__))

    def handler(*a, **k):
        return Handler(*a, directory=folder, **k)

    try:
        server = http.server.ThreadingHTTPServer(("127.0.0.1", args.port), handler)
    except OSError as e:
        print(f"cannot listen on port {args.port}: {e.strerror or e}. Try another: python3 serve.py --port 8766", file=sys.stderr)
        return 1
    port = server.server_address[1]
    print(f"florn is at http://127.0.0.1:{port}/  (Ctrl+C stops it)", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print()
    finally:
        server.server_close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
