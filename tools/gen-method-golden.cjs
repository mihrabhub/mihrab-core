// Golden parity file for the Rust calculation-method catalog (src/method_catalog.rs), generated from
// mihrab-desktop/src/engines/method-catalog.cjs.   node mihrab-core/tools/gen-method-golden.cjs
// Also writes src/data/method-meta.json: the display fields of the calibration study (country name, authority,
// period, match metrics) that the core's calculation rules leave out.
'use strict';
const fs = require('fs');
const path = require('path');

const root = path.resolve(__dirname, '..', '..');
const engines = path.join(root, 'mihrab-desktop/src/engines');
const { methodCatalog, methodLabel } = require(path.join(engines, 'method-catalog.cjs'));
const rules = require(path.join(engines, 'calibrated-rules.json')).countries;

const meta = Object.fromEntries(Object.entries(rules).map(([cc, c]) => [cc, {
  arabicName: c.arabicName,
  authority: c.authority,
  dateRange: c.dateRange ?? null,
  studyCitiesCount: c.studyMetrics?.studyCitiesCount ?? null,
  holdoutWithin1Pct: c.studyMetrics?.holdoutWithin1Pct ?? null,
  maxAbs: c.studyMetrics?.maxAbs ?? null,
  exceptions: Array.isArray(c.exceptions) ? c.exceptions.length : 0,
}]));
fs.writeFileSync(path.join(__dirname, '..', 'src', 'data', 'method-meta.json'), JSON.stringify(meta) + '\n');

const countries = JSON.parse(fs.readFileSync(path.join(root, 'mihrab-desktop/data/geography/countries.json'), 'utf8')).map((c) => c.code);
const cases = [];
const add = (location, config = {}) =>
  cases.push({ input: { location, config }, output: { catalog: methodCatalog(location, config), label: methodLabel(location, config) } });
// Every country, automatic.
for (const cc of countries) add({ countryCode: cc, city: 'x', country: 'y', lat: 30 });
// Places, high latitude, Dubai city, Asr override, manual choices (documented, legacy Habous, unknown).
add({ countryCode: 'AE', city: 'دبي', lat: 25.2 });
add({ countryCode: 'AE', city: ' Dubai ', lat: 25.2 });
add({ countryCode: 'NO', city: 'Oslo', country: 'النرويج', lat: 59.9 });
add({ countryCode: 'GB', lat: '-51.5' });
add({ countryCode: 'ma', lat: 34 });
add({});
add({ countryCode: 'MA', lat: 34 }, { experimentalAsr: { MA: 'hanafi' } });
add({ countryCode: 'KZ', lat: 43 }, { experimentalAsr: { KZ: 'hanafi' } });
add({ countryCode: 'PK', lat: 24.8 }, { experimentalAsr: { PK: 'shafi' } });
for (const method of ['MuslimWorldLeague', 'UmmAlQura', 'Egyptian', 'NorthAmerica', 'Karachi', 'Turkey', 'Dubai', 'Kuwait', 'Qatar', 'Habous', 'Morocco', 'Bogus'])
  add({ countryCode: 'MA', city: 'الرباط', country: 'المغرب', lat: 34, calculationMethodSelection: 'manual', calculationMethod: method }, { experimentalAsr: { MA: 'hanafi' } });
add({ countryCode: 'FR', calculationMethodSelection: 'auto', calculationMethod: 'Egyptian', lat: 48.8 });

fs.writeFileSync(path.join(__dirname, '..', 'tests', 'golden', 'method-golden.json'), JSON.stringify({ cases }) + '\n');
console.log('cases', cases.length);
