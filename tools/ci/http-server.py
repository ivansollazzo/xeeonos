#!/usr/bin/env python3
"""A web server for the update tests (tools/boot-test.sh --http): like
`python3 -m http.server`, plus parts of files (HTTP Range, one range per
request), which delta updates ask for, as the registry's CDN does.

Usage: http-server.py <directory> <port>
"""
import http.server
import os
import re
import sys
from functools import partial


class Handler(http.server.SimpleHTTPRequestHandler):
    protocol_version = "HTTP/1.1"  # keep the connection: curl asks for many ranges

    def send_head(self):
        match = re.fullmatch(r"bytes=(\d+)-(\d*)", self.headers.get("Range", ""))
        path = self.translate_path(self.path)
        if not match or not os.path.isfile(path):
            return super().send_head()
        size = os.path.getsize(path)
        start = int(match[1])
        end = min(int(match[2]) if match[2] else size - 1, size - 1)
        if start > end:
            self.send_error(416)
            return None
        f = open(path, "rb")
        f.seek(start)
        self.send_response(206)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.send_header("Content-Length", str(end - start + 1))
        self.end_headers()
        self.range_left = end - start + 1
        return f

    def copyfile(self, source, outputfile):
        left = getattr(self, "range_left", None)
        if left is None:
            return super().copyfile(source, outputfile)
        while left > 0:
            data = source.read(min(left, 1 << 20))
            if not data:
                break
            outputfile.write(data)
            left -= len(data)
        self.range_left = None


if __name__ == "__main__":
    directory, port = sys.argv[1], int(sys.argv[2])
    server = http.server.ThreadingHTTPServer(
        ("127.0.0.1", port), partial(Handler, directory=directory))
    server.serve_forever()
