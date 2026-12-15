// Golden parity file for the Rust notification planner (src/notify.rs), generated from the JavaScript the apps
// ship today: mihrab-phone/src/platform/mobile-notifications.js (schedulePrayerAlarms), custom-reminders.js
// (phone and desktop) and notification-settings.js.   node mihrab-core/tools/gen-notify-golden.cjs
// The native plugin is a recorder: the golden output is exactly the list that would be handed to Android.
'use strict';
const fs = require('fs');
const path = require('path');

const root = path.resolve(__dirname, '..', '..');
const out = path.join(__dirname, '..', 'tests', 'golden');
const RealDate = Date;
let NOW = RealDate.parse('2026-11-30T10:00:00Z');
global.Date = class extends RealDate {
  constructor(...a) { super(...(a.length ? a : [NOW])); }
  static now() { return NOW; }
  static parse(s) { return RealDate.parse(s); }
  static UTC(...a) { return RealDate.UTC(...a); }
};

const MobileNotifications = require(path.join(root, 'mihrab-phone/src/platform/mobile-notifications.js'));
const Policy = require(path.join(root, 'mihrab-phone/src/engines/notification-settings.js'));
const PhoneCustom = require(path.join(root, 'mihrab-phone/src/engines/custom-reminders.js'));
const DesktopCustom = require(path.join(root, 'mihrab-desktop/src/engines/custom-reminders.js'));
const clone = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));

const MIN = 60000;
function day(dateIso, zone, times, isFriday = false, extra = {}) {
  return {
    date: new Date(dateIso),
    data: {
      isFriday,
      location: { timeZone: zone, ...extra },
      prayers: Object.entries(times).map(([id, t]) => ({ id, time: t })),
    },
  };
}
const tangier = (d, friday) => day(d + 'T12:00:00Z', 'Africa/Casablanca', {
  fajr: d + 'T06:21:00Z', sunrise: d + 'T07:51:00Z', dhuhr: d + 'T13:17:40Z', asr: d + 'T15:51:00Z', maghrib: d + 'T18:13:00Z', isha: d + 'T19:35:00Z',
}, friday);
const days = [tangier('2026-11-29'), tangier('2026-11-30'), tangier('2026-12-01'), tangier('2026-12-02', false), tangier('2026-12-03')];
const fridayDays = [tangier('2026-12-03'), tangier('2026-12-04', true), tangier('2026-12-05'), tangier('2026-12-06')];
const nyDays = ['2026-03-07', '2026-03-08', '2026-03-09', '2026-03-10'].map((d) => day(d + 'T17:00:00Z', 'America/New_York', {
  fajr: d + 'T10:40:00Z', dhuhr: d + 'T17:10:00Z', asr: d + 'T20:20:00Z', maghrib: d + 'T23:05:00Z', isha: d + 'T00:25:00Z',
}));
const moroccoBefore = ['2026-09-18', '2026-09-19', '2026-09-20', '2026-09-21'].map((d) => day(d + 'T12:00:00Z', 'Africa/Casablanca', {
  fajr: d + 'T04:50:00Z', dhuhr: d + 'T12:30:00Z', asr: d + 'T16:00:00Z', maghrib: d + 'T18:40:00Z', isha: d + 'T20:00:00Z',
}));

