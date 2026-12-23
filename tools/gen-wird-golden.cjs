// Golden parity file for the Rust wird engine (src/wird.rs), generated from the JavaScript engine the apps ship
// today (mihrab-phone/src/engines/quran-engine.js) with the real Hafs and Warsh metadata.
//   node mihrab-core/tools/gen-wird-golden.cjs
// Each case starts from a stored settings file and records the result and the settings file afterwards, with
// time, Math.random and crypto.getRandomValues fixed so the Rust engine replays the same draws.
'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const root = path.resolve(__dirname, '..', '..');
const out = path.join(__dirname, '..', 'tests', 'golden');
const meta = {
  hafs: JSON.parse(fs.readFileSync(path.join(root, 'mihrab-phone/data/quran-meta-hafs.json'), 'utf8')),
  warsh: JSON.parse(fs.readFileSync(path.join(root, 'mihrab-phone/data/quran-meta-warsh.json'), 'utf8')),
};
global.window = { __MIHRAB_QURAN_META__: meta };

const RealDate = Date;
let NOW = RealDate.parse('2026-11-30T23:30:00Z');
global.Date = class extends RealDate {
  constructor(...a) { super(...(a.length ? a : [NOW])); }
  static now() { return NOW; }
  static parse(s) { return RealDate.parse(s); }
  static UTC(...a) { return RealDate.UTC(...a); }
};
let draws = [];
let seed = 7;
Math.random = () => { seed = (seed * 1103515245 + 12345) % 2147483648; const r = seed / 2147483648; draws.push(r); return r; };
let bytes = [];
let byteSeed = 99;
globalThis.crypto.getRandomValues = (arr) => {
  for (let i = 0; i < arr.length; i++) { byteSeed = (byteSeed * 69069 + 1) % 4294967296; arr[i] = byteSeed >>> 24; }
  bytes.push(Array.from(arr));
  return arr;
};

const Mobile = require(path.join(root, 'mihrab-phone/src/platform/mobile-storage.js'));
const MobileStorage = Mobile.MobileStorage || Mobile;
const QuranEngine = require(path.join(root, 'mihrab-phone/src/engines/quran-engine.js'));

const clone = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));
const sha = (v) => crypto.createHash('sha256').update(JSON.stringify(v ?? null), 'utf8').digest('hex');

function engineWith(saved) {
  const storage = new MobileStorage({});
  storage.clear();
  if (saved) storage.writeJsonSafe('user-config', clone(saved));
  const engine = new QuranEngine(storage, '');
  // The location's time zone is given explicitly in every case; city-based lookup belongs to the geography port.
  engine.geography = { normalizeLocation: (loc) => ({ timeZone: loc.timeZone || 'Africa/Casablanca' }) };
  return { storage, engine, saved: () => storage.readJsonSafe('user-config', null) };
}

const cases = [];
async function record(name, saved, op, { now, full = false } = {}) {
  NOW = now ?? RealDate.parse('2026-11-30T23:30:00Z');
  draws = [];
  bytes = [];
  const f = engineWith(saved);
  let result;
  try { result = { output: clone(op(f.engine)) }; } catch (e) { result = { error: e.message }; }
  const entry = { name, input: { saved: clone(saved), now: NOW, draws: [...draws], bytes: [...bytes] }, savedHash: sha(f.saved()) };
  if (result.error !== undefined) entry.error = result.error;
  else if (full) entry.output = result.output;
  else entry.outputHash = sha(result.output);
  entry.op = op.spec;
  cases.push(entry);
}
const op = (spec, fn) => Object.assign(fn, { spec });

