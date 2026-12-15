// Golden parity file for the small engines (src/performance.rs, src/resource.rs, src/feedback.rs), generated from
// the JavaScript the apps ship today: performance-engine.js, resource-engine.js (phone and desktop),
// bug-report-engine.js (phone and desktop) and project-info-engine.js.   node mihrab-core/tools/gen-small-golden.cjs
'use strict';
const fs = require('fs');
const path = require('path');

const root = path.resolve(__dirname, '..', '..');
const out = path.join(__dirname, '..', 'tests', 'golden');
const NOW = '2026-11-30T12:34:56.000Z';
const RealDate = Date;
global.Date = class extends RealDate {
  constructor(...a) { super(...(a.length ? a : [NOW])); }
  static now() { return new RealDate(NOW).getTime(); }
};
const req = (p) => require(path.join(root, p));
const Perf = req('mihrab-phone/src/engines/performance-engine.js');
const PhoneRes = req('mihrab-phone/src/engines/resource-engine.js');
const DeskRes = req('mihrab-desktop/src/engines/resource-engine.js');
const PhoneBug = req('mihrab-phone/src/engines/bug-report-engine.js');
const DeskBug = req('mihrab-desktop/src/engines/bug-report-engine.js');
const Project = req('mihrab-phone/src/engines/project-info-engine.js');
const { reportSections } = req('mihrab-phone/src/ui/report-taxonomy.js');
const run = (fn) => { try { return { output: JSON.parse(JSON.stringify(fn() ?? null)) }; } catch (e) { return { error: e.message }; } };
const cases = [];

// performance
const hardware = [{ memoryGB: 4, logicalCores: 8 }, { memoryGB: 16, logicalCores: 2 }, { memoryGB: 8, logicalCores: 8 }, { memoryGB: 32, logicalCores: 12 },
  { memoryGB: 0, logicalCores: 8 }, { memoryGB: 12, logicalCores: 6 }, { memoryGB: 16, logicalCores: 8 }, { memoryGB: 8.6, logicalCores: 5 }];
const signals = [{}, { powerSaver: true }, { framePacing: 'poor' }, { pressure: 2 }, { lowBattery: true }, { reducedMotion: true },
  { graphics: 'software' }, { graphics: 'unavailable' }, { framePacing: 'mixed' }, { pressure: 1 }, { powerSaver: 'yes' }];
for (const hw of hardware) for (const s of signals) {
  for (const level of [undefined, 'auto', 'full', 'eco', 'turbo']) {
    cases.push({ fn: 'performance', input: { hw, signals: s, config: level === undefined ? {} : { performance: { level } } }, ...run(() => Perf.resolve(level === undefined ? {} : { performance: { level } }, hw, s)) });
  }
}

// resources
const urls = ['https://www.youtube.com/watch?v=x', 'https://i.ytimg.com/a.jpg', 'https://youtu.be/x', 'https://notyoutube.com/x', 'https://hadeethenc.com/api', 'https://x.hadeethenc.com',
  'https://habous.gov.ma/x', 'https://api.aladhan.com/v1', 'https://ipwho.is/', 'https://ipapi.co/json', 'https://github.com/Mohamed2006-Dev/mihrab-app/releases/download/v1/a.opus',
  'https://github.com/Mohamed2006-Dev/mihrab-app/releases/download/v1/FATIHA.JSON', 'https://github.com/x/mihrab-app/releases/download/a.mp3', 'https://objects.githubusercontent.com/x/y.opus',
  'https://api.openai.com/v1', 'https://api.anthropic.com/v1/messages', 'https://example.com', 'not a url', 'HTTPS://WWW.YOUTUBE.COM/X'];