const recOk = { videoId: 'abcdefghijk', channelId: 'UCx', title: 'درس اليوم' };
const recBad = { videoId: 'short', channelId: 'UCx', title: 'x' };
const reminder = (id, type, mode, more) => ({ id, type, mode, start: RealDate.parse('2026-11-01T00:00:00Z'), ...more });
const base = (n = {}, rest = {}) => ({
  location: { timeZone: 'Africa/Casablanca' },
  youtube: { channels: [{ channelId: 'UCx', name: 'X' }] },
  quranWird: { notificationMode: 'both', reading: {}, hifz: {} },
  ...rest,
  notifications: { prePrayerMinutes: 15, fridayPrePrayerMinutes: 60, playAdhanAudio: true, ...n },
});
const configs = {
  defaults: base(),
  noAudio: base({ playAdhanAudio: false, prayers: { asr: false } }),
  prayerOff: base({ prayerEnabled: false, prePrayerEnabled: false }),
  overrides: base({ prePrayerOverrides: { fajr: { enabled: false }, isha: { minutes: 40 } }, prePrayerMinutes: 25 }),
  quranFixed: base({}, { quranWird: { notificationMode: 'both', reading: { timingMode: 'fixed', customTime: '21:30' }, hifz: { customTimeEnabled: true, customTime: '05:05' } } }),
  quranPrayer: base({}, { quranWird: { notificationMode: 'hifz_only', reading: { afterPrayer: 'maghrib', afterPrayerMinutes: 20 }, hifz: { afterPrayer: 'dhuhr', afterFajrMinutes: 50 } } }),
  lessonsFixed: base({ lessons: { enabled: true, timingMode: 'fixed', customTime: '22:10' } }),
  lessonsOff: base({ lessons: { enabled: false } }),
  custom: base({
    customReminders: [
      reminder('rem-fixed-1', 'hadith', 'fixed', { clock: '19:35' }),
      reminder('rem-prayer-1', 'adhkar', 'prayer', { prayer: 'asr', offset: 0 }),
      reminder('rem-prayer-2', 'adhkar', 'prayer', { prayer: 'asr', offset: 1 }),
      reminder('rem-every-6', 'hadith', 'interval', { hours: 6 }),
      reminder('rem-video-01', 'video', 'fixed', { clock: '22:00', durationSeconds: 20 }),
    ],
  }),
  customBad: base({ customReminders: [reminder('bad', 'hadith', 'fixed', { clock: '07:00' })] }),
};