// ---- settings to start from -----------------------------------------------------------------------------
const loc = (timeZone) => ({ location: { city: 'الرباط', lat: 34.02, lng: -6.84, timeZone } });
const W = (quranWird, tz = 'Africa/Casablanca') => ({ ...loc(tz), quranWird });
const bookmark = (riwaya, surah, ayah) => ({ riwaya, surah, ayah, rangeStart: 10, rangeEnd: 20, spreadStart: 0 });
const savedSets = {
  defaults: null,
  juz29: W({ reading: { unit: 'juz', amount: 1, currentPosition: { juzNumber: 29 } }, hifz: { unit: 'hizb', amount: 2, currentPosition: { hizbNumber: 59 } } }),
  lastJuz: W({ reading: { unit: 'juz', amount: 2, currentPosition: { juzNumber: 30 } } }),
  pages: W({ reading: { unit: 'page', amount: 5, currentPosition: { pageNumber: 600 }, bookmark: bookmark('hafs', 112, 1) } }),
  surahs: W({ reading: { unit: 'surah', amount: 3, currentPosition: { surahNumber: 2 } }, hifz: { unit: 'rub', amount: 4, currentPosition: { rubNumber: 1 }, timingMode: 'fixed', customTime: '05:10' } }),
  random: W({ reading: { mode: 'random', unit: 'hizb', amount: 1 } }),
  randomToday: W({ reading: { mode: 'random', unit: 'hizb', amount: 1, randomDailyWird: { date: '2026-11-30', riwaya: 'hafs', unit: 'hizb', amount: 1, startNumber: 17, endNumber: 17 } } }, 'Etc/UTC'),
  warsh: W({ riwaya: 'warsh', reading: { unit: 'juz', amount: 1, currentPosition: { juzNumber: 3 }, bookmark: bookmark('warsh', 2, 250) } }),
  bookmarked: W({ reading: { unit: 'juz', amount: 1, currentPosition: { juzNumber: 1 }, bookmark: bookmark('hafs', 2, 100) } }),
  prayerTimed: W({ notificationMode: 'reading_only', reading: { unit: 'juz', amount: 1, afterPrayer: 'maghrib', afterPrayerMinutes: 15 }, hifz: { unit: 'juz', amount: 1, afterFajrMinutes: 45 } }, 'Asia/Riyadh'),
};
const prayerData = (tz) => ({
  location: { timeZone: tz },
  prayers: [
    { id: 'fajr', time: '2026-11-30T05:37:00.000Z' }, { id: 'dhuhr', time: '2026-11-30T12:17:30.000Z' },
    { id: 'asr', time: '2026-11-30T14:51:00.000Z' }, { id: 'maghrib', time: '2026-11-30T17:13:59.000Z' },
    { id: 'isha', time: '2026-11-30T18:35:00.000Z' },
  ],
});

