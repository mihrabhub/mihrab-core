// Golden parity file for the Rust phone sync client (src/sync_phone.rs), generated from the JavaScript client the
// phone ships today (mihrab-phone/src/platform/local-sync-phone.js) against a scripted desktop.
//   node mihrab-core/tools/gen-sync-phone-golden.cjs
// Every request the client sends (route and exact JSON body) and every reply is recorded; the Rust client must
// send the same bytes, reach the same results and errors, emit the same events and persist the same state.
'use strict';
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');

const root = path.resolve(__dirname, '..', '..');
const out = path.join(__dirname, '..', 'tests', 'golden');
let NOW = Date.parse('2026-11-30T12:00:00Z');
const RealDate = Date;
global.Date = class extends RealDate {
  constructor(...a) { super(...(a.length ? a : [NOW])); }
  static now() { return NOW; }
  static parse(s) { return RealDate.parse(s); }
};
let byteSeed = 5;
globalThis.crypto.getRandomValues = (arr) => {
  for (let i = 0; i < arr.length; i++) { byteSeed = (byteSeed * 69069 + 1) % 4294967296; arr[i] = byteSeed >>> 24; }
  return arr;
};
global.window = {
  MihrabNative: {
    DeviceInfo: {
      getInfo: async () => ({ deviceName: 'Infinix\u0007  X6833B ' }),
      getPermissionStates: async () => ({ location: true, preciseLocation: false }),
    },
  },
};

const Mobile = require(path.join(root, 'mihrab-phone/src/platform/mobile-storage.js'));
const MobileStorage = Mobile.MobileStorage || Mobile;
const MobileLocalSync = require(path.join(root, 'mihrab-phone/src/platform/local-sync-phone.js'));
// mihrab-core speaks protocol v5 (YouTube channels replaced by audio-library playlists; see
// mihrab-native/design-reference/DESKTOP_FLUTTER_MIGRATION_NOTES.md). The JS client reads the version from the
// contract at call time, so raising it here records the same exchange at v5.
const PROTOCOL = 5;
require(path.join(root, 'mihrab-phone/src/engines/local-sync-contract.js')).PROTOCOL_VERSION = PROTOCOL;
const sha = (v) => crypto.createHash('sha256').update(JSON.stringify(v ?? null), 'utf8').digest('hex');
const clone = (v) => (v === undefined ? null : JSON.parse(JSON.stringify(v)));
const settle = () => new Promise((r) => setTimeout(r, 0));

const DESKTOP = 'Dk_desktop_identifier_0001';
const DESKTOP2 = 'Dk_desktop_identifier_0002';
const offer = (desktopId = DESKTOP, extra = {}) => ({
  version: 1, port: 17777, host: '192.168.11.108', desktopId, desktopName: 'PC\nHome',
  pin: 'a'.repeat(64), invitation: 'I'.repeat(43), ...extra,
});
const TOKEN = 'T'.repeat(43);
const sharedDefault = { language: 'ar', theme: 'emerald-sanctuary', mode: 'dark' };

async function scenario(name, { saved = null, state = null, steps, desktop }) {
  NOW = Date.parse('2026-11-30T12:00:00Z');
  byteSeed = 5;
  const storage = new MobileStorage({});
  storage.clear();
  if (saved) storage.writeJsonSafe('user-config', clone(saved));
  const transcript = [];
  const events = [];
  let persisted = state;
  let failPersist = 0;
  const native = {
    loadState: async () => ({ state: persisted, recovered: false }),
    saveState: async ({ state }) => { if (failPersist > 0) { failPersist--; throw Error('disk full'); } persisted = state; },
    exchange: async ({ host, pin, token, route, body }) => {
      const reply = desktop(route, JSON.parse(body), transcript.filter((t) => t.route === route).length);
      transcript.push({ host, pin, token: token ?? null, route, body, status: reply.status, reply: reply.body });
      if (reply.throws) throw Error(reply.throws);
      return { status: reply.status, body: reply.body };
    },
  };
  const api = {
    storage,
    sharedSettings: () => storage.getConfig().sharedSettings || sharedDefault,
    saveSettings: async (patch, fromSync) => storage.saveConfig(patch, fromSync),
    prayerEngine: { getLocation: () => ({ city: 'الرباط', country: 'المغرب', countryCode: 'MA', lat: 34.0209, lng: -6.8416, timeZone: 'Africa/Casablanca' }) },
    events: { emit: (name, payload) => events.push({ name, payload: clone(payload) }) },
  };
  const sync = new MobileLocalSync(api, native);
  await sync.ready;
  const results = [];
  for (const step of steps) {
    if (step.advance) NOW += step.advance;
    if (step.failPersist) failPersist = step.failPersist;
    let r;
    try { r = { output: clone(await sync[step.op](...(step.args || []))) }; }
    catch (e) { r = { error: { message: e.message, status: e.status ?? null, code: e.code ?? null, retryable: e.retryable ?? null } }; }
    // Background ticks started by the step (finish, setAutoSync) complete before the next step.
    for (let i = 0; i < 20; i++) { await settle(); if (!sync.running) break; }
    results.push(r);
  }
  return {
    name,
    input: { saved: clone(saved), state, steps },
    transcript,
    results,
    events,
    finalState: persisted,
    finalStatus: clone(await sync.status()),
    savedHash: sha(storage.readJsonSafe('user-config', null)),
  };
}

