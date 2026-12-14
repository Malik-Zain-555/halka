(async () => {
  const one = async () => { const t = performance.now(); for (let k = 0; k < 10; k++) await Promise.all(Array.from({ length: 50 }, (_, i) => fetch(`/item/${k}/${i}?${Math.random()}`).then(r => r.text()))); return performance.now() - t; };
  const all = []; for (let i = 0; i < 9; i++) all.push(await one());
  const alone = []; for (let i = 0; i < 200; i++) { const t = performance.now(); await fetch('/one?' + Math.random()).then(r => r.text()); alone.push(performance.now() - t); }
  const mid = a => a.sort((x, y) => x - y)[a.length >> 1].toFixed(2);
  return `500 requests, 50 at a time: ${mid(all)} ms; one request: ${mid(alone)} ms`;
})()