(async () => {
  const beforeMorocco = RealDate.parse('2026-09-19T23:30:00Z');
  for (const [name, saved] of Object.entries(savedSets)) {
    await record('status/' + name, saved, op({ fn: 'status', prayerData: null }, (e) => e.getFullStatus()), { full: name === 'juz29' });
    await record('status+prayers/' + name, saved, op({ fn: 'status', prayerData: prayerData('Africa/Casablanca') }, (e) => e.getFullStatus(prayerData('Africa/Casablanca'))));
    await record('advance-reading/' + name, saved, op({ fn: 'advance', type: 'reading', expected: null }, (e) => e.advanceWirdProgress('reading')));
    await record('advance-hifz/' + name, saved, op({ fn: 'advance', type: 'hifz', expected: null }, (e) => e.advanceWirdProgress('hifz')));
    await record('roll/' + name, saved, op({ fn: 'roll' }, (e) => e.rollRandomReadingWird()));
    for (const requested of [1, 30, 604, 0, 2.5]) {
      await record(`position/${name}/${requested}`, saved, op({ fn: 'setPosition', kind: 'reading', requested }, (e) => e.setPosition('reading', requested)));
    }
  }
  await record('status/morocco-before-cutover', savedSets.random, op({ fn: 'status', prayerData: prayerData('Africa/Casablanca') }, (e) => e.getFullStatus(prayerData('Africa/Casablanca'))), { now: beforeMorocco });
  await record('status/riyadh', savedSets.prayerTimed, op({ fn: 'status', prayerData: prayerData('Asia/Riyadh') }, (e) => e.getFullStatus(prayerData('Asia/Riyadh'))), { full: true });
  await record('advance/expected-mismatch', savedSets.juz29, op({ fn: 'advance', type: 'reading', expected: { unit: 'juz', startNumber: 28, endNumber: 28, riwaya: 'hafs' } }, (e) => e.advanceWirdProgress('reading', { unit: 'juz', startNumber: 28, endNumber: 28, riwaya: 'hafs' })));
  await record('advance/expected-match', savedSets.juz29, op({ fn: 'advance', type: 'reading', expected: { unit: 'juz', startNumber: 29, endNumber: 29, riwaya: 'hafs' } }, (e) => e.advanceWirdProgress('reading', { unit: 'juz', startNumber: 29, endNumber: 29, riwaya: 'hafs' })));
  await record('advance/bad-type', null, op({ fn: 'advance', type: 'other', expected: null }, (e) => e.advanceWirdProgress('other')));

  const bookmarks = [
    ['reading', bookmark('hafs', 2, 255), false], ['hifz', bookmark('hafs', 114, 6), false], ['reading', bookmark('hafs', 1, 8), false],
    ['reading', bookmark('warsh', 2, 5), false], ['reading', { riwaya: 'hafs', surah: '2', ayah: 3, rangeStart: 7000, rangeEnd: -1 }, false],
    ['reading', null, false], ['reading', bookmark('hafs', 3, 1), true], ['other', null, false], ['reading', { riwaya: 'x', surah: 1, ayah: 1 }, false],
  ];
  for (const [i, [kind, mark, migrate]] of bookmarks.entries()) {
    for (const start of ['defaults', 'bookmarked']) {
      await record(`bookmark/${start}/${i}`, savedSets[start], op({ fn: 'saveBookmark', kind, bookmark: mark, migrate }, (e) => (e.saveBookmark(kind, clone(mark), migrate), null)));
    }
  }

  const conversions = [
    ['riwaya', 'bookmarked', { riwaya: 'warsh' }],
    ['riwaya-back', 'warsh', { riwaya: 'hafs' }],
    ['unit-juz-page', 'juz29', { reading: { unit: 'page', amount: 4 } }],
    ['unit-page-juz', 'pages', { reading: { unit: 'juz', amount: 1 } }],
    ['unit-surah', 'juz29', { reading: { unit: 'surah', amount: 2 }, hifz: { unit: 'juz', amount: 1 } }],
    ['amount', 'lastJuz', { reading: { amount: 3 } }],
    ['amount-surah', 'surahs', { reading: { amount: 113 } }],
    ['random-unit', 'random', { reading: { unit: 'rub', amount: 2 } }],
    ['bad-unit', 'juz29', { reading: { unit: 'line' } }],
  ];
  for (const [name, start, change] of conversions) {
    const base = savedSets[start];
    await record('convert/' + name, base, op({ fn: 'convert', change }, (e) => {
      const previous = e.storage.getConfig().quranWird;
      const next = e.storage.deepMerge(previous, change);
      return e.convertSettings(previous, next);
    }));
  }

  const validations = [
    {}, { reading: { amount: 31 } }, { reading: { unit: 'page', amount: 604 } }, { hifz: { unit: 'surah', amount: '2' } },
    { reading: { afterPrayer: 'sunrise' } }, { reading: { afterPrayerMinutes: 241 } }, { hifz: { afterFajrMinutes: -1 } },
    { notificationMode: 'sometimes' }, { reading: { timingMode: 'fixed', customTime: '25:00' } }, { reading: { timingMode: 'weekly' } },
    { riwaya: 'qalun' }, { reading: { unit: 'line' } }, { reading: { customTimeEnabled: true, customTime: '06:15' }, hifz: { amount: 2.5 } },
  ];
  for (const [i, raw] of validations.entries()) {
    await record('validate/' + i, null, op({ fn: 'validate', raw }, (e) => e.validateSettings(clone(raw))));
  }

  fs.writeFileSync(path.join(out, 'wird-golden.json'), JSON.stringify({ cases }) + '\n');
  const errors = cases.filter((c) => c.error).length;
  console.log('cases', cases.length, 'errors', errors, 'size', (fs.statSync(path.join(out, 'wird-golden.json')).size / 1024).toFixed(0) + ' KB');
})();
