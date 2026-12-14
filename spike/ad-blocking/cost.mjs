// A local page with many small requests, to time the filtering itself without the internet in the way.
import http from 'node:http';
http.createServer((q, r) => {
  if (q.url === '/') { r.setHeader('content-type', 'text/html'); return r.end('<title>cost</title><h1>cost</h1>'); }
  r.setHeader('cache-control', 'no-store'); r.setHeader('content-type', 'text/plain'); r.end('x');
}).listen(8950, '127.0.0.1');
