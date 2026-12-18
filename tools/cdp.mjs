// Drives one page of a browser started with --remote-debugging-port, without taking the keyboard from the user.
//   node cdp.mjs <port> <part of the page's address> eval <script> | type <text> <ms between keys> | key <name>
//   node cdp.mjs <port> <part> front | list | send <method> [<json or @file>]
import { readFileSync } from 'node:fs';
let [port, part, action, value, gap = '0'] = process.argv.slice(2);
// Windows PowerShell removes quotes from arguments, so a script can also be given as @file.
if (value?.startsWith('@')) value = readFileSync(value.slice(1), 'utf8');
const base = `http://127.0.0.1:${port}`;
const targets = async () => (await (await fetch(`${base}/json/list`)).json()).filter(t => t.type === 'page');
const wait = ms => new Promise(r => setTimeout(r, ms));
if (action === 'list' || part === 'list') {
  for (const t of await targets()) console.log(t.id, t.url);
  process.exit(0);
}
let target;
for (let i = 0; i < 40 && !target; i++) {
  target = (await targets().catch(() => [])).find(t => t.url.includes(part));
  if (!target) await wait(250);
}
if (!target) { console.error(`no page matches ${part}`); process.exit(1); }
if (action === 'front') { await fetch(`${base}/json/activate/${target.id}`); process.exit(0); }
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((ok, no) => { ws.onopen = ok; ws.onerror = no; });
let next = 0; const open = new Map();
ws.onmessage = m => { const d = JSON.parse(m.data); open.get(d.id)?.(d); open.delete(d.id); };
const call = (method, params = {}) => new Promise(r => { open.set(++next, r); ws.send(JSON.stringify({ id: next, method, params })); });
const press = async (key, text) => {
  const code = { Enter: 13, Tab: 9, Escape: 27, Backspace: 8, ' ': 32 }[key] ?? key.toUpperCase().charCodeAt(0);
  const p = { key, windowsVirtualKeyCode: code, code: key === ' ' ? 'Space' : /^[a-z]$/i.test(key) ? `Key${key.toUpperCase()}` : key };
  await call('Input.dispatchKeyEvent', { type: 'keyDown', text, ...p });
  await call('Input.dispatchKeyEvent', { type: 'keyUp', ...p });
};
if (action === 'eval') {
  const r = await call('Runtime.evaluate', { expression: value, awaitPromise: true, returnByValue: true, userGesture: true });
  const v = r.result?.exceptionDetails ? { error: r.result.exceptionDetails.exception?.description } : r.result?.result?.value;
  console.log(typeof v === 'string' ? v : JSON.stringify(v));
} else if (action === 'send') {
  // A DevTools method with its parameters as JSON, for example: send Emulation.setAutoDarkModeOverride @params.json
  console.log(JSON.stringify(await call(value, JSON.parse(gap === '0' ? '{}' : gap.startsWith('@') ? readFileSync(gap.slice(1), 'utf8') : gap))));
} else if (action === 'type') {
  for (const c of value) { await press(c, c); if (+gap) await wait(+gap); }
} else if (action === 'key') {
  await press(value, value === 'Enter' ? '\r' : undefined);
} else if (action === 'wheel') {
  // "<sideways>,<down>,<times>" in the middle of the top, as a touchpad does: many small steps.
  const [deltaX, deltaY, times] = value.split(',').map(Number);
  for (let i = 0; i < times; i++) { call('Input.dispatchMouseEvent', { type: 'mouseWheel', x: 150, y: 100, deltaX, deltaY }); await wait(16); }
  await wait(300);
} else if (action === 'click') {
  // `value` is a CSS selector.
  const r = await call('Runtime.evaluate', { expression: `(() => { const e = document.querySelector(${JSON.stringify(value)}); e.scrollIntoView({block:'center'}); const b = e.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2]; })()`, returnByValue: true });
  const [x, y] = r.result.result.value;
  await call('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }); await wait(250);
  for (const type of ['mousePressed', 'mouseReleased']) await call('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
}
ws.close();
