import sys
import tempfile
import threading
import unittest
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))

import engine


def free_port():
    import socket
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def post(port, sl, tl, q):
    query = urllib.parse.urlencode([("client", "gtx"), ("sl", sl), ("tl", tl), ("dt", "t"), ("dt", "bd")])
    body = urllib.parse.urlencode({"q": q}).encode()
    req = urllib.request.Request(f"http://127.0.0.1:{port}/translate_a/single?{query}", data=body, method="POST")
    with urllib.request.urlopen(req, timeout=5) as r:
        return r.status, r.read().decode()


class EngineTest(unittest.TestCase):
    def start(self, replies):
        port = free_port()
        threading.Thread(target=engine.serve, args=(port, Path(replies), False), daemon=True).start()
        for _ in range(100):
            try:
                urllib.request.urlopen(f"http://127.0.0.1:{port}/", timeout=0.2)
            except urllib.error.HTTPError:
                break
            except OSError:
                import time
                time.sleep(0.02)
        return port

    def test_key_is_stable(self):
        a = engine.reply_key("en", "ar", "good morning")
        self.assertEqual(len(a), 40)
        self.assertEqual(a, engine.reply_key("en", "ar", "good morning"))
        self.assertNotEqual(a, engine.reply_key("en", "ar", "good night"))

    def test_replay_serves_saved_reply(self):
        with tempfile.TemporaryDirectory() as d:
            body = '{"sentences":[{"trans":"صباح الخير","orig":"good morning"}],"src":"en"}'
            (Path(d) / (engine.reply_key("en", "ar", "good morning") + ".json")).write_text(body, encoding="utf-8")
            port = self.start(d)
            self.assertEqual(post(port, "en", "ar", "good morning"), (200, body))

    def test_replay_miss_is_404(self):
        with tempfile.TemporaryDirectory() as d:
            port = self.start(d)
            with self.assertRaises(urllib.error.HTTPError) as e:
                post(port, "en", "ar", "never saved")
            self.assertEqual(e.exception.code, 404)


if __name__ == "__main__":
    unittest.main()
