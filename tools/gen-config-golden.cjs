// Generates the golden parity file for the Rust settings engine (src/config.rs) from the JavaScript engines
// the apps ship today: mihrab-phone/src/platform/mobile-storage.js, mihrab-desktop/src/engines/storage-engine.js,
// notification-settings.js and local-sync-contract.js. Re-run after changing those engines:
//   node mihrab-core/tools/gen-config-golden.cjs
'use strict';
const fs = require('fs');
const path = require('path');

const root = path.resolve(__dirname, '..', '..');
const out = path.join(__dirname, '..', 'tests', 'golden');
const dataOut = path.join(__dirname, '..', 'src', 'data');
fs.mkdirSync(out, { recursive: true });
fs.mkdirSync(dataOut, { recursive: true });

const NOW = 1795990000000;
Date.now = () => NOW;

const Mobile = require(path.join(root, 'mihrab-phone/src/platform/mobile-storage.js'));
const MobileStorage = Mobile.MobileStorage || Mobile;
const DesktopStorage = require(path.join(root, 'mihrab-desktop/src/engines/storage-engine.js'));
const Notice = require(path.join(root, 'mihrab-phone/src/engines/notification-settings.js'));
const Contract = require(path.join(root, 'mihrab-phone/src/engines/local-sync-contract.js'));

const clone = (v) => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)));
// Scratch directories stay inside the repository (removed at the end).
const tmp = fs.mkdtempSync(path.join(out, '.tmp-'));

function phone(saved) {
  const m = new MobileStorage({});
  m.clear();
  if (saved !== undefined) m.writeJsonSafe('user-config', clone(saved));
  return m;
}
function desktop(saved) {
  const dir = fs.mkdtempSync(path.join(tmp, 'd-'));
  const d = new DesktopStorage(path.join(root, 'mihrab-desktop'), dir);
  const file = path.join(dir, 'data', 'user-config.json');
  fs.rmSync(file, { force: true }); // the shipped seed is the platform's first-run file, not part of the engine
  if (saved !== undefined) fs.writeFileSync(file, JSON.stringify(saved));
  return d;
}
function run(fn) {
  try {
    return { output: clone(fn()) };
  } catch (e) {
    return { error: e.message };
  }
}

const defaults = { phone: phone().getDefaultConfig(), desktop: desktop().getDefaultConfig() };
fs.writeFileSync(path.join(dataOut, 'config-defaults.json'), JSON.stringify(defaults, null, 2) + '\n');

// ---- inputs -------------------------------------------------------------------------------------------
const notifications = [
  {},
  { prePrayerMinutes: '20', fridayPrePrayerMinutes: 10 },
  { prePrayerMinutes: null, prayerEnabled: false, prayers: { fajr: false, friday: 0 } },
  { prePrayerMinutes: 999, prePrayerOverrides: { fajr: { enabled: false, minutes: '5' }, isha: { minutes: 0 } } },
  { prePrayerMinutes: 'abc', dailyVideoAfterIshaMinutes: 30, lessons: { enabled: false, timingMode: '' } },
  { prePrayerMinutes: 12.9, lessons: { timingMode: 'fixed', customTime: '21:30', prayer: 'maghrib', minutesAfter: null } },
  { prePrayerMinutes: true, fridayPrePrayerMinutes: [], lessons: { minutesAfter: 300 } },
  { prePrayerEnabled: false, fridayPrePrayerEnabled: false, extra: { keep: 1 } },
];
const configs = notifications.map((n, i) => ({
  ...(i % 2 ? { screenLock: { enabled: true, lockDurationMinutes: 5, minutesBeforeAdhan: 15 } } : {}),
  notifications: n,
  ...(i === 3 ? { accessibility: { reduceMotion: true } } : {}),
}));
const validateCases = [
  { notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 60 } },
  { notifications: { prePrayerMinutes: 0, fridayPrePrayerMinutes: 60 } },
  { notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 29 } },
  { notifications: { prePrayerMinutes: 15.5, fridayPrePrayerMinutes: 60 } },
  { notifications: { prePrayerMinutes: '15', fridayPrePrayerMinutes: '60' } },
  { notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 60, prePrayerOverrides: { asr: { minutes: 500 } } } },
  { notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 60, lessons: { timingMode: 'later', prayer: 'isha' } } },
  { notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 60, lessons: { timingMode: 'prayer', prayer: 'sunrise' } } },
  { notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 60, lessons: { timingMode: 'prayer', prayer: 'isha', minutesAfter: 241 } } },
  { notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 60, lessons: { timingMode: 'fixed', prayer: 'isha', customTime: '24:00' } } },
  { notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 60, lessons: { timingMode: 'fixed', prayer: 'isha', customTime: '07:05' } } },
  {},
];
const mergeCases = [
  [{ a: 1, b: { c: 2, d: [1, 2] } }, { b: { c: 3, d: [9] }, e: { f: 1 } }],
  [{ a: { b: 1 } }, { a: null }],
  [{ a: [1, { x: 1 }] }, { a: { 0: 5 } }],
  [{ a: 1 }, 'text'],
  ['text', { a: 1 }],
  [{ a: { b: { c: 1 } } }, { a: { b: { d: 2 } }, z: [] }],
  [{ 10: 'ten', b: 1, 2: 'two' }, { a: 0, 1: 'one' }],
];
const channel = (id, name) => ({ channelId: id, name });
const editCases = [
  [{}, { youtube: { channels: [channel('UCa', 'A')] } }],
  [{ syncClocks: { channels: { UCa: NOW + 50 } }, youtube: { channels: [channel('UCa', 'A')] } }, { youtube: { channels: [channel('UCa', 'B')] } }],
  [{ notifications: { customReminders: [{ id: 'r1', t: 1 }] } }, { notifications: { customReminders: [] } }],
  [{ quranWird: { riwaya: 'hafs' } }, { quranWird: { riwaya: 'warsh' } }],
  [{ sharedSettings: { language: 'ar', theme: 'x' } }, { sharedSettings: { language: 'fr', theme: 'x', mode: 'dark' } }],
  [{ location: { city: 'a' } }, { location: { city: 'b' } }],
  [{ youtube: { channels: [channel('2', 'n'), channel('1', 'm')] } }, { youtube: { channels: [channel('1', 'z')] } }],
];

