// Golden parity file for the Rust hadith engine (src/hadith.rs), generated from the JavaScript engine the
// apps ship today (mihrab-phone/src/engines/hadith-engine.js) on the real seed and sharh data.
//   node mihrab-core/tools/gen-hadith-golden.cjs
// Randomness, time and the HadeethEnc responses are fixed so the Rust engine can replay every case.
'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const root = path.resolve(__dirname, '..', '..');
const out = path.join(__dirname, '..', 'tests', 'golden');
const NOW_ISO = '2026-11-30T12:00:00.000Z';
const RealDate = Date;
global.Date = class extends RealDate {
  constructor(...a) { super(...(a.length ? a : [NOW_ISO])); }
  static now() { return new RealDate(NOW_ISO).getTime(); }
};

const seeds = JSON.parse(fs.readFileSync(path.join(root, 'mihrab-phone/data/seed-hadiths.json'), 'utf8'));
const sharh = JSON.parse(fs.readFileSync(path.join(root, 'mihrab-phone/data/local-hadith-sharh.json'), 'utf8'));
global.window = { __MIHRAB_SEED_HADITHS__: seeds, __MIHRAB_HADITH_SHARH__: sharh };

const Mobile = require(path.join(root, 'mihrab-phone/src/platform/mobile-storage.js'));
const MobileStorage = Mobile.MobileStorage || Mobile;
const HadithEngine = require(path.join(root, 'mihrab-phone/src/engines/hadith-engine.js'));

// Deterministic Math.random: the Rust engine receives the same draws.
let draws = [];
let seed = 20261130;
const nextRandom = () => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  const r = seed / 2147483648;
  draws.push(r);
  return r;
};
Math.random = nextRandom;

const sha = (v) => crypto.createHash('sha256').update(JSON.stringify(v), 'utf8').digest('hex');
const clone = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));
const run = (fn) => {
  try { return { output: clone(fn()) }; } catch (e) { return { error: e.message }; }
};
const runAsync = async (fn) => {
  try { return { output: clone(await fn()) }; } catch (e) { return { error: e.message }; }
};
function fresh(cached) {
  window.__MIHRAB_SEED_HADITHS__ = clone(seeds);
  const storage = new MobileStorage({});
  storage.clear();
  if (cached !== undefined) storage.writeJsonSafe('hadith-cache', clone(cached));
  storage.hadithCachePath = 'hadith-cache';
  const engine = new HadithEngine(storage, '');
  return { storage, engine, db: () => storage.readJsonSafe('hadith-cache', null) };
}

