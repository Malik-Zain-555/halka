// Turns EasyList-style files into a rule list the engine can apply by itself (an extension without any code).
//   node convert.mjs <folder to write> <list.txt>...
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
const [out, ...files] = process.argv.slice(2);
const TYPES = { script: 'script', image: 'image', stylesheet: 'stylesheet', object: 'object', xmlhttprequest: 'xmlhttprequest', subdocument: 'sub_frame', ping: 'ping', websocket: 'websocket', media: 'media', font: 'font', other: 'other' };
const ALL = Object.values(TYPES);
const blocked = new Set(), blockedThird = new Set(), rules = [], skipped = {};
const skip = why => { skipped[why] = (skipped[why] || 0) + 1; };
for (const f of files) for (let line of readFileSync(f, 'utf8').split(/\r?\n/)) {
  line = line.trim();
  if (!line || line[0] === '!' || line[0] === '[') continue;
  if (/#@?[?$]?#/.test(line)) { skip('hiding rules'); continue; }
  const allow = line.startsWith('@@'); if (allow) line = line.slice(2);
  if (line[0] === '/' && /\/(\$|$)/.test(line.slice(1))) { skip('regular expressions'); continue; }
  const at = line.lastIndexOf('$'); let pattern = at > 0 ? line.slice(0, at) : line; const options = at > 0 ? line.slice(at + 1).split(',') : [];
  const c = {}, yes = [], no = []; let bad = '';
  for (const o of options) {
    const neg = o[0] === '~', name = neg ? o.slice(1) : o;
    if (TYPES[name]) (neg ? no : yes).push(TYPES[name]);
    else if (name === 'third-party') c.domainType = neg ? 'firstParty' : 'thirdParty';
    else if (name === 'match-case') c.isUrlFilterCaseSensitive = true;
    else if (name.startsWith('domain=')) {
      const d = name.slice(7).split('|').filter(d => /^[\x21-\x7e]+$/.test(d));
      const inc = d.filter(x => x[0] !== '~'), exc = d.filter(x => x[0] === '~').map(x => x.slice(1));
      if (inc.length) c.initiatorDomains = inc; if (exc.length) c.excludedInitiatorDomains = exc;
    } else bad = name.split('=')[0];
  }
  if (bad) { skip('option ' + bad); continue; }
  const plain = /^\|\|([a-z0-9.-]+)\^$/.exec(pattern);
  if (!allow && plain && options.length === 0) { blocked.add(plain[1]); continue; }
  if (!allow && plain && options.join() === 'third-party') { blockedThird.add(plain[1]); continue; }
  if (!/^[\x21-\x7e]+$/.test(pattern) || /^\|\|\*/.test(pattern)) { skip('pattern'); continue; }
  if (yes.length) c.resourceTypes = [...new Set(yes)]; else if (no.length) c.resourceTypes = ALL.filter(t => !no.includes(t));
  if (pattern !== '*') c.urlFilter = pattern;
  rules.push({ id: 0, priority: allow ? 2 : 1, action: { type: allow ? 'allow' : 'block' }, condition: c });
}
rules.push({ id: 0, priority: 1, action: { type: 'block' }, condition: { requestDomains: [...blocked] } });
rules.push({ id: 0, priority: 1, action: { type: 'block' }, condition: { requestDomains: [...blockedThird], domainType: 'thirdParty' } });
rules.forEach((r, i) => { r.id = i + 1; });
mkdirSync(out, { recursive: true });
writeFileSync(`${out}/rules.json`, JSON.stringify(rules));
writeFileSync(`${out}/manifest.json`, JSON.stringify({ manifest_version: 3, name: 'Blocking test', version: '1.0', permissions: ['declarativeNetRequest'], declarative_net_request: { rule_resources: [{ id: 'all', enabled: true, path: 'rules.json' }] } }, null, 1));
console.log(`${rules.length} rules, ${blocked.size + blockedThird.size} whole sites; left out:`, JSON.stringify(skipped));