const cases = [];
for (const c of configs) cases.push({ fn: 'normalize', input: c, ...run(() => Notice.normalizeConfig(clone(c))) });
for (const c of validateCases) cases.push({ fn: 'validate', input: c, ...run(() => (Notice.validateConfig(clone(c)), null)) });
for (const [a, b] of mergeCases) cases.push({ fn: 'deepMerge', input: [a, b], ...run(() => phone().deepMerge(clone(a), clone(b))) });
for (const [a, b] of editCases) {
  cases.push({ fn: 'recordEdits', input: [a, b, NOW], ...run(() => Contract.recordEdits(clone(a), clone(b), undefined, NOW)) });
  cases.push({ fn: 'recordEdits', input: [a, b, null], ...run(() => Contract.recordEdits(clone(a), clone(b), undefined, null)) });
}
const saved = [
  undefined,
  {},
  { location: { city: 'الرباط', lat: 34.02 }, notifications: { prePrayerMinutes: 10 } },
  { youtube: { channels: [channel('UC6vT9L5A1pD0vA-ZfOaQG6w', 'قناة الدروس الإسلامية المختارة'), channel('UCx', 'X')] } },
  { screenLock: { enabled: true }, accessibility: { reduceMotion: true }, sharedSettings: { language: 'fr' } },
];
const patches = [
  [{ notifications: { prePrayerMinutes: 25 } }, false, undefined],
  [{ youtube: { channels: [channel('UCnew', 'New')] } }, false, undefined],
  [{ sharedSettings: { language: 'en' } }, true, undefined],
  [{ sharedSettings: { theme: 't2' } }, false, { language: 'ar', theme: 't1', mode: 'light' }],
  [{ notifications: { prePrayerMinutes: 0 } }, false, undefined],
  [{ quranWird: { notificationMode: 'none' }, screenLock: { lockDurationMinutes: 9 } }, false, undefined],
];
for (const platform of ['phone', 'desktop']) {
  const make = platform === 'phone' ? phone : desktop;
  for (const s of saved) cases.push({ fn: 'getConfig', input: [platform, s ?? null], ...run(() => make(s).getConfig()) });
  for (const s of saved) {
    for (const [patch, fromSync, previous] of patches) {
      cases.push({
        fn: 'saveConfig',
        input: [platform, s ?? null, patch, fromSync, previous ?? null, NOW],
        ...run(() => make(s).saveConfig(clone(patch), fromSync, clone(previous))),
      });
    }
  }
}
fs.writeFileSync(path.join(out, 'config-golden.json'), JSON.stringify({ now: NOW, cases }, null, 1) + '\n');
fs.rmSync(tmp, { recursive: true, force: true });
console.log('cases', cases.length, '-> tests/golden/config-golden.json; defaults -> src/data/config-defaults.json');