const ok = (body) => ({ status: 200, body: JSON.stringify(body) });
const linkOf = (desktopId = DESKTOP, direction = 'two-way', groups = ['channels', 'settings', 'wird', 'location']) =>
  ({ phoneId: null, desktopId, direction, groups, token: TOKEN });
function desktopWith({ link, changes = {}, conflicts = [], details = [], statusName = 'Desk', exchangeFail = null, ack = null, unlink = null, configure = null, drop = null } = {}) {
  return (route, body, count) => {
    switch (route) {
      case '/pair': return ok({ code: '4821', desktopName: 'My\tDesktop' });
      case '/pair-status': return count === 0 ? ok({ waiting: true }) : ok({ link: { ...link, phoneId: body.phoneId }, desktopName: 'My Desktop' });
      case '/status': return ok({ protocolVersion: PROTOCOL, desktopName: statusName });
      case '/exchange':
        if (exchangeFail) return exchangeFail;
        return ok({ protocolVersion: PROTOCOL, ack: ack ?? body.sequence, changes, conflicts, details });
      case '/configure': return configure ?? ok({ direction: body.direction, groups: body.groups });
      case '/drop-location': return drop ?? ok({ groups: ['channels', 'settings', 'wird'] });
      case '/unlink': return unlink ?? ok({ unlinked: true });
      default: return { status: 404, body: '{}' };
    }
  };
}
const channelsSaved = { youtube: { channels: [{ channelId: 'UCaaaaaaaaaaaaaaaaaaaaaa', name: 'A' }] }, sharedSettings: sharedDefault, location: { city: 'الرباط', country: 'المغرب', source: 'manual' } };
const pairSteps = (dir = 'two-way', groups = ['channels', 'settings', 'wird', 'location']) => [
  { op: 'pair', args: [JSON.stringify(offer()), dir, groups] },
  { op: 'finish' },
  { op: 'finish', advance: 2000 },
];

