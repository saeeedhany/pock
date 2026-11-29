import argparse
import hashlib
import sys
import urllib.error
import urllib.parse
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

GOOGLE = "https://translate.googleapis.com/translate_a/single"


def reply_key(sl, tl, q):
    return hashlib.sha1(f"{sl}\n{tl}\n{q}".encode("utf-8")).hexdigest()


def handler(replies, record):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def answer(self, status, body):
            data = body.encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json; charset=utf-8")
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            self.answer(404, "{}")

        def do_POST(self):
            query = urllib.parse.urlsplit(self.path).query
            length = int(self.headers.get("Content-Length") or 0)
            raw = self.rfile.read(length)
            params = urllib.parse.parse_qs(query)
            form = urllib.parse.parse_qs(raw.decode("utf-8"))
            sl = params.get("sl", [""])[0]
            tl = params.get("tl", [""])[0]
            q = form.get("q", [""])[0]
            key = reply_key(sl, tl, q)
            path = replies / f"{key}.json"
            if path.exists():
                return self.answer(200, path.read_text(encoding="utf-8"))
            if not record:
                print(f"miss: {sl} {tl} {q}", file=sys.stderr, flush=True)
                return self.answer(404, "{}")
            req = urllib.request.Request(f"{GOOGLE}?{query}", data=raw, method="POST")
            req.add_header("Content-Type", "application/x-www-form-urlencoded")
            try:
                with urllib.request.urlopen(req, timeout=10) as r:
                    body = r.read().decode("utf-8")
            except (urllib.error.URLError, OSError) as e:
                print(f"record failed: {sl} {tl} {q}: {e}", file=sys.stderr, flush=True)
                return self.answer(502, "{}")
            replies.mkdir(parents=True, exist_ok=True)
            path.write_text(body, encoding="utf-8")
            with open(replies / "index.tsv", "a", encoding="utf-8") as index:
                index.write(f"{key}\t{sl}\t{tl}\t{q}\n")
            print(f"saved: {sl} {tl} {q}", file=sys.stderr, flush=True)
            self.answer(200, body)

    return Handler


def serve(port, replies, record):
    ThreadingHTTPServer(("127.0.0.1", port), handler(Path(replies), record)).serve_forever()


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--port", type=int, required=True)
    p.add_argument("--replies", required=True)
    p.add_argument("--record", action="store_true")
    a = p.parse_args()
    serve(a.port, a.replies, a.record)
