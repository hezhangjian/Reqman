"""Local-only, configurable streaming fixture. No access log or external traffic."""
import json
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import urlparse, parse_qs

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def do_GET(self):
        params = parse_qs(urlparse(self.path).query)
        rate = min(200, max(1, int(params.get('rate', ['50'])[0])))
        seconds = min(60, max(1, int(params.get('seconds', ['20'])[0])))
        padding = min(8192, max(0, int(params.get('padding', ['64'])[0])))
        self.send_response(200)
        self.send_header('Content-Type', 'application/x-ndjson; charset=utf-8')
        self.end_headers()
        started = time.monotonic()
        chunks = 0
        size = 0
        result = 'completed'
        try:
            for i in range(rate * seconds):
                data = (json.dumps({'event': i+1, 'message': '你好，Reqman', 'padding': 'x'*padding}, ensure_ascii=False)+'\n').encode()
                self.wfile.write(data)
                self.wfile.flush()
                chunks += 1
                size += len(data)
                time.sleep(max(0, started + chunks/rate - time.monotonic()))
        except (BrokenPipeError, ConnectionResetError):
            result = 'disconnected'
        print(json.dumps({'result': result, 'chunks':chunks, 'bytes':size, 'seconds':round(time.monotonic()-started,3), 'requested_rate':rate}), flush=True)

server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
print(f'http://127.0.0.1:{server.server_port}', flush=True)
server.serve_forever()
