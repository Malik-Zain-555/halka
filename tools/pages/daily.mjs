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
  // A page that holds a part of one.localhost, which asks for MIDI: a permission that does nothing on most PCs.
  if (q.url === '/holds') return r.end(`<!doctype html><title>Holds</title><script>onmessage = e => { window.said = e.data; }</script><iframe allow="midi" src="http://one.localhost:${process.argv[2]}/asks"></iframe>`);
  if (q.url === '/asks') return r.end(`<!doctype html><script>navigator.requestMIDIAccess({ sysex: true }).then(() => parent.postMessage('granted', '*'), e => parent.postMessage(e.name, '*'))</script>`);
  r.end('<!doctype html><title>Daily</title><h1>A page</h1>' + '<p>Some words with a needle in them.</p>'.repeat(40));
}).listen(+process.argv[2] || 8126, '127.0.0.1');
