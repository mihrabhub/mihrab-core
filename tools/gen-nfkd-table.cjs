// NFKD decompositions for the YouTube title normaliser (src/youtube.rs), taken from Node's String.normalize so
// the core needs no Unicode-normalisation dependency. Hangul syllables are decomposed arithmetically in Rust and
// left out. Re-run when upgrading Node's ICU:   node mihrab-core/tools/gen-nfkd-table.cjs
'use strict';
const fs = require('fs');
const path = require('path');
const map = [];
for (let cp = 0; cp <= 0x10ffff; cp++) {
  if (cp >= 0xd800 && cp <= 0xdfff) continue;
  if (cp >= 0xac00 && cp <= 0xd7a3) continue;
  const c = String.fromCodePoint(cp);
  const n = c.normalize('NFKD');
  if (n !== c) map.push([cp, n]);
}
const out = path.join(__dirname, '..', 'src', 'data', 'nfkd.json');
fs.writeFileSync(out, JSON.stringify({ icu: process.versions.icu, unicode: process.versions.unicode, map }));
console.log(map.length, 'decompositions ->', out, (fs.statSync(out).size / 1024).toFixed(0) + ' KB');
