// Downloads that servers do well and badly, at /d/<kind>/<name>. 4 MB each, in about 5 s.
import { createServer } from 'node:http';
import { gzipSync } from 'node:zlib';
const size = 4 * 1024 * 1024, step = 128 * 1024;
// Hard to compress, so the packed size is close to half and not to nothing.
const body = Buffer.alloc(size); for (let i = 0, x = 1; i < size; i++) { x = (x * 1103515245 + 12345) >>> 0; body[i] = 65 + ((x >>> 16) & 15); }
const packed = gzipSync(body);
const tried = new Map();
createServer((q, r) => {
  const [, d, kind, name] = q.url.split('/');
  if (d !== 'd') { r.writeHead(200, { 'content-type': 'text/html' }); return r.end('<!doctype html><title>Downloads</title><h1>A page</h1>'); }
  const head = { 'content-type': 'application/octet-stream', 'content-disposition': `attachment; filename="${name.replace(/[^\w.-]/g, '')}"` };
  let send = body;
  if (kind === 'packed') { head['content-encoding'] = 'gzip'; send = packed; }
  if (kind !== 'nosize') head['content-length'] = send.length;
  // Says that it is larger than it is.
  if (kind === 'toolong') head['content-length'] = send.length * 2;
  // Breaks off the first time only. "resumes" can go on from there, "breaks" can't.
  const first = !tried.has(q.url); tried.set(q.url, true);
  let sent = 0, status = 200;
  if (kind === 'resumes') {
    head['accept-ranges'] = 'bytes'; head.etag = '"same"';
    const from = /^bytes=(\d+)-/.exec(q.headers.range ?? '');
    if (from) { sent = +from[1]; status = 206; head['content-range'] = `bytes ${sent}-${size - 1}/${size}`; head['content-length'] = size - sent; }
  }
  r.writeHead(status, head);
  const timer = setInterval(() => {
    if (kind === 'stalls' && sent >= size / 2) return;
    if ((kind === 'cut' || first && (kind === 'breaks' || kind === 'resumes')) && sent >= size / 2) { clearInterval(timer); return r.destroy(); }
    if (sent >= send.length) { clearInterval(timer); return kind === 'toolong' ? r.destroy() : r.end(); }
    r.write(send.subarray(sent, sent += step));
  }, 150);
  r.on('close', () => clearInterval(timer));
}).listen(+process.argv[2] || 8127, '127.0.0.1');
