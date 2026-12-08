"""Exercise user-managed catalogue updates in the Linux serving image."""
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import uuid

from smoke_release import write_fixture


class Feed(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != '/books/new/work/api?date=2026-01-02':
            self.send_error(404)
            return
        body = json.dumps({'meta': {'code': 200}, 'data': {'products': [{
            'id': 'BJ999999', 'name': 'Docker update fixture', 'siteId': 'books',
            'type': {'id': 'MNG'}, 'ageCategory': 1, 'tags': [{'id': '001'}],
        }]}}).encode()
        self.send_response(200)
        self.send_header('Content-Length', str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def until(check):
    for _ in range(200):
        try:
            if result := check():
                return result
        except OSError:
            pass
        time.sleep(.1)
    raise RuntimeError('Container smoke test did not reach the expected state')


def smoke(image):
    name = f'dlfilter-smoke-{uuid.uuid4().hex[:12]}'
    with tempfile.TemporaryDirectory() as directory, ThreadingHTTPServer(('127.0.0.1', 0), Feed) as feed:
        root = Path(directory)
        root.chmod(0o755)
        write_fixture(root)
        original = hashlib.sha256((root / 'works.sqlite').read_bytes()).hexdigest()
        threading.Thread(target=feed.serve_forever, daemon=True).start()
        with socket.socket() as listener:
            listener.bind(('127.0.0.1', 0))
            port = listener.getsockname()[1]
        opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

        def request(path, payload=None, token=None):
            headers = {'Content-Type': 'application/json'}
            if token:
                headers['x-dlfilter-token'] = token
            data = None if payload is None else json.dumps(payload).encode()
            with opener.open(urllib.request.Request(
                f'http://127.0.0.1:{port}{path}', data=data, headers=headers
            ), timeout=2) as response:
                return json.load(response)

        def ready():
            status = request('/api/setup/status')
            return status if status['ready'] else None

        try:
            subprocess.run([
                'docker', 'run', '-d', '--name', name, '--network', 'host',
                '--mount', f'type=bind,src={root},dst=/fixture,readonly',
                '--env', 'DLFILTER_DATA_DIR=/fixture', '--env', 'DLFILTER_HOST=127.0.0.1',
                '--env', f'DLFILTER_PORT={port}',
                '--env', f'DLFILTER_CATALOGUE_FEED_ORIGIN=http://127.0.0.1:{feed.server_port}',
                image,
            ], check=True)
            status = until(ready)
            args = {'start': '2026-01-02', 'end': '2026-01-02', 'sources': ['books']}
            request('/api/setup/catalogue-update/start', args, status['token'])

            def complete():
                job = request('/api/setup/status')['catalogue_update']
                if job['state'] == 'error':
                    raise RuntimeError(job['message'])
                return job if job['state'] == 'complete' else None

            assert until(complete)['added'] == 1
            subprocess.run(['docker', 'restart', name], check=True)
            until(ready)
            assert request('/api/search?q=BJ999999')['results'][0]['index'] == 'BJ999999'
            assert hashlib.sha256((root / 'works.sqlite').read_bytes()).hexdigest() == original
            print('Docker update survived restart while the starter stayed read-only.')
        except Exception:
            subprocess.run(['docker', 'logs', name], check=False)
            raise
        finally:
            subprocess.run(['docker', 'rm', '-fv', name], check=False, stdout=subprocess.DEVNULL)
            feed.shutdown()


if __name__ == '__main__':
    smoke(sys.argv[1])