// The native phone has no prayer-site or IP-location traffic: those hosts are "other" and the two categories are gone.
const strip = (config) => {
  const c = JSON.parse(JSON.stringify(config));
  if (c.network?.categories) { delete c.network.categories.prayer; delete c.network.categories.location; }
  return c;
};
const NativePhoneRes = {
  categoryFor: (url) => { const c = PhoneRes.categoryFor(url); return c === 'prayer' || c === 'location' ? 'other' : c; },
  policy: (config) => { const p = PhoneRes.policy(strip(config)); delete p.categories.prayer; delete p.categories.location; return p; },
  allowed: (config, c) => PhoneRes.allowed(strip(config), c),
  ResourceEngine: PhoneRes.ResourceEngine,
};
for (const [platform, R] of [['phone', NativePhoneRes], ['desktop', DeskRes]]) {
  for (const url of urls) cases.push({ fn: 'category', input: { platform, url }, output: R.categoryFor(url) });
  for (const network of [undefined, { enabled: false }, { categories: { youtube: false, other: false } }, { showChart: false, categories: { prayer: false } }]) {
    const config = network === undefined ? {} : { network };
    cases.push({ fn: 'policy', input: { platform, config }, output: R.policy(config) });
    for (const c of ['youtube', 'prayer', 'recitation', 'assistant', 'other', 'unknown'])
      cases.push({ fn: 'allowed', input: { platform, config, category: c }, output: R.allowed(config, c) });
  }
  // usage recording on a fixed clock
  const storage = { dataDir: '', readJsonSafe: (_, f) => JSON.parse(JSON.stringify(f)), getConfig: () => ({}) };
  const engine = new R.ResourceEngine(storage);
  engine.usage = { since: '2026-10-01T00:00:00.000Z', hourlySince: '2026-10-01T00:00:00.000Z', unknownResponses: 2,
    days: { '2026-10-20': { youtube: 5 }, '2026-10-26': { other: 1 }, '2026-11-30': { hadith: 10 } }, hours: { '2026-10-25T10': { other: 3 }, '2026-11-30T12': { hadith: 10 } } };
  engine.flush = async () => {};
  const steps = [['youtube', 100, false], ['youtube', '50', false], ['other', -3, true], ['prayer', 'abc', false], ['hadith', 2.5, false]];
  const after = [];
  for (const [c, b, u] of steps) { engine.record(c, b, u); after.push(JSON.parse(JSON.stringify(engine.usage))); }
  clearTimeout(engine.timer);
  cases.push({ fn: 'record', input: { platform, start: { since: '2026-10-01T00:00:00.000Z', hourlySince: '2026-10-01T00:00:00.000Z', unknownResponses: 2,
    days: { '2026-10-20': { youtube: 5 }, '2026-10-26': { other: 1 }, '2026-11-30': { hadith: 10 } }, hours: { '2026-10-25T10': { other: 3 }, '2026-11-30T12': { hadith: 10 } } }, steps, now: NOW }, output: after });
}

// bug reports
const reports = [
  { channel: 'github', type: 'Bug', section: 'local-sync', description: 'المزامنة تتوقف\nبعد الربط & لا تعود', note: '', includeContext: true },
  { channel: 'google', type: 'Content', section: 'hadith-content', description: 'خطأ في درجة حديث', note: 'ملاحظة + إضافية', includeContext: false },
  { channel: 'google', type: 'Enhancement', section: 'new-feature', description: 'ميزة', note: '  ', includeContext: true },
  { channel: 'github', type: 'Bug', section: 'hadith-content', description: 'x', note: '', includeContext: false },
  { channel: 'mail', type: 'Bug', section: 'local-sync', description: 'x', note: '' },
  { channel: 'github', type: 'Bug', section: 'local-sync', description: '   ', note: '' },
  { channel: 'github', type: 'Bug', section: 'local-sync', description: 'x'.repeat(8001), note: '' },
  { channel: 'github', type: 'Bug', section: 'local-sync', description: 'ok', note: 'n'.repeat(301) },
];
const context = { version: '1.0.4', platform: 'android', empty: '', zero: 0, device: 'Infinix X6833B' };
for (const [platform, B] of [['phone', PhoneBug], ['desktop', DeskBug]]) {
  for (const r of reports) cases.push({ fn: 'report', input: { platform, report: r, issues: null, context }, ...run(() => B.buildReport(r, undefined, context)) });
  for (const issues of ['https://github.com/a/b/issues/new/', 'https://github.com/a/b', 'http://github.com/a/b/issues', 'https://u:p@github.com/a/b/issues'])
    cases.push({ fn: 'report', input: { platform, report: reports[0], issues, context }, ...run(() => B.buildReport(reports[0], issues, context)) });
}

// support links
const links = [
  { GitHub: 'Mohamed2006-Dev', Instagram: '@mihrab.app', GMAIL: 'mailto:a.b@c.org', paypal: 'paypal.me/medr19' },
  { gitHub: 'https//github.com/x', instagram: 'https://evil.com/x', gmail: 'not an email', paypal: 'https://www.paypal.com/paypalme/x' },
  { gitHub: 'https://github.com/', instagram: 'https://instagram.com:444/x', gmail: ' a@b.co ', paypal: 'https://u@paypal.me/x' },
  { gitHub: 'www.github.com/a?b=1#c', instagram: '', gmail: 'a@b', paypal: 'ftp://paypal.me/x' }, null, 'text',
];
for (const l of links) cases.push({ fn: 'links', input: l, output: Project.sanitize(l) });

fs.writeFileSync(path.join(out, 'small-golden.json'), JSON.stringify({ now: NOW, reportSections, cases }) + '\n');
console.log('cases', cases.length, 'errors', cases.filter((c) => c.error).length);