(async () => {
  const cases = [];
  const push = (c) => cases.push(c);

  // --- opening the library from various stored states -----------------------------------------------
  const longText = 'كلمة '.repeat(210);
  const cachedStates = {
    none: undefined,
    seedBundled: { hadiths: seeds.slice(0, 3).map((h) => ({ ...h, sourceType: 'seed_bundled' })), shownFingerprints: [], currentHadith: null, lastPrayerKey: null },
    withLong: { hadiths: [seeds[0], { ...seeds[1], text: longText }], shownFingerprints: [seeds[0].fingerprint], currentHadith: { ...seeds[1], text: longText }, lastPrayerKey: 'fajr' },
    synced: { hadiths: seeds.slice(5, 9), shownFingerprints: [seeds[5].fingerprint], currentHadith: seeds[6], lastPrayerKey: 'asr', lastSyncedAt: '2026-11-01T00:00:00.000Z' },
  };
  for (const [name, cached] of Object.entries(cachedStates)) {
    const f = fresh(cached);
    f.engine.getDatabase(); // every engine call starts with getDatabase(); this is the settled state
    push({ fn: 'open', name, input: { cached: clone(cached) }, output: { dbHash: sha(f.db()), count: f.db().hadiths.length } });
  }

  // --- read-only queries on the default library ------------------------------------------------------
  const base = fresh();
  const db0 = clone((base.engine.getDatabase(), base.db()));
  push({ fn: 'state', input: { db: 'default' }, ...run(() => base.engine.buildState(base.engine.getDatabase())) });
  for (const [query, offset, limit] of [
    ['', 0, 24], ['', 360, 24], ['', 'abc', 100], ['', -5, 0], ['الصلاة', 0, 48], ['الصدقة', 24, 24],
    ['إنما الأعمال بالنيات', 0, 10], ['xyz-not-there', 0, 24], ['  البخاري  ', 0, 5], ['أبي هريرة', 10, 7],
  ]) push({ fn: 'library', input: { query, offset, limit }, ...run(() => base.engine.getHadithLibrary({ query, offset, limit })) });
  // Every hadith's details (sharh resolution on the real data), compared by hash, a few in full.
  const detailHashes = {};
  for (const h of db0.hadiths) detailHashes[h.id] = sha(base.engine.getExportHadith(h.id));
  push({ fn: 'detailsAll', input: {}, output: detailHashes });
  for (const h of db0.hadiths.slice(0, 4)) push({ fn: 'details', input: { key: h.id }, ...run(() => base.engine.getExportHadith(h.id)) });
  push({ fn: 'details', input: { key: 'nope' }, ...run(() => base.engine.getExportHadith('nope')) });
  push({ fn: 'details', input: { key: null }, ...run(() => base.engine.getExportHadith(null)) });
  for (const h of db0.hadiths.slice(0, 3)) {
    push({ fn: 'markdown', input: { key: h.fingerprint, includeSharh: true }, ...run(() => base.engine.formatHadithMarkdown(h.fingerprint, true)) });
    push({ fn: 'markdown', input: { key: h.id, includeSharh: false }, ...run(() => base.engine.formatHadithMarkdown(h.id, false)) });
  }
  push({ fn: 'sourceUrl', input: { key: db0.hadiths[0].id }, ...run(() => base.engine.getHadithSourceUrl(db0.hadiths[0].id)) });
  push({ fn: 'sourceUrl', input: { key: 'missing' }, ...run(() => base.engine.getHadithSourceUrl('missing')) });
  for (const text of [
    'قال رسول الله ﷺ: «إنما الأعمال بالنيات»', '<b>الْحَمْدُ</b> لِلَّهِ&nbsp;&amp;&#1575;&#x644; &laquo;x&raquo;',
    'ﷲ ﻻ ﺃﺣﺪ', 'ABC Def 123 ٤٥٦ ـــ', 'و' + 'ٔ' + 'ا' + 'ٓ', '', '&#0; &#x110000; &quot;q&quot;',
  ]) push({ fn: 'normalizeSharhText', input: { text }, output: base.engine.normalizeSharhText(text) });

  // --- selection and rotation ------------------------------------------------------------------------
  for (const key of [db0.hadiths[7].fingerprint, 'zzz']) {
    const f = fresh();
    push({ fn: 'select', input: { key }, ...run(() => f.engine.selectStoredHadith(key)), dbHash: sha(f.db()) });
  }
  {
    const f = fresh();
    f.engine.getDatabase();
    const steps = [];
    draws = [];
    const keys = ['fajr', 'fajr', 'dhuhr', 'asr', 'asr', 'maghrib', 'isha'];
    for (let i = 0; i < 800; i++) {
      const key = keys[i % keys.length];
      const force = i % 11 === 0;
      const before = draws.length;
      const state = f.engine.getHadithForPrayer(key, force);
      steps.push({ key, force, random: draws.slice(before), id: state.hadith?.id, shown: state.shownCount, remaining: state.remainingCount });
    }
    push({ fn: 'rotation', input: { steps: steps.map(({ key, force, random }) => ({ key, force, random })) }, output: steps.map(({ id, shown, remaining }) => ({ id, shown, remaining })), dbHash: sha(f.db()) });
  }

  // --- HadeethEnc rows, search sync and enrichment (responses fixed) ----------------------------------
  const apiRow = (id, extra = {}) => ({
    id: String(id),
    hadeeth: 'عن أبي هريرة رضي الله عنه قال: قال رسول الله ﷺ: «حديث رقم ' + id + ' للاختبار»',
    attribution: 'رواه البخاري',
    grade: 'صحيح',
    explanation: '<p>شرح الحديث ' + id + '</p>',
    words_meanings: [{ word: 'كلمة', meaning: 'معنى' }, { word: '', meaning: 'x' }],
    hints: ['فائدة &amp; أولى', 7],
    ...extra,
  });
  const rows = [
    apiRow(9001), apiRow(9002, { hadeeth: 'عن عائشة رضي الله عنها قالت: كان النبي ﷺ يصلي' }), apiRow(9003, { muhaddith: 'الألباني' }),
    apiRow(9004, { grade: '' }), apiRow(9005, { explanation: '' }), apiRow(9006, { hadeeth: longText }),
    apiRow(9007, { hadeeth: 'قال عمر: إنما الأعمال' }), apiRow(9008, { hadith_text: 'عن أنس قال: نص بديل', hadeeth: '' }),
  ];
  for (const r of rows) push({ fn: 'fromHadeethEnc', input: { row: r }, ...run(() => base.engine.fromHadeethEnc(r)) });

  const mockFetch = (responses) => async (url) => {
    const r = responses.find(([prefix]) => url.startsWith(prefix));
    if (!r) return { ok: false, status: 404, json: async () => null };
    return { ok: r[2] !== false, status: r[2] === false ? 500 : 200, json: async () => clone(r[1]) };
  };
  const S = 'https://hadeethenc.com/api/v1/hadeeths/search/';
  const M = 'https://hadeethenc.com/api/v1/hadeeths/multiple/';
  const syncCases = [
    ['ok', 'الصلاة', [[S, [{ id: '9001' }, { id: '9003' }, { id: '9001' }, { id: null }]], [M, [rows[0], rows[2]]]]],
    ['existing', 'تحديث', [[S, [{ id: db0.hadiths[0].id.replace('hadeethenc_', '') }]], [M, [apiRow(db0.hadiths[0].id.replace('hadeethenc_', ''))]]]],
    ['empty', '  ', []],
    ['noResults', 'لا شيء', [[S, { suggestions: { id: null } }]]],
    ['badSearch', 'سيء', [[S, { error: 1 }]]],
    ['httpError', 'خطأ', [[S, [], false]]],
    ['partial', 'ناقص', [[S, [{ id: '9001' }, { id: '9004' }]], [M, [rows[0], rows[3]]]]],
    ['badDetails', 'تفاصيل', [[S, [{ id: '9001' }]], [M, { x: 1 }]]],
  ];
  for (const [name, query, responses] of syncCases) {
    const f = fresh();
    f.engine.getDatabase();
    f.engine.setFetchFn(mockFetch(responses));
    const result = await runAsync(() => f.engine.syncFromHadeethEncApi(query));
    push({ fn: 'sync', name, input: { query, responses: responses.map(([url, body, ok]) => ({ url, body, ok: ok !== false })) }, ...result, dbHash: sha(f.db()) });
  }
  {
    const target = db0.hadiths[2];
    const num = target.id.replace('hadeethenc_', '');
    const enrichCases = [
      ['force', true, [{ url: M, body: [apiRow(num, { grade: 'حسن' })], ok: true }]],
      ['noForce', false, []],
      ['missing', true, [{ url: M, body: [], ok: true }]],
      ['httpError', true, [{ url: M, body: null, ok: false }]],
      ['unknownKey', true, []],
    ];
    for (const [name, force, responses] of enrichCases) {
      const f = fresh();
      f.engine.getDatabase();
      f.engine.setFetchFn(mockFetch(responses.map((r) => [r.url, r.body, r.ok])));
      const key = name === 'unknownKey' ? 'hadeethenc_0' : target.id;
      push({ fn: 'enrich', name, input: { key, force, responses }, ...(await runAsync(() => f.engine.enrichStoredHadith(key, { force }))), dbHash: sha(f.db()) });
    }
  }

  fs.writeFileSync(path.join(out, 'hadith-golden.json'), JSON.stringify({ now: NOW_ISO, cases }) + '\n');
  console.log('cases', cases.length, 'size', (fs.statSync(path.join(out, 'hadith-golden.json')).size / 1048576).toFixed(1) + ' MB');
})();
