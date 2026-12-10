"""Local HTTP fixtures for exercising the desktop preview without external traffic."""
import json
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def reply(self, status, payload):
        body = json.dumps(payload, ensure_ascii=False).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        try:
            if self.path.startswith("/stream/"):
                self.send_response(200)
                self.send_header("Content-Type", "application/x-ndjson; charset=utf-8")
                self.end_headers()
                for i in range(20):
                    self.wfile.write((json.dumps({"event": i + 1, "message": "持续输出 · 你好，Reqman"}, ensure_ascii=False) + "\n").encode())
                    self.wfile.flush()
                    time.sleep(0.3)
            elif self.path.startswith("/status/"):
                self.reply(400, {"error": "invalid_request", "message": "这是用于验证错误正文的本地响应"})
            elif self.path.startswith("/delay/"):
                time.sleep(3)
                self.reply(200, {"delayed": True})
            else:
                self.reply(200, {"app": "Reqman", "message": "你好，Rust-native API client", "transport": "Real HTTP · localhost", "items": [{"id": 1, "name": "请求编辑"}, {"id": 2, "name": "响应阅读"}, {"id": 3, "name": "流式取消"}]})
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_POST(self):
        body = self.rfile.read(int(self.headers.get("Content-Length", "0"))).decode("utf-8", errors="replace")
        self.reply(200, {"method": "POST", "body": body})


server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
address = f"http://127.0.0.1:{server.server_port}"
print(address, flush=True)
server.serve_forever()
