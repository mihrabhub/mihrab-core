// Golden parity file for the Rust geography and prayer-day engine (src/geography.rs, src/prayer_day.rs), generated
// from the JavaScript the phone ships today (prayer-engine.js calculateLocalPrayerTimes, prayer-times-engine.js
// geography) with the real geography data.   node mihrab-core/tools/gen-prayer-golden.cjs
// Also writes src/data/country-order.json: the Arabic collation order of country names (Intl 'ar'), which the
// Rust core cannot compute without ICU.
'use strict';
const fs = require('fs');
const path = require('path');

const root = path.resolve(__dirname, '..', '..');
const out = path.join(__dirname, '..', 'tests', 'golden');
const geoDir = path.join(root, 'mihrab-desktop/data/geography');
const countries = JSON.parse(fs.readFileSync(path.join(geoDir, 'countries.json'), 'utf8'));
const cities = {};
for (const c of countries) {
  const f = path.join(geoDir, c.code + '.json');
  if (fs.existsSync(f)) cities[c.code] = JSON.parse(fs.readFileSync(f, 'utf8'));
}
global.window = { __MIHRAB_GEOGRAPHY_COUNTRIES__: countries, __MIHRAB_GEOGRAPHY_CITIES__: cities };

const Mobile = require(path.join(root, 'mihrab-phone/src/platform/mobile-storage.js'));
const MobileStorage = Mobile.MobileStorage || Mobile;
const PrayerEngine = require(path.join(root, 'mihrab-phone/src/engines/prayer-engine.js'));
const Geography = require(path.join(root, 'mihrab-phone/src/engines/prayer-times-engine.js'));
const clone = (v) => JSON.parse(JSON.stringify(v ?? null));

const order = [...countries].sort((a, b) => a.name.localeCompare(b.name, 'ar')).map((c) => c.code);
fs.writeFileSync(path.join(__dirname, '..', 'src', 'data', 'country-order.json'), JSON.stringify(order) + '\n');

function engineWith(saved) {
  const storage = new MobileStorage({});
  storage.clear();
  if (saved) storage.writeJsonSafe('user-config', clone(saved));
  return new PrayerEngine(storage, null);
}
const city = (cc, id) => {
  const c = cities[cc].find((x) => x.id === id) || cities[cc][0];
  return { ...c, country: countries.find((x) => x.code === cc).name, countryCode: cc };
};
const cases = [];

// ---- geography --------------------------------------------------------------------------------------------
const geo = engineWith().geography;
cases.push({ fn: 'countries', output: clone(geo.countries().map((c) => [c.code, c.method])) });
for (const v of ['MA', 'ma', 'المغرب', 'Morocco', ' morocco ', 'IL', 'إسرائيل', 'Israel', 'XX', '', 'السعودية'])
  cases.push({ fn: 'country', input: v, output: clone(geo.country(v)?.code ?? null) });
for (const code of ['MA', 'SA', 'US', 'XK', 'zz', ''])
  cases.push({ fn: 'method', input: code, output: geo.methodForCountry(code) });
const locations = [
  {}, { lat: 35.76, lng: -5.83, country: 'المغرب' }, { lat: '33.57', lng: '-7.59', countryCode: 'MA', city: 'الدار البيضاء' },
  { lat: 21.42, lng: 39.82, countryCode: 'SA', timeZone: 'Asia/Riyadh', calculationMethod: 'Egyptian' },
  { lat: 40.7, lng: -74, country: 'United States' }, { lat: 91, lng: 0 }, { lat: 'abc', lng: 0 }, { lat: '', lng: null, countryCode: 'EG' },
  { lat: 10, lng: 10, timeZone: 'Mars/Olympus' }, { lat: 10, lng: 10, calculationMethod: 'Bogus' }, { lat: 59.9, lng: 10.75, countryCode: 'NO' },
  { lat: 1.87, lng: -157.4, countryCode: 'KI' }, { lat: 48.85, lng: 2.35, countryCode: 'FR', city: 'Paris', calculationMethod: 'Habous', extra: 1 },
];
for (const loc of locations) {
  let r;
  try { r = { output: clone(geo.normalizeLocation(clone(loc))) }; } catch (e) { r = { error: e.message }; }
  cases.push({ fn: 'normalize', input: loc, ...r });
}
for (const [loc, date] of [[{ lat: 1, lng: 2, calculationMethod: 'Habous', timeZone: 'Africa/Casablanca' }, '2026-11-30T23:30:00Z'], [{ lat: '35.0', lng: -5, timeZone: 'Asia/Tokyo' }, '2026-03-08T07:30:00Z']]) {
  cases.push({ fn: 'keys', input: { location: loc, date }, output: {
    locationKey: Geography.locationKey(loc), dateKey: Geography.dateKey(new Date(date), loc.timeZone),
    effective: Geography.effectiveTimeZone(loc.timeZone, new Date(date)), time: Geography.formatTime(new Date(date), loc.timeZone),
    shift: [-1, 0, 1, 2].map((d) => Geography.shiftDay(new Date(date), d, loc.timeZone).toISOString()),
  } });
}