(async () => {
  const cases = [];

  // ---- full alarm plans (schedulePrayerAlarms) ----------------------------------------------------------
  const scenarios = [
    ['tangier', days, NOW, days[1]],
    ['friday', fridayDays, RealDate.parse('2026-12-04T05:00:00Z'), fridayDays[1]],
    ['newYorkDst', nyDays, RealDate.parse('2026-03-08T05:00:00Z'), nyDays[1]],
    ['moroccoCutover', moroccoBefore, RealDate.parse('2026-09-19T10:00:00Z'), moroccoBefore[1]],
  ];
  for (const [scenario, dayList, now, today] of scenarios) {
    for (const [name, config] of Object.entries(configs)) {
      for (const [recName, rec] of [['rec', recOk], ['noRec', recBad]]) {
        for (const exact of [true, false]) {
          if (!exact && name !== 'defaults') continue;
          NOW = now;
          const scheduled = [];
          const n = new MobileNotifications({});
          n.plugin = {
            checkPermissions: async () => ({ display: 'granted' }),
            createChannel: async () => {},
            getPending: async () => ({ notifications: [] }),
            cancel: async () => {},
            schedule: async ({ notifications }) => { scheduled.push(...notifications); },
            ...(exact ? {} : { checkExactNotificationSetting: async () => ({ exact_alarm: 'denied' }) }),
          };
          let result;
          try {
            await n.schedulePrayerAlarms(today.data, clone(config), null, rec, dayList, new Date(now));
            result = { output: clone(scheduled) };
          } catch (e) { result = { error: e.message }; }
          cases.push({
            fn: 'plan',
            name: `${scenario}/${name}/${recName}/${exact ? 'exact' : 'inexact'}`,
            input: { today: clone(today.data), config: clone(config), recommendation: rec, days: clone(dayList), appNow: now, now, exact },
            ...result,
          });
        }
      }
    }
  }
  // no prayer data at all
  cases.push({ fn: 'plan', name: 'empty', input: { today: { location: {} }, config: configs.defaults, recommendation: null, days: [], appNow: NOW, now: NOW, exact: true }, output: [] });

  // ---- custom reminders: validation, unique, both platforms' plans -------------------------------------
  const validations = [
    [], new Array(9).fill(0).map((_, i) => reminder('rem-many-' + i, 'hadith', 'fixed', { clock: '07:00' })),
    new Array(6).fill(0).map((_, i) => reminder('rem-int-' + i, 'hadith', 'interval', { hours: 2 })),
    [reminder('dup-dup-dup', 'hadith', 'fixed', { clock: '07:00' }), reminder('dup-dup-dup', 'hadith', 'fixed', { clock: '08:00' })],
    [reminder('rem-type-x', 'other', 'fixed', { clock: '07:00' })], [{ id: 'rem-no-start', type: 'hadith', mode: 'fixed', clock: '07:00' }],
    [reminder('rem-dur-xx', 'hadith', 'fixed', { clock: '07:00', durationSeconds: 61 })], [reminder('rem-hours-1', 'hadith', 'interval', { hours: 1 })],
    [reminder('rem-clock-x', 'hadith', 'fixed', { clock: '7:00' })], [reminder('rem-prayer-x', 'hadith', 'prayer', { prayer: 'sunrise', offset: 5 })],
    [reminder('rem-mode-xx', 'hadith', 'weekly', {})], [reminder(12345678, 'hadith', 'fixed', { clock: '07:00' })],
    configs.custom.notifications.customReminders,
  ];
  for (const rows of validations) {
    let r; try { PhoneCustom.validate(clone(rows)); r = { output: null }; } catch (e) { r = { error: e.message }; }
    cases.push({ fn: 'validateReminders', input: { rows: clone(rows) }, ...r });
  }
  const dupRows = [...configs.custom.notifications.customReminders, reminder('rem-fixed-2', 'hadith', 'fixed', { clock: '19:35' }), reminder('rem-every-x', 'hadith', 'interval', { hours: 6 })];
  cases.push({ fn: 'uniqueReminders', input: { rows: clone(dupRows) }, output: clone(PhoneCustom.unique(clone(dupRows))) });
  for (const [platform, Custom] of [['phone', PhoneCustom], ['desktop', DesktopCustom]]) {
    for (const hasVideo of [true, false]) {
      for (const lock of [false, true]) {
        const config = clone(configs.custom);
        if (lock) config.screenLock = { enabled: true, minutesBeforeAdhan: 10, warningMinutes: 2 };
        NOW = RealDate.parse('2026-11-30T10:00:00Z');
        const from = NOW + 1000, until = NOW + 7 * 86400000;
        cases.push({
          fn: 'planReminders',
          name: `${platform}/${hasVideo ? 'video' : 'noVideo'}/${lock ? 'lock' : 'noLock'}`,
          input: { platform, rows: config.notifications.customReminders, config, days: clone(days), from, until, hasVideo },
          output: clone(Custom.plan(clone(config.notifications.customReminders), config, days, from, until, hasVideo)),
        });
      }
    }
  }

  // ---- policy ----------------------------------------------------------------------------------------------
  for (const [name, config] of Object.entries(configs)) {
    for (const id of Policy.PRAYERS) {
      for (const friday of [false, true]) {
        cases.push({ fn: 'policy', input: { config, id, friday }, output: { allowed: Policy.prayerAllowed(config, id, friday), pre: Policy.prePrayer(config, id, friday) } });
      }
    }
  }

  fs.writeFileSync(path.join(out, 'notify-golden.json'), JSON.stringify({ cases }) + '\n');
  const planned = cases.filter((c) => c.fn === 'plan' && c.output).reduce((n, c) => n + c.output.length, 0);
  console.log('cases', cases.length, 'errors', cases.filter((c) => c.error).length, 'planned notifications', planned,
    'size', (fs.statSync(path.join(out, 'notify-golden.json')).size / 1048576).toFixed(1) + ' MB');
})();
