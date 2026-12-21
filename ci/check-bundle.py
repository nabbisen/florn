#!/usr/bin/env python3
"""Check an application bundle as a person would use it (PR-56b).

    python3 -I ci/check-bundle.py florn-app-X.tar.gz [--florn PATH-TO-FLORN]

Unpacks the tarball in a scratch folder, starts the `serve.py` that is in it on a free port, and
asks it for what the application needs: the page with the isolation headers and the content policy,
every file the service worker caches, every lab's scenario and the modules each names, a script and
a WebAssembly file with their media types, a missing file as 404, and nothing from above the
folder. Standard library only, and no syntax newer than Python 3.8: CI runs it with 3.8 and with the
newest Python, which is what the guide's "3.8 or newer" rests on.

With `--florn PATH` the check is made of the runner as well (PR-74a): `florn app --port 0` is started
in an empty folder (so that it can read nothing from the bundle) and asked the same, and then for every
file of the bundle but serve.py and the examples: the same bytes, with the media type and the headers; serve.py, a
method other than GET and HEAD, and paths that lead out are refused. The runner must have been built
with FLORN_APP_BUNDLE naming this bundle's folder.
"""
import http.client
import os
import re
import subprocess
import sys
import tarfile
import tempfile

COOP = "same-origin"
COEP = "require-corp"
CSP_PARTS = ["default-src 'self'", "'wasm-unsafe-eval'", "worker-src 'self'"]


def problems_of(root):
    """What is missing from the unpacked bundle itself (before any server)."""
    found = []
    need = ["index.html", "sw.js", "serve.py", "labs.txt", "florn_host.wasm", "florn_shell_bg.wasm", "florn_shell.js", "scenarios/digests.toml"]
    # The examples are in the tarball, and the check of the pages is theirs (ci/check-examples.sh).
    if os.path.isdir(os.path.join(root, "examples")):
        need += ["examples/README.md", "examples/README.ja.md", "examples/01-run-a-lab/commands.sh"]
    for f in need:
        if not os.path.isfile(os.path.join(root, f)):
            found.append("the bundle has no " + f)
    sw = os.path.join(root, "sw.js")
    if os.path.isfile(sw):
        text = open(sw, encoding="utf-8").read()
        m = re.search(r"const FILES = \[(.*?)\];", text, re.S)
        if not m:
            found.append("sw.js lists no FILES")
        else:
            for name in re.findall(r'"\./([^"]*)"', m.group(1)):
                if name and not os.path.isfile(os.path.join(root, name)):
                    found.append("sw.js caches ./" + name + ", which the bundle does not have")
    labs = os.path.join(root, "labs.txt")
    if os.path.isfile(labs):
        for lab in open(labs, encoding="utf-8").read().split():
            path = os.path.join(root, "scenarios", lab + ".toml")
            if not os.path.isfile(path):
                found.append("lab " + lab + " has no scenarios/" + lab + ".toml")
                continue
            for module in re.findall(r"^\[modules\.([A-Za-z0-9_-]+)\]", open(path, encoding="utf-8").read(), re.M):
                if not os.path.isfile(os.path.join(root, "scenarios", "modules", module + ".wasm")):
                    found.append("lab " + lab + " names module " + module + ", which the bundle does not have")
    palette = os.path.join(root, "palette.txt")
    if os.path.isfile(palette):
        for module in open(palette, encoding="utf-8").read().split():
            if not os.path.isfile(os.path.join(root, "scenarios", "modules", module + ".wasm")):
                found.append("the palette names module " + module + ", which the bundle does not have")
    return found


