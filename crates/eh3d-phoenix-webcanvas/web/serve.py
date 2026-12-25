# =============================================================================
# EH3D-PHOENIX-PCB - crates/eh3d-phoenix-webcanvas/web/serve.py
# Copyright (C) 2026 JuanenRac (Electro Hobby 3D) <electrohobby3d@gmail.com>
# GPL-3.0-or-later - see LICENSE
# =============================================================================
"""Serves the test page of the canvas on this computer only and prints the result it sends.

    python serve.py [--port 8000] [--wait SECONDS]

Open http://127.0.0.1:8000/?report in a browser. With --wait it ends at the first result, with exit
code 0 when the page says OK, or with 1 when it says anything else or the time passes.
"""

import argparse
import functools
import http.server
import pathlib
import sys
import time


class Handler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map,
                      ".js": "text/javascript", ".wasm": "application/wasm"}

    def do_POST(self):
        length = min(int(self.headers.get("Content-Length", "0")), 4096)
        self.server.result = self.rfile.read(length).decode("utf-8", "replace")
        print(self.server.result, flush=True)
        self.send_response(204)
        self.end_headers()

    def log_message(self, *args):
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--port", type=int, default=8000)
    parser.add_argument("--wait", type=float, default=0)
    options = parser.parse_args()
    handler = functools.partial(Handler, directory=str(pathlib.Path(__file__).resolve().parent))
    with http.server.ThreadingHTTPServer(("127.0.0.1", options.port), handler) as server:
        server.result = None
        if not options.wait:
            server.serve_forever()
        server.timeout = 1
        end = time.monotonic() + options.wait
        while server.result is None and time.monotonic() < end:
            server.handle_request()
        if server.result is None:
            print("ERROR the page sent no result", flush=True)
        return 0 if (server.result or "").startswith("OK ") else 1


if __name__ == "__main__":
    sys.exit(main())