(async () => {
  const s = [];
  s.push(await scenario('fresh', { steps: [{ op: 'status' }], desktop: desktopWith() }));
  s.push(await scenario('badOffers', {
    steps: [
      { op: 'pair', args: [JSON.stringify(offer(DESKTOP, { port: 80 })), 'two-way', ['channels']] },
      { op: 'pair', args: [JSON.stringify(offer('short')), 'two-way', ['channels']] },
      { op: 'pair', args: [JSON.stringify(offer(DESKTOP, { pin: 'xyz' })), 'two-way', ['channels']] },
      { op: 'pair', args: [JSON.stringify(offer(DESKTOP, { invitation: 'short' })), 'two-way', ['channels']] },
      { op: 'pair', args: [JSON.stringify(offer()), 'sideways', ['channels']] },
      { op: 'pair', args: [JSON.stringify(offer()), 'desktop-to-phone', ['location']] },
      { op: 'pair', args: [JSON.stringify(offer()), 'two-way', ['channels', 'channels']] },
      { op: 'finish' },
      { op: 'setAutoSync', args: ['yes'] },
      { op: 'configure', args: [DESKTOP, 'two-way', ['channels']] },
      { op: 'unlink', args: [DESKTOP] },
    ],
    desktop: desktopWith(),
  }));
  s.push(await scenario('pairAndSync', {
    saved: channelsSaved,
    steps: [...pairSteps(), { op: 'tick', advance: 60000 }, { op: 'pair', args: [JSON.stringify(offer()), 'two-way', ['channels']] }],
    desktop: desktopWith({
      link: linkOf(),
      changes: { channels: [{ channelId: 'UCbbbbbbbbbbbbbbbbbbbbbb', name: 'B' }], settings: { language: 'fr', theme: 'royal-sapphire', mode: 'light' } },
      details: [{ group: 'channels', note: 'merged' }],
    }),
  }));
  s.push(await scenario('pairChangedLink', {
    steps: pairSteps('two-way', ['channels']),
    desktop: desktopWith({ link: linkOf(DESKTOP, 'phone-to-desktop', ['channels']) }),
  }));
  s.push(await scenario('busyCandidate', {
    steps: [{ op: 'pair', args: [JSON.stringify(offer()), 'two-way', ['channels']] }, { op: 'pair', args: [JSON.stringify(offer()), 'two-way', ['channels']] },
      { op: 'cancel' }, { op: 'pair', args: [JSON.stringify(offer()), 'two-way', ['channels']], advance: 1000 }],
    desktop: desktopWith(),
  }));

  // Linked states for the rest.
  const linkedState = (extra = {}, peerExtra = {}) => JSON.stringify({
    phoneId: 'Ph_phone_identifier_00001', links: [{ host: '192.168.11.108', desktopName: 'Desk', pin: 'a'.repeat(64),
      link: { phoneId: 'Ph_phone_identifier_00001', desktopId: DESKTOP, direction: 'two-way', groups: ['channels', 'settings', 'wird', 'location'], token: TOKEN },
      sequence: 4, ...peerExtra }], ...extra,
  });
  const syncSaved = { ...channelsSaved, notifications: { customReminders: [] }, syncClocks: { channels: { UCaaaaaaaaaaaaaaaaaaaaaa: NOW - 5 } } };
  s.push(await scenario('conflict', {
    saved: syncSaved, state: linkedState(),
    steps: [{ op: 'tick' }],
    desktop: desktopWith({ changes: { channels: [{ channelId: 'UCzzzzzzzzzzzzzzzzzzzzzz', name: 'Z' }] }, conflicts: ['wird', 'wird'] }),
  }));
  s.push(await scenario('unauthorized', { saved: syncSaved, state: linkedState(), steps: [{ op: 'tick' }], desktop: desktopWith({ changes: { reminders: [] } }) }));
  s.push(await scenario('wrongAck', { saved: syncSaved, state: linkedState(), steps: [{ op: 'tick' }, { op: 'tick', advance: 1000 }], desktop: desktopWith({ ack: 99 }) }));
  s.push(await scenario('revoked', {
    saved: syncSaved, state: linkedState(),
    steps: [{ op: 'tick' }], desktop: desktopWith({ exchangeFail: { status: 403, body: JSON.stringify({ error: 'unpaired' }) } }),
  }));
  s.push(await scenario('protocol', {
    saved: syncSaved, state: linkedState(),
    steps: [{ op: 'tick' }, { op: 'status' }],
    desktop: (route) => (route === '/status' ? ok({ protocolVersion: 3 }) : ok({})),
  }));
  s.push(await scenario('networkDown', {
    saved: syncSaved, state: linkedState(), steps: [{ op: 'tick' }], desktop: () => ({ status: 0, body: '', throws: 'ECONNREFUSED' }),
  }));
  s.push(await scenario('autoSyncOff', {
    saved: { ...syncSaved, location: { city: 'الرباط', country: 'المغرب', source: 'device', lat: 34.02, lng: -6.84 } },
    state: linkedState({ autoSync: true }),
    steps: [{ op: 'setAutoSync', args: [false] }, { op: 'tick', args: [{ automatic: true }] }, { op: 'tick', args: [{ statusOnly: true }] }],
    desktop: desktopWith({ statusName: 'Renamed PC' }),
  }));
  s.push(await scenario('resolution', {
    saved: syncSaved, state: linkedState(),
    steps: [{ op: 'tick', args: [{ desktopId: DESKTOP, resolution: { channels: { UCaaaaaaaaaaaaaaaaaaaaaa: 'phone' } } }] }],
    desktop: desktopWith(),
  }));
  s.push(await scenario('configure', {
    saved: syncSaved, state: linkedState({}, { outbox: { protocolVersion: PROTOCOL, sequence: 4, scope: 'all', groups: {}, clocks: {}, applied: {} }, conflicts: ['wird'] }),
    steps: [{ op: 'configure', args: [DESKTOP, 'phone-to-desktop', ['channels', 'location']] }, { op: 'configure', args: ['Dk_unknown_desktop_00001', 'two-way', ['channels']] }],
    desktop: desktopWith(),
  }));
  s.push(await scenario('configureBadReply', {
    saved: syncSaved, state: linkedState(),
    steps: [{ op: 'configure', args: [DESKTOP, 'two-way', ['channels']] }],
    desktop: desktopWith({ configure: ok({ groups: ['channels'], direction: 'two-way' }) }),
  }));
  s.push(await scenario('dropLocation', {
    saved: syncSaved, state: linkedState(),
    steps: [{ op: 'dropLocation', args: [DESKTOP] }, { op: 'dropLocation', args: [DESKTOP] }],
    desktop: desktopWith(),
  }));
  s.push(await scenario('unlink', {
    saved: syncSaved, state: linkedState(),
    steps: [{ op: 'unlink', args: [DESKTOP] }, { op: 'status' }, { op: 'tick' }],
    desktop: desktopWith({ unlink: { status: 500, body: '{}' } }),
  }));
  s.push(await scenario('unlinkGone', {
    saved: syncSaved, state: linkedState(), steps: [{ op: 'unlink', args: [DESKTOP] }],
    desktop: desktopWith({ unlink: { status: 403, body: JSON.stringify({ error: 'unpaired' }) } }),
  }));
  s.push(await scenario('persistFails', {
    saved: syncSaved, state: linkedState(),
    steps: [{ op: 'setAutoSync', args: [false], failPersist: 1 }, { op: 'unlink', args: [DESKTOP], failPersist: 1 }, { op: 'tick', failPersist: 1 }],
    desktop: desktopWith(),
  }));

  fs.writeFileSync(path.join(out, 'sync-phone-golden.json'), JSON.stringify({ scenarios: s }, null, 1) + '\n');
  const requests = s.reduce((n, x) => n + x.transcript.length, 0);
  const errors = s.reduce((n, x) => n + x.results.filter((r) => r.error).length, 0);
  console.log('scenarios', s.length, 'requests', requests, 'step errors', errors, 'events', s.reduce((n, x) => n + x.events.length, 0));
})();
