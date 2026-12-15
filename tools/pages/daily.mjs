// Plain pages on every *.localhost name, and a slow 10 MB download at /slow/<name>.
import { createServer } from 'node:http';
createServer((q, r) => {
  if (q.url.startsWith('/slow/')) {
    const size = 10 * 1024 * 1024, part = Buffer.alloc(256 * 1024, 65);
    r.writeHead(200, { 'content-type': 'application/octet-stream', 'content-length': size, 'content-disposition': `attachment; filename="${q.url.slice(6).replace(/[^\w.-]/g, '')}"` });
    let sent = 0;
    const timer = setInterval(() => { if (sent >= size) { clearInterval(timer); r.end(); } else { r.write(part); sent += part.length; } }, 300);
    return r.on('close', () => clearInterval(timer));
  }
  r.writeHead(200, { 'content-type': 'text/html' });
  r.end('<!doctype html><title>Daily</title><h1>A page</h1>' + '<p>Some words with a needle in them.</p>'.repeat(40));
}).listen(+process.argv[2] || 8126, '127.0.0.1');
