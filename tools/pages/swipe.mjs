// Pages to swipe on: /one, /two, /wide (a table that scrolls sideways) and /takes (handles the wheel itself).
import { createServer } from 'node:http';
createServer((q, r) => {
  r.writeHead(200, { 'content-type': 'text/html' });
  const name = q.url.split('?')[0].slice(1) || 'one';
  const more = { wide: '<div id=box style="width:400px;overflow-x:auto;background:#ccc"><div style="width:3000px;height:300px">wide</div></div>',
    takes: `<div style="height:300px;background:#ccc">a map</div><script>addEventListener('wheel', e => e.preventDefault(), { passive: false })</script>` }[name] ?? '';
  r.end(`<!doctype html><title>${name}</title><body style="margin:0">${more}<h1>${name}</h1><p>Text</p>`);
}).listen(+process.argv[2] || 8128, '127.0.0.1');