// ---- prayer days ------------------------------------------------------------------------------------------
const places = [
  city('MA', 'rabat'), city('MA', 'tangier'), city('SA', 'mecca'), city('SA', 'riyadh'), city('EG', 'cairo'), city('JO', 'amman'),
  city('AE', 'dubai'), city('TR', 'istanbul'), city('PK', 'karachi'), city('US', 'new-york'), city('GB', 'london'), city('NO', 'oslo'),
  city('IS', 'reykjavik'), city('ID', 'jakarta'), city('KI'), city('NZ', 'auckland'), city('DZ', 'algiers'), city('FR', 'paris'),
];
const instants = ['2026-11-30T03:00:00Z', '2026-12-04T11:55:00Z', '2027-02-25T21:30:00Z', '2026-09-19T23:30:00Z', '2026-09-20T12:00:00Z', '2026-06-21T23:59:00Z', '2026-03-08T06:30:00Z'];
for (const place of places) {
  for (const at of instants) {
    const location = { ...place, calculationMethodSelection: 'auto' };
    delete location.method;
    const config = { location };
    const e = engineWith(config);
    let r;
    try { r = { output: clone(e.calculateLocalPrayerTimes(new Date(at))) }; } catch (err) { r = { error: err.message }; }
    cases.push({ fn: 'day', name: `${place.countryCode}/${place.id}/${at}`, input: { config: clone(e.storage.getConfig()), date: at }, ...r });
  }
}
// options: manual methods, adjustments, official reports, madhab, legacy adjustments
const rabat = { ...city('MA', 'rabat') };
delete rabat.method;
const at = new Date('2026-11-30T03:00:00Z');
const loc0 = engineWith({ location: rabat }).getLocation();
const report = (extra = {}) => ({ autoApplied: true, engine: 'mihrab-calibrated', providerKind: 'official', locationKey: Geography.locationKey(loc0),
  dateKey: Geography.dateKey(at, loc0.timeZone), discrepanciesInMinutes: { fajr: 2, dhuhr: -1, isha: 3 }, status: 'verified_online', ...extra });
const variants = [
  ['manualMWL', { location: { ...rabat, calculationMethodSelection: 'manual', calculationMethod: 'MuslimWorldLeague' } }],
  ['manualHanafiKarachi', { location: { ...rabat, calculationMethodSelection: 'manual', calculationMethod: 'Karachi' }, experimentalAsr: { MA: 'hanafi' } }],
  ['legacyManualHabous', { location: { ...rabat, calculationMethodSelection: 'manual', calculationMethod: 'Habous' } }],
  ['legacyManualHabousParis', { location: { ...city('FR', 'paris'), calculationMethodSelection: 'manual', calculationMethod: 'Habous' } }],
  ['adjustments', { location: rabat, prayerAdjustments: { fajr: 3, sunrise: -2, dhuhr: '1', asr: 'x', maghrib: 4, isha: 0 } }],
  ['officialApplied', { location: rabat, officialSync: { lastSuccessfulReport: report(), lastDiscrepancyReport: report() } }],
  ['officialDisabled', { location: rabat, officialSync: { autoApplyDiscrepancy: false, lastSuccessfulReport: report() } }],
  ['officialOtherDay', { location: rabat, officialSync: { lastSuccessfulReport: report({ dateKey: '2026-11-29' }) } }],
  ['legacyDoubled', { location: rabat, prayerAdjustments: { fajr: 2, dhuhr: -1, isha: 3 }, officialSync: { lastSuccessfulReport: report() } }],
  ['legacySeparated', { location: rabat, prayerAdjustments: { fajr: 2, dhuhr: -1, isha: 3 }, officialSync: { adjustmentsSeparated: true, lastSuccessfulReport: report() } }],
  ['notOfficial', { location: rabat, officialSync: { lastSuccessfulReport: report({ providerKind: 'alternative' }) } }],
  ['elevation', { location: { ...rabat, elevationM: 1200 } }],
  ['jordanStation', { location: { ...city('JO', 'amman'), city: 'عمان' } }],
];
for (const [name, saved] of variants) {
  const e = engineWith(saved);
  let r;
  try { r = { output: clone(e.calculateLocalPrayerTimes(at)) }; } catch (err) { r = { error: err.message }; }
  cases.push({ fn: 'day', name, input: { config: clone(e.storage.getConfig()), date: at.toISOString() }, ...r });
}

fs.writeFileSync(path.join(out, 'prayer-golden.json'), JSON.stringify({ cases }) + '\n');
console.log('cases', cases.length, 'errors', cases.filter((c) => c.error).length, 'size', (fs.statSync(path.join(out, 'prayer-golden.json')).size / 1024).toFixed(0) + ' KB');