def served_problems(root, florn=None):
    """What the running serve.py, or `florn app` when a binary is given, gets wrong."""
    found = []
    empty = tempfile.mkdtemp(prefix="florn-app-cwd-") if florn else None
    if florn:
        proc = subprocess.Popen([florn, "app", "--port", "0"], cwd=empty, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
    else:
        proc = subprocess.Popen([sys.executable, "-I", "serve.py", "--port", "0"], cwd=root, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
    try:
        line = proc.stdout.readline()
        m = re.search(r"http://127\.0\.0\.1:(\d+)/", line)
        if not m:
            return ["the server did not say where it is: " + repr(line)]
        port = int(m.group(1))

        def get(path):
            c = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
            try:
                c.request("GET", path)
                r = c.getresponse()
                body = r.read()
                return r.status, r, body
            finally:
                c.close()

        status, r, _ = get("/")
        if status != 200:
            found.append("/ answers " + str(status))
        for path in ["/", "/index.html", "/florn_host.wasm", "/scenarios/digests.toml"]:
            status, r, _ = get(path)
            if status != 200:
                found.append(path + " answers " + str(status))
                continue
            if r.getheader("Cross-Origin-Opener-Policy") != COOP or r.getheader("Cross-Origin-Embedder-Policy") != COEP:
                found.append(path + " lacks the isolation headers")
            csp = r.getheader("Content-Security-Policy") or ""
            if not all(p in csp for p in CSP_PARTS):
                found.append(path + " lacks the content policy")
        types = {"/": "text/html", "/florn_shell.js": "text/javascript", "/florn_host.wasm": "application/wasm", "/florn_shell_bg.wasm": "application/wasm", "/shell.css": "text/css"}
        for path, want in types.items():
            status, r, _ = get(path)
            if status != 200 or not (r.getheader("Content-Type") or "").startswith(want):
                found.append(path + " is " + str(r.getheader("Content-Type")) + " (" + str(status) + "), not " + want)
        status, r, _ = get("/no-such-file")
        if status != 404 or r.getheader("Cross-Origin-Opener-Policy") != COOP:
            found.append("a missing file is not a 404 with the headers: " + str(status))
        for path in ["/../secret", "/%2e%2e/secret", "/..%2fsecret"]:
            if get(path)[0] != 404:
                found.append(path + " is served")
        # What the lab list shows: every lab's scenario by the server.
        labs = open(os.path.join(root, "labs.txt"), encoding="utf-8").read().split()
        for lab in labs:
            status, _, body = get("/scenarios/" + lab + ".toml")
            if status != 200 or not body:
                found.append("/scenarios/" + lab + ".toml answers " + str(status))
        if florn:
            found.extend(runner_problems(root, port, get))
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
    return found


TYPES = {
    ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8",
    ".wasm": "application/wasm", ".toml": "text/plain; charset=utf-8", ".json": "application/json",
    ".webmanifest": "application/manifest+json", ".png": "image/png", ".svg": "image/svg+xml",
}


def runner_problems(root, port, get):
    """What only `florn app` is held to: every file of the bundle but serve.py, byte for byte."""
    found = []
    served = 0
    for folder, _, names in os.walk(root):
        for name in names:
            path = os.path.join(folder, name)
            url = "/" + os.path.relpath(path, root).replace(os.sep, "/")
            if url == "/serve.py" or url.startswith("/examples/"):
                continue
            served += 1
            status, r, body = get(url)
            if status != 200:
                found.append(url + " answers " + str(status))
                continue
            if body != open(path, "rb").read():
                found.append(url + " is not the bundle's file")
            want = TYPES.get(os.path.splitext(name)[1], "application/octet-stream")
            if r.getheader("Content-Type") != want:
                found.append(url + " is " + str(r.getheader("Content-Type")) + ", not " + want)
            if r.getheader("Cross-Origin-Opener-Policy") != COOP or r.getheader("Cross-Origin-Embedder-Policy") != COEP:
                found.append(url + " lacks the isolation headers")
            if r.getheader("Content-Length") != str(len(body)):
                found.append(url + " has a Content-Length that is not its size")
    if served < 20:
        found.append("only " + str(served) + " files were found in the bundle")
    if get("/serve.py")[0] != 404:
        found.append("/serve.py is served by the runner")
    if os.path.isdir(os.path.join(root, "examples")) and get("/examples/README.md")[0] != 404:
        found.append("/examples/README.md is served by the runner")
    for path in ["/scenarios/", "/scenarios", "/./index.html", "//index.html", "/index.html/", "/%2e%2e/index.html"]:
        if get(path)[0] != 404:
            found.append(path + " is served")
    for method in ["POST", "PUT", "DELETE", "OPTIONS"]:
        c = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
        try:
            c.request(method, "/index.html")
            r = c.getresponse()
            r.read()
            if r.status != 405 or r.getheader("Cross-Origin-Opener-Policy") != COOP:
                found.append(method + " answers " + str(r.status))
        finally:
            c.close()
    c = http.client.HTTPConnection("127.0.0.1", port, timeout=20)
    try:
        c.request("HEAD", "/index.html")
        r = c.getresponse()
        if r.status != 200 or r.read() != b"" or not r.getheader("Content-Length"):
            found.append("HEAD /index.html is not the headers of the page alone")
    finally:
        c.close()
    return found


def main(argv):
    florn = None
    if len(argv) == 4 and argv[2] == "--florn":
        florn = os.path.abspath(argv[3])
        argv = argv[:2]
    if len(argv) != 2:
        print("usage: check-bundle.py florn-app-X.tar.gz [--florn PATH]", file=sys.stderr)
        return 2
    with tempfile.TemporaryDirectory() as scratch:
        with tarfile.open(argv[1]) as tar:
            names = tar.getnames()
            tops = sorted(set(n.split("/")[0] for n in names))
            if len(tops) != 1 or not tops[0].startswith("florn-app-"):
                print("the tarball has not one folder named florn-app-<name>: " + repr(tops))
                return 1
            for n in names:
                if n.startswith("/") or ".." in n.split("/"):
                    print("an unsafe path in the tarball: " + n)
                    return 1
            tar.extractall(scratch)
        root = os.path.join(scratch, tops[0])
        found = problems_of(root)
        if not found:
            found = served_problems(root, florn)
        for f in found:
            print("FAIL " + f)
        if found:
            return 1
        print("bundle ok: " + tops[0] + ", served by " + ("florn app, checked with Python " if florn else "Python ") + ".".join(map(str, sys.version_info[:3])))
        return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
