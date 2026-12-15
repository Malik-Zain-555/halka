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
  if (q.url === '/to-evil') { r.writeHead(302, { location: `http://evil.localhost:${process.argv[2]}/` }); return r.end(); }
  r.writeHead(200, { 'content-type': 'text/html' });
  // Says that it has a dark look, but is light. One that says nothing is darkened by the engine anyway.
  if (q.url === '/says-dark') return r.end('<!doctype html><meta name="color-scheme" content="light dark"><title>Says</title><body style="background:#fff;color:#111"><h1>Light all the same</h1>');
  // The ways in which pages use a click to open something else.
  if (q.url === '/clicks') return r.end(`<!doctype html><title>Clicks</title><style>p, a, i { display: block; margin: 20px; width: 300px; height: 24px }</style>
    <i id=spot>Empty spot</i><a id=link target=_blank href="http://other.localhost:${process.argv[2]}/">A link</a>
    <p id=own>Own page</p><p id=blank>Empty window</p><p id=under>Turns into it</p><p id=redirect>Redirects</p>
    <script>const evil = 'http://evil.localhost:${process.argv[2]}/';
    spot.onclick = () => open(evil); link.onclick = () => open(evil); own.onclick = () => open('/own');
    blank.onclick = () => { const w = open('about:blank'); setTimeout(() => { if (w) w.location = evil; }, 300); };
    under.onclick = () => { open('/own'); setTimeout(() => { location.href = evil; }, 100); };
    redirect.onclick = () => open('/to-evil');</script>`);
  // A page that holds a part of one.localhost, which asks for MIDI: a permission that does nothing on most PCs.
  if (q.url === '/holds') return r.end(`<!doctype html><title>Holds</title><script>onmessage = e => { window.said = e.data; }</script><iframe allow="midi" src="http://one.localhost:${process.argv[2]}/asks"></iframe>`);
  if (q.url === '/asks') return r.end(`<!doctype html><script>navigator.requestMIDIAccess({ sysex: true }).then(() => parent.postMessage('granted', '*'), e => parent.postMessage(e.name, '*'))</script>`);
  r.end('<!doctype html><title>Daily</title><h1>A page</h1>' + '<p>Some words with a needle in them.</p>'.repeat(40));
}).listen(+process.argv[2] || 8126, '127.0.0.1');
