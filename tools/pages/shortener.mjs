// A stand-in for a link shortener that checks for ad blockers. Serves every *.localhost name on one port:
//   easy.localhost    only notices requests that fail
//   strict.localhost  also checks that the ad script really ran
//   other.localhost   where a link leads; just as strict
//   adhost.localhost  the ad server. Add "||adhost.localhost^" to the filter list for it to be blocked.
import { createServer } from 'node:http';
const port = +process.argv[2] || 8123;
const page = strict => `<!doctype html><title>Shortener</title><h1>Short link</h1>
<a id=fake href="http://adhost.localhost/click"><img width=200 height=60 src="/banner.svg" alt="Download Now"></a>
<iframe src="http://adhost.localhost:${port}/frame" width=200 height=60></iframe>
<p id=state>Please wait</p><script src="http://adhost.localhost:${port}/ad.js" onerror="window.failed=1"></script>
<script>setTimeout(async () => {
  const reached = await fetch('http://adhost.localhost:${port}/probe', { mode: 'no-cors' }).then(() => true, () => false);
  const ok = reached && !window.failed && (${!strict} || window.adRan);
  state.innerHTML = ok ? '<a id=next href="http://other.localhost:${port}/">Continue</a>' : 'Please <b>turn off</b> your ad blocker, or any ad-blocking VPN, to continue';
}, 500)</script>`;
createServer((q, r) => {
  const host = q.headers.host.split(':')[0];
  const send = (type, body) => { r.writeHead(200, { 'content-type': type }); r.end(body); };
  if (q.url === '/ad.js') return send('text/javascript', 'window.adRan = true;');
  if (q.url === '/banner.svg') return send('image/svg+xml', '<svg xmlns="http://www.w3.org/2000/svg" width="200" height="60"><rect width="200" height="60" fill="gold"/></svg>');
  if (host === 'adhost.localhost') return send('text/html', 'AD ' + q.url);
  if (q.url.startsWith('/many')) return send('text/html', '<!doctype html><title>many</title>');
  if (q.url.startsWith('/tiny')) return send('text/plain', 'x');
  if (q.url === '/article') return send('text/html', '<!doctype html><title>Article</title><p>' + 'Words about browsers. '.repeat(60) + 'You can turn off an ad blocker in its settings. '.repeat(20) + '</p><a href="#">How to disable your ad blocker</a>');
  send('text/html', page(host !== 'easy.localhost'));
}).listen(port, '127.0.0.1');
