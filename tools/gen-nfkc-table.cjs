// NFKC mappings needed by the hadith text normaliser (src/hadith.rs), taken from Node's own String.normalize so
// the Rust core needs no Unicode-normalisation dependency. Only characters whose NFKC form contains a character
// the normaliser keeps ([ء-ي0-9a-z] after lower-casing) matter; every other character ends up as a
// space either way. Re-run when upgrading Node's ICU:   node mihrab-core/tools/gen-nfkc-table.cjs
'use strict';
const fs = require('fs');
const path = require('path');
const keep = /[ء-ي0-9a-z]/;
const table = [];
for (let cp = 0; cp <= 0x10ffff; cp++) {
  if (cp >= 0xd800 && cp <= 0xdfff) continue;
  const c = String.fromCodePoint(cp);
  const n = c.normalize('NFKC');
  if (n !== c && keep.test(n.toLowerCase())) table.push([cp, n]);
}
const out = path.join(__dirname, '..', 'src', 'data', 'nfkc-kept.json');
fs.writeFileSync(out, JSON.stringify({ icu: process.versions.icu, unicode: process.versions.unicode, map: table }));
console.log(table.length, 'mappings ->', out, 'ICU', process.versions.icu);
