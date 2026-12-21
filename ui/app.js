'use strict';

// ---------------------------------------------------------------- bridge to the Windows app
const host = window.ipc ? { postMessage: (o) => window.ipc.postMessage(JSON.stringify(o)) } : null;
const pending = new Map();
let nextId = 1;
let maximized = false;

function call(cmd, args) {
  if (!host) return Promise.resolve({ ok: true });
  return new Promise((resolve) => {
    const id = nextId++;
    pending.set(id, resolve);
    host.postMessage({ id, cmd, args: args || {} });
  });
}

// Fire-and-forget window controls (drag, resize, minimize, maximize, close).
function win(cmd, dir) {
  if (host) host.postMessage({ id: 0, cmd, args: { dir: dir || '' } });
}

// ---------------------------------------------------------------- state
let S = null; // from the app
const ui = {
  screen: 'home',
  lastScreen: '',
  draftName: '',
  draftStatus: 'online',
  draftStartup: false,
  draftNotify: true,
  code: '',
  error: '',
  working: '',
  confirmForget: null,
  seenFriends: new Set(),
  profileFrom: 'home',
};

if (host) {
  window.__burrow = (m) => {
    if (m && m.event === 'state') { S = m.data; render(); return; }
    if (m && m.event === 'win') { maximized = !!m.maximized; document.documentElement.classList.toggle('maxed', maximized); lastTop = ''; render(); return; }
    if (m && m.id && pending.has(m.id)) { pending.get(m.id)(m); pending.delete(m.id); }
  };
  host.postMessage({ id: 0, cmd: 'ready' });
} else {
  // Opened outside the app (design preview, screenshots): sample data only.
  // index.html#welcome, #engine, #home, #room, #profile or #settings picks a scene;
  // add "-dark" for night mode, e.g. #room-dark.
  const [scene, look] = (location.hash.slice(1) || 'home').split('-');
  S = {
    needsName: false,
    engine: { installed: true, setupDone: true, running: true, online: true },
    busy: null,
    profile: { name: 'Sam', status: 'online', startup: false, notify: true, theme: location.hash ? (look === 'dark' ? 'dark' : 'light') : 'system', avatar: 'blush', color: 'rose', bg: 'lemon' },
    rooms: [
      { id: 'd0aa9eca277a02f0', name: 'Friday Night Crew', hostName: 'Friday Night Crew', nickname: '', code: 'D0AA-9ECA-277A-02F0', isHost: true },
      { id: '3f1c22be90d4a7e1', name: 'Maya’s room', hostName: 'Maya’s room', nickname: '', code: '3F1C-22BE-90D4-A7E1', isHost: false },
    ],
    room: null,
    update: { current: '0.8.0', checked: true },
  };
  if (scene === 'welcome') { S.needsName = true; S.profile.name = ''; }
  if (scene === 'engine') { S.engine = { installed: false, setupDone: false, running: false, online: true }; }
  if (scene === 'room') {
    S.myGame = 'Stardew Valley';
    S.room = {
      id: 'd0aa9eca277a02f0', name: 'Friday Night Crew', code: 'D0AA-9ECA-277A-02F0', isHost: true, state: 'ok',
      ip: '10.147.20.5', netPrivate: true, needsFix: false, adapterOk: true, adapterName: 'Burrow - Friday Night Crew',
      game: { name: 'Stardew Valley', tip: 'Open Co-op, then Join LAN Game. Your friends’ farms show up there.' },
      friends: [
        { name: 'Maya', avatar: 'floppy', bunnyColor: 'peach', bunnyBg: 'blush', activity: 'Playing Stardew Valley', kind: 'direct', statusText: 'Direct · 18 ms' },
        { name: 'Theo', avatar: 'shades', bunnyColor: 'sky', bunnyBg: 'lemon', activity: 'Playing Stardew Valley', kind: 'direct', statusText: 'Direct · 31 ms' },
        { name: 'Jun', avatar: 'sleepy', bunnyColor: 'mint', bunnyBg: '', activity: 'In the lobby', kind: 'relay', statusText: 'Relayed · 64 ms' },
      ],
    };
    ui.screen = 'room';
  }
  setTimeout(() => {
    render();
    if (scene === 'profile') { actions.openProfile(); ui.showPicker = true; render(); }
    if (scene === 'settings') { actions.openProfile(); render(); $('main').scrollTop = 1e6; }
  }, 0);
}

// ---------------------------------------------------------------- helpers
const esc = (s) => String(s == null ? '' : s).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const $ = (id) => document.getElementById(id);

const ICON = {
  logo: '<svg width="40" height="40" viewBox="0 0 40 40" aria-hidden="true"><ellipse cx="14" cy="10" rx="4.5" ry="9" fill="#B9A7FF"/><ellipse cx="26" cy="10" rx="4.5" ry="9" fill="#B9A7FF"/><ellipse cx="14" cy="10" rx="2" ry="6" fill="#FFD9C7"/><ellipse cx="26" cy="10" rx="2" ry="6" fill="#FFD9C7"/><circle cx="20" cy="25" r="13" fill="#6A4CD6"/><circle cx="15.5" cy="23.5" r="2" fill="#fff"/><circle cx="24.5" cy="23.5" r="2" fill="#fff"/><ellipse cx="20" cy="28.5" rx="2.4" ry="1.6" fill="#FFD9C7"/></svg>',
  person: (n) => `<svg width="${n}" height="${n}" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="9" r="4.5"/><path d="M3 24c0-5 4-8.5 9-8.5s9 3.5 9 8.5z"/></svg>`,
  sun: '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true"><circle cx="12" cy="12" r="4.5"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/></svg>',
  moon: '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z"/></svg>',
  plus: '<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="var(--accent-ink)" stroke-width="2.5" stroke-linecap="round" aria-hidden="true"><path d="M12 5v14M5 12h14"/></svg>',
  more: '<svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><circle cx="5" cy="12" r="2"/><circle cx="12" cy="12" r="2"/><circle cx="19" cy="12" r="2"/></svg>',
  trash: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3"/></svg>',
  arrow: '<svg width="28" height="28" viewBox="0 0 24 24" fill="none" stroke="var(--good-ink)" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 12h12M12 6l6 6-6 6"/></svg>',
  copy: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="9" width="11" height="11" rx="3"/><path d="M5 15V6a2 2 0 0 1 2-2h9"/></svg>',
  check: '<svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 12l5 5L20 7"/></svg>',
  help: '<svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9"/><path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .8-1 1.5v.7M12 17h.01"/></svg>',
  pad: '<svg width="32" height="32" viewBox="0 0 24 24" fill="none" stroke="var(--tip-icon)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" style="flex-shrink:0"><rect x="2" y="7" width="20" height="11" rx="5.5"/><path d="M7 10.5v4M5 12.5h4"/><circle cx="16" cy="11" r="1" fill="var(--tip-icon)"/><circle cx="18" cy="14" r="1" fill="var(--tip-icon)"/></svg>',
  globe: '<svg width="34" height="34" viewBox="0 0 24 24" fill="none" stroke="var(--accent-ink)" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" style="flex-shrink:0"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3z"/></svg>',
  match: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="#5E5778" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 12a8 8 0 0 1 13.7-5.7M20 12a8 8 0 0 1-13.7 5.7M17.7 3v3.4h-3.4M6.3 21v-3.4h3.4"/></svg>',
  back: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M15 5l-7 7 7 7"/></svg>',
  pencil: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"><path d="M4 20l4.5-1 10-10a2.1 2.1 0 0 0-3-3l-10 10L4 20z"/></svg>',
  up: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 19V5M5 12l7-7 7 7"/></svg>',
  min: '<svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M2.5 7h9"/></svg>',
  max: '<svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><rect x="2.5" y="2.5" width="9" height="9" rx="2.5"/></svg>',
  restore: '<svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><rect x="2" y="4.5" width="7.5" height="7.5" rx="2"/><path d="M5 2.5h4.5a2 2 0 0 1 2 2V9"/></svg>',
  close: '<svg width="14" height="14" viewBox="0 0 14 14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" aria-hidden="true"><path d="M3 3l8 8M11 3l-8 8"/></svg>',
  x: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18"/></svg>',
};
const DOTS = { online: '#1F9E70', away: '#E0A100', invisible: '#A9A3BC' };

// ---------------------------------------------------------------- bunny avatars
// Ids match BUNNY_STYLES / BUNNY_COLORS in src/core.rs (friends' ids arrive over the network).
const BUNNY_STYLES = [['classic', 'Classic'], ['floppy', 'Floppy'], ['sleepy', 'Sleepy'], ['bow', 'Bow'], ['shades', 'Shades'], ['blush', 'Blushy']];
const BUNNY_COLORS = {
  grape:  { label: 'Grape',  head: '#6A4CD6', ear: '#B9A7FF', bg: '#ECE6FF', eye: '#FFFFFF' },
  peach:  { label: 'Peach',  head: '#EE7F5C', ear: '#FFC4AE', bg: '#FFE6DC', eye: '#FFFFFF' },
  mint:   { label: 'Mint',   head: '#24A57A', ear: '#9BE3C8', bg: '#DDF5EA', eye: '#FFFFFF' },
  sky:    { label: 'Sky',    head: '#3A86DB', ear: '#A9D0FF', bg: '#DCEBFF', eye: '#FFFFFF' },
  butter: { label: 'Butter', head: '#DDA126', ear: '#FFE08A', bg: '#FFF3CC', eye: '#FFFFFF' },
  rose:   { label: 'Rose',   head: '#DC4F93', ear: '#FFB3D6', bg: '#FFE1EF', eye: '#FFFFFF' },
  cocoa:  { label: 'Cocoa',  head: '#875640', ear: '#D2A68C', bg: '#F1E3DA', eye: '#FFFFFF' },
  snow:   { label: 'Snow',   head: '#FAF8FF', ear: '#FFFFFF', bg: '#D9D4E6', eye: '#2B2540' },
};
const INNER_EAR = '#FFD9C7';
// Badge backgrounds (BUNNY_BGS in src/core.rs). '' means "match the bunny color".
const BUNNY_BGS = {
  lilac:   { label: 'Lilac',   color: '#ECE6FF' },
  blush:   { label: 'Blush',   color: '#FFE1EF' },
  apricot: { label: 'Apricot', color: '#FFE6DC' },
  lemon:   { label: 'Lemon',   color: '#FFF3CC' },
  mint:    { label: 'Mint',    color: '#DDF5EA' },
  sky:     { label: 'Sky',     color: '#DCEBFF' },
  cloud:   { label: 'Cloud',   color: '#EEEBF4' },
  night:   { label: 'Night',   color: '#2B2540' },
};
const badgeColor = (color, bg) => (BUNNY_BGS[bg] || {}).color || (BUNNY_COLORS[color] || BUNNY_COLORS.grape).bg;

function bunnyArt(style, color) {
  const c = BUNNY_COLORS[color] || BUNNY_COLORS.grape;
  const outline = color === 'snow' ? ' stroke="#CFC8DE" stroke-width="0.8"' : '';
  // Ears share the head color so they stand out against the badge's tinted background.
  const ear = (cx, cy, rot) => {
    const t = rot ? ` transform="rotate(${rot} ${cx} ${cy})"` : '';
    return `<ellipse cx="${cx}" cy="${cy}" rx="4.5" ry="9" fill="${c.head}"${outline}${t}/><ellipse cx="${cx}" cy="${cy}" rx="2" ry="6" fill="${INNER_EAR}"${t}/>`;
  };
  // Floppy ears hang down the sides of the head; the head is drawn over their tops.
  const ears = style === 'floppy' ? ear(8.6, 22, 22) + ear(31.4, 22, -22) : ear(14, 10, 0) + ear(26, 10, 0);
  let face;
  if (style === 'sleepy') {
    face = `<path d="M13.3 24q2.2 2 4.4 0M22.3 24q2.2 2 4.4 0" fill="none" stroke="${c.eye}" stroke-width="1.6" stroke-linecap="round"/>`;
  } else if (style === 'shades') {
    face = '<rect x="10.5" y="20.8" width="8.4" height="5.2" rx="2.4" fill="#211C30"/><rect x="21.1" y="20.8" width="8.4" height="5.2" rx="2.4" fill="#211C30"/><path d="M18.9 22.6h2.2" stroke="#211C30" stroke-width="1.4"/><path d="M12 22.4l2.2-.9" stroke="#fff" stroke-width=".9" stroke-linecap="round" opacity=".7"/>';
  } else {
    face = `<circle cx="15.5" cy="23.5" r="2" fill="${c.eye}"/><circle cx="24.5" cy="23.5" r="2" fill="${c.eye}"/>`;
  }
  let extra = '';
  if (style === 'bow') extra = '<path d="M6.5 12.5l5.5 2.6-5.5 2.6z M17.5 12.5L12 15.1l5.5 2.6z" fill="#FF6FA5"/><circle cx="12" cy="15.1" r="1.7" fill="#E0457F"/>';
  if (style === 'blush') extra = `<ellipse cx="11.8" cy="28.2" rx="2.4" ry="1.4" fill="#FF8FB1" opacity=".85"/><ellipse cx="28.2" cy="28.2" rx="2.4" ry="1.4" fill="#FF8FB1" opacity=".85"/><path d="M17.8 30.6q2.2 1.8 4.4 0" fill="none" stroke="${c.eye}" stroke-width="1.3" stroke-linecap="round"/>`;
  return `${ears}<circle cx="20" cy="25" r="13" fill="${c.head}"${outline}/>${face}<ellipse cx="20" cy="28.5" rx="2.4" ry="1.6" fill="${INNER_EAR}"/>${extra}`;
}

/** A bunny in a round badge. */
function bunny(style, color, size, bg) {
  // Upright bunnies are framed whole (ear tips inside the circle), with the head roughly centered;
  // floppy bunnies have no ears on top, so their face sits right in the middle.
  const vb = style === 'floppy' ? '-1 4 42 42' : '-4 -3 48 48';
  return `<span class="bunny" style="width:${size}px;height:${size}px;background:${badgeColor(color, bg)}"><svg width="${size}" height="${size}" viewBox="${vb}" aria-hidden="true">${bunnyArt(style, color)}</svg></span>`;
}

// ---------------------------------------------------------------- day / night
// "system" follows Windows' app theme (Settings > Personalization > Colors) and switches live.
const systemDark = window.matchMedia('(prefers-color-scheme: dark)');
systemDark.addEventListener('change', () => { lastTop = ''; render(); });
const themeSetting = () => (S && S.profile.theme) || 'system';
const isDark = () => themeSetting() === 'dark' || (themeSetting() === 'system' && systemDark.matches);
function setTheme(t) {
  S.profile.theme = t;
  call('setTheme', { theme: t });
  lastTop = '';
  render();
}

let toastTimer;
function toast(text) {
  const t = $('toast');
  t.textContent = text;
  t.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => t.classList.remove('show'), 1800);
}

// ---------------------------------------------------------------- actions
async function act(cmd, args, workingText) {
  ui.error = '';
  ui.working = workingText || cmd;
  render();
  const r = await call(cmd, args);
  ui.working = '';
  if (!r.ok) ui.error = r.error || 'Something went wrong.';
  render();
  return r.ok;
}

function go(screen) {
  ui.screen = screen;
  ui.error = '';
  ui.confirmForget = null;
  ui.menuFor = null;
  ui.renameFor = null;
  render();
  const first = document.querySelector('[data-autofocus]');
  if (first) first.focus();
}

const actions = {
  home: () => go('home'),
  // The moon/sun button picks the opposite of what's showing; Profile can go back to "Match Windows".
  toggleDark: () => setTheme(isDark() ? 'light' : 'dark'),
  theme: (el) => setTheme(el.dataset.v),
  openProfile: () => {
    if (ui.screen !== 'profile') ui.profileFrom = ui.screen;
    ui.draftName = S.profile.name; ui.draftStatus = S.profile.status;
    ui.draftStartup = S.profile.startup; ui.draftNotify = S.profile.notify;
    ui.draftAvatar = S.profile.avatar || 'classic'; ui.draftColor = S.profile.color || 'grape'; ui.draftBg = S.profile.bg || '';
    ui.showPicker = false; ui.confirmUninstall = false; ui.nameHint = '';
    go('profile');
  },
  closeProfile: () => go(ui.profileFrom || 'home'),
  togglePicker: () => { ui.showPicker = !ui.showPicker; render(); },
  pickBunny: (el) => { ui.draftAvatar = el.dataset.v; render(); },
  pickColor: (el) => { ui.draftColor = el.dataset.v; render(); },
  pickBg: (el) => { ui.draftBg = el.dataset.v; render(); },
  // The bunny is the one setting with its own Save (it only shows once something changed).
  saveAvatar: async () => {
    if (await act('saveProfile', { avatar: ui.draftAvatar, color: ui.draftColor, bg: ui.draftBg }, 'saveAvatar')) {
      ui.showPicker = false; render(); toast('Bunny saved!');
    }
  },
  uninstallAsk: () => { ui.confirmUninstall = true; ui.uninstallEngine = ui.uninstallEngine !== false; render(); },
  uninstallCancel: () => { ui.confirmUninstall = false; ui.error = ''; render(); },
  uninstallGo: async () => { await act('uninstall', { engine: ui.uninstallEngine !== false, exe: ui.uninstallExe !== false }, 'uninstall'); },
  saveName: async () => {
    const ok = await act('saveProfile', { name: ui.draftName }, 'save');
    if (ok) go('home');
  },
  setupEngine: async () => { await act('setupEngine', {}, 'setup'); },
  learnMore: () => call('openLink', { url: 'https://github.com/zerotier/ZeroTierOne' }),
  createRoom: async () => { if (await act('createRoom', {}, 'create')) go('room'); },
  openJoin: () => { ui.code = ''; go('join'); },
  joinRoom: async () => { if (await act('joinRoom', { code: ui.code }, 'join')) go('room'); },
  openRoom: async (el) => {
    const id = el.dataset.id;
    if (S.room && S.room.id === id) { go('room'); return; }
    if (await act('openRoom', { id }, 'open')) go('room');
  },
  goRoom: () => go('room'),
  menu: (el) => { ui.menuFor = ui.menuFor === el.dataset.id ? null : el.dataset.id; render(); },
  renameStart: (el) => {
    const r = S.rooms.find((x) => x.id === el.dataset.id);
    if (!r) return;
    ui.menuFor = null; ui.error = '';
    ui.renameFor = r.id;
    ui.renameDraft = r.isHost ? r.hostName : (r.nickname || '');
    render();
    const i = $('rename'); if (i) { i.focus(); i.select(); }
  },
  renameSave: async () => {
    if (await act('renameRoom', { id: ui.renameFor, name: ui.renameDraft }, 'rename')) { ui.renameFor = null; render(); toast('Saved!'); }
  },
  renameCancel: () => { ui.renameFor = null; ui.error = ''; render(); },
  forget: (el) => { ui.menuFor = null; ui.confirmForget = el.dataset.id; render(); },
  forgetYes: async (el) => { ui.confirmForget = null; await act('forgetRoom', { id: el.dataset.id }, 'forget'); },
  forgetNo: () => { ui.confirmForget = null; render(); },
  leaveRoom: async () => { if (await act('leaveRoom', {}, 'leave')) go('home'); },
  copyCode: () => copyText(S.room.code, 'Room code copied!'),
  copyIp: () => { if (S.room.ip) copyText(S.room.ip, 'Address copied!'); },
  checkUpdate: async () => { await act('checkUpdate', {}, 'checkUpdate'); },
  installUpdate: async () => { await act('installUpdate', {}, 'installUpdate'); },
  winMin: () => win('minimize'),
  winMax: () => win('maximize'),
  winClose: () => win('close'),
  openHelp: () => go('help'),
  fixNetwork: async () => { if (await act('fixNetwork', {}, 'fix')) toast('Fixed!'); },
  letIn: async (el) => { if (await act('letIn', { id: S.room.id, node: el.dataset.node }, 'letIn' + el.dataset.node)) toast('Let in!'); },
  removeAsk: (el) => { ui.confirmRemove = el.dataset.node; render(); },
  removeNo: () => { ui.confirmRemove = null; render(); },
  removeYes: async (el) => { ui.confirmRemove = null; if (await act('removeMember', { id: S.room.id, node: el.dataset.node }, 'remove')) toast('Removed'); },
  refreshHelper: async () => { if (await act('refreshHelper', {}, 'refreshHelper')) toast('Helper updated!'); },
};

// Settings apply as soon as they change; a small toast confirms each save.
let nameTimer;
async function applySetting(fields) {
  const r = await call('saveProfile', fields);
  if (!r.ok) { ui.error = r.error || 'Couldn’t save that.'; render(); return false; }
  ui.error = '';
  toast('Saved');
  return true;
}
async function saveNameSetting() {
  const name = (ui.draftName || '').trim();
  if (!S || name === S.profile.name) return;
  if (name.length < 2) { ui.nameHint = 'Names need at least 2 characters.'; render(); return; }
  ui.nameHint = '';
  await applySetting({ name });
}

async function copyText(text, done) {
  try { await navigator.clipboard.writeText(text); toast(done); }
  catch { toast('Couldn’t copy. Select it and press Ctrl+C.'); }
}

// The top bar is the window's title bar: drag it to move, double-click to maximize.
document.addEventListener('mousedown', (e) => {
  if (e.button !== 0) return;
  const edge = e.target.closest('[data-resize]');
  if (edge) { e.preventDefault(); win('resize', edge.dataset.resize); return; }
  if (e.target.closest('#topbar') && !e.target.closest('button, a, input')) { e.preventDefault(); win('drag'); }
});
document.addEventListener('dblclick', (e) => {
  if (e.target.closest('#topbar') && !e.target.closest('button, a, input')) win('maximize');
});

document.addEventListener('click', (e) => {
  // A click anywhere outside an open room menu closes it.
  if (ui.menuFor && !e.target.closest('.menu-wrap')) { ui.menuFor = null; render(); }
  const el = e.target.closest('[data-act]');
  if (!el || el.disabled) return;
  if (el.tagName === 'A') e.preventDefault();
  const fn = actions[el.dataset.act];
  if (fn) fn(el);
});
document.addEventListener('input', (e) => {
  const el = e.target;
  if (el.id === 'name') {
    ui.draftName = el.value;
    // In settings the name saves itself shortly after you stop typing.
    if (currentScreen() === 'profile') { clearTimeout(nameTimer); nameTimer = setTimeout(saveNameSetting, 800); }
  }
  if (el.id === 'code') ui.code = el.value;
  if (el.id === 'rename') ui.renameDraft = el.value;
});
document.addEventListener('change', (e) => {
  const el = e.target;
  if (el.id === 'startup') { ui.draftStartup = el.checked; applySetting({ startup: el.checked }); }
  if (el.id === 'notify') { ui.draftNotify = el.checked; applySetting({ notify: el.checked }); }
  if (el.id === 'uninstallEngine') ui.uninstallEngine = el.checked;
  if (el.id === 'uninstallExe') ui.uninstallExe = el.checked;
  if (el.id === 'askFirst' && S.room) call('setAskFirst', { id: S.room.id, on: el.checked }).then((r) => toast(r.ok ? 'Saved' : 'Couldn’t save that.'));
  if (el.id === 'name' && currentScreen() === 'profile') { clearTimeout(nameTimer); saveNameSetting(); }
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && (ui.menuFor || ui.renameFor)) { ui.menuFor = null; ui.renameFor = null; ui.error = ''; render(); return; }
  if (e.key !== 'Enter' || e.target.tagName !== 'INPUT' || e.target.type === 'checkbox') return;
  const id = e.target.id;
  if (id === 'rename') { actions.renameSave(); return; }
  if (id === 'code') actions.joinRoom();
  if (id === 'name') {
    if (currentScreen() === 'welcome') actions.saveName();
    else { clearTimeout(nameTimer); saveNameSetting(); e.target.blur(); }
  }
});

// ---------------------------------------------------------------- screens
function currentScreen() {
  if (!S) return 'loading';
  if (S.needsName) return 'welcome';
  if (!S.engine.setupDone) return 'engine';
  if ((ui.screen === 'room' || ui.screen === 'help') && !S.room) return 'home';
  return ui.screen === 'welcome' || ui.screen === 'engine' ? 'home' : ui.screen;
}

function topbar() {
  const p = S ? Object.assign({}, S.profile, { dark: isDark() }) : { name: '', status: 'online', dark: isDark() };
  const showProfile = S && !S.needsName;
  return `
    <button class="btn btn-ghost" style="padding:0 8px;gap:12px" data-act="home" aria-label="Burrow home"><span class="brand-logo">${ICON.logo}</span><span class="brand">Burrow</span></button>
    <div class="row topbar-right">
      ${S && S.update && S.update.available ? `<button class="btn btn-small btn-soft update-pill" data-act="installUpdate" ${S.update.installing ? 'disabled' : ''} title="Install Burrow ${esc(S.update.available)}">${S.update.installing ? '<span class="spinner" aria-hidden="true"></span>Updating…' : ICON.up + 'Update'}</button>` : ''}
      <button class="btn btn-ghost btn-icon" data-act="toggleDark" aria-label="${p.dark ? 'Switch to day mode' : 'Switch to night mode'}" title="${p.dark ? 'Day mode' : 'Night mode'}">${p.dark ? ICON.sun : ICON.moon}</button>
      ${showProfile ? `
      <button class="btn btn-ghost" style="padding:0 14px 0 6px;gap:10px;border-radius:999px;color:var(--ink)" data-act="openProfile" aria-label="Your profile and settings">
        ${bunny(p.avatar, p.color, 38, p.bg)}
        <span class="dot" style="margin-left:-18px;margin-top:24px;border:2px solid var(--ring);background:${DOTS[p.status] || DOTS.online}"></span>
        <span style="font-size:16px;font-weight:900">${esc(p.name)}</span>
      </button>` : ''}
      <span class="wc-sep" aria-hidden="true"></span>
      <div class="wc-group">
        <button class="wc" data-act="winMin" aria-label="Minimize" title="Minimize">${ICON.min}</button>
        <button class="wc" data-act="winMax" aria-label="${maximized ? 'Restore' : 'Maximize'}" title="${maximized ? 'Restore' : 'Maximize'}">${maximized ? ICON.restore : ICON.max}</button>
        <button class="wc wc-close" data-act="winClose" aria-label="Close" title="Close">${ICON.close}</button>
      </div>
    </div>`;
}

function errorLine() {
  return ui.error ? `<p class="err" role="alert">${esc(ui.error)}</p>` : '';
}

function busyButton(label, act, working, cls) {
  const busy = ui.working === working;
  return `<button class="btn ${cls || 'btn-primary'}" data-act="${act}" ${ui.working ? 'disabled' : ''}>${busy ? '<span class="spinner" aria-hidden="true"></span>' : ''}${label}</button>`;
}

function screenWelcome() {
  return `<main><div class="narrow stack" style="gap:20px;text-align:center;align-items:center">
    ${bunny('classic', 'grape', 96)}
    <h1 class="h1">Hi! What should friends call you?</h1>
    <p class="lead">This is the name your friends see when you're in a room together.</p>
    <label for="name" class="sr">Your name</label>
    <input id="name" class="input" maxlength="20" autocomplete="off" placeholder="Your name" value="${esc(ui.draftName)}" data-autofocus style="text-align:center">
    ${errorLine()}
    ${busyButton('Next', 'saveName', 'save', 'btn-primary btn-big')}
  </div></main>`;
}

function screenEngine() {
  const working = ui.working === 'setup';
  const installed = S.engine.installed;
  return `<main><div class="narrow stack" style="gap:22px">
    <div class="stack" style="gap:8px">
      <span class="label">One-time setup</span>
      <h1 class="h1">Let's get your PC ready to play</h1>
      <p class="lead">Burrow sets everything up for you. No accounts, no router settings.</p>
    </div>
    <div class="engine-card">
      ${ICON.globe}
      <div class="stack" style="gap:8px">
        <span style="font-size:18px;font-weight:900">Powered by ZeroTier</span>
        <p style="font-size:15px;line-height:1.5;color:var(--lan-ink)">ZeroTier is a free, open-source networking engine. It makes your PC and your friends' PCs act like they're plugged into the same home network, so LAN games just work. Burrow ${installed ? 'found it on this PC and will connect to it.' : 'installs it quietly in the background.'}</p>
        <button class="btn btn-ghost btn-small" style="align-self:flex-start;padding:0 8px;color:var(--accent-link)" data-act="learnMore">Learn more about ZeroTier ↗</button>
      </div>
    </div>
    <ol class="steps">
      ${installed ? '' : '<li>Download the ZeroTier engine (about 12 MB)</li>'}
      <li>Windows asks once if Burrow can make changes. Pick <b>Yes</b>.</li>
      <li>Burrow lets friends' games through the firewall, only on Burrow rooms.</li>
    </ol>
    ${working && S.busy ? `<div class="banner warn"><span class="spinner" aria-hidden="true"></span>${esc(S.busy)}</div>` : ''}
    ${errorLine()}
    ${busyButton(installed ? 'Connect Burrow' : 'Set it up', 'setupEngine', 'setup', 'btn-primary btn-big')}
  </div></main>`;
}

function roomRows() {
  if (!S.rooms.length) return '<p class="muted" style="font-size:15px">Rooms you start or join show up here.</p>';
  return S.rooms.map((r) => {
    const current = S.room && S.room.id === r.id;
    if (ui.confirmForget === r.id) {
      return `<div class="banner warn" style="justify-content:space-between">
        <span>Remove "${esc(r.name)}"?${r.isHost ? ' Friends won’t be able to use this code anymore.' : ''}</span>
        <span class="row"><button class="btn btn-small btn-danger" data-act="forgetYes" data-id="${esc(r.id)}">Remove</button><button class="btn btn-small btn-ghost" data-act="forgetNo">Keep</button></span>
      </div>`;
    }
    if (ui.renameFor === r.id) {
      const hint = r.isHost
        ? 'Friends in this room see the new name too.'
        : `Only you see this nickname. Leave it blank to use the host’s name, “${esc(r.hostName)}”.`;
      return `<div class="rename-card">
        <label for="rename" style="font-size:15px;font-weight:900">${r.isHost ? 'Rename room' : 'Nickname for this room'}</label>
        <input id="rename" class="input" maxlength="40" autocomplete="off" value="${esc(ui.renameDraft)}" placeholder="${esc(r.hostName)}" data-autofocus>
        <span class="muted" style="font-size:14px">${hint}</span>
        ${errorLine()}
        <span class="row">${busyButton('Save', 'renameSave', 'rename', 'btn-primary btn-small')}<button class="btn btn-small btn-ghost" data-act="renameCancel">Cancel</button></span>
      </div>`;
    }
    const open = ui.menuFor === r.id;
    return `<div class="room-item">
      <button class="card-click room-row" data-act="openRoom" data-id="${esc(r.id)}" ${ui.working ? 'disabled' : ''}>
        <span class="stack"><span style="font-size:18px;font-weight:900">${esc(r.name)}</span>
        <span class="muted" style="font-size:14px;font-weight:600">${r.isHost ? 'You host this room' : 'Friend’s room'} · ${esc(r.code)}</span></span>
        <span style="font-size:15px;font-weight:800;color:var(--accent-link)">${current ? 'You’re here →' : 'Hop in →'}</span>
      </button>
      <span class="menu-wrap">
        <button class="icon-x" data-act="menu" data-id="${esc(r.id)}" aria-label="More options for ${esc(r.name)}" aria-haspopup="menu" aria-expanded="${open}">${ICON.more}</button>
        ${open ? `<span class="room-menu" role="menu">
          <button role="menuitem" data-act="renameStart" data-id="${esc(r.id)}">${ICON.pencil}${r.isHost ? 'Rename room' : 'Change nickname'}</button>
          <button role="menuitem" class="danger" data-act="forget" data-id="${esc(r.id)}">${ICON.trash}Remove</button>
        </span>` : ''}
      </span>
    </div>`;
  }).join('');
}

function screenHome() {
  return `<main>
    ${S.room ? `<div class="banner good" style="justify-content:space-between">
      <span>${S.room.isHost ? `You’re hosting “${esc(S.room.name)}”` : `You’re in “${esc(S.room.name)}”`}</span>
      <span class="row"><button class="btn btn-small btn-primary" data-act="goRoom">Go to room</button>${busyButton('Leave room', 'leaveRoom', 'leave', 'btn-small btn-danger')}</span>
    </div>` : ''}
    ${!S.engine.running ? `<div class="banner bad">The network engine isn't running. <button class="btn btn-small btn-soft" data-act="setupEngine">Fix it</button></div>` : ''}
    ${S.engine.helperOld ? `<div class="banner warn" style="justify-content:space-between"><span>Burrow Helper needs a quick update to match this version. Windows will ask once.</span>${busyButton('Update helper', 'refreshHelper', 'refreshHelper', 'btn-primary btn-small')}</div>` : ''}
    <div class="grid2">
      <button class="card-click stack" style="padding:28px;gap:14px" data-act="createRoom" ${ui.working ? 'disabled' : ''}>
        <span class="tile-icon" style="background:var(--accent-soft)">${ui.working === 'create' ? '<span class="spinner" style="color:var(--accent-ink)"></span>' : ICON.plus}</span>
        <span style="font-size:22px;font-weight:900">Create Room</span>
        <span class="muted" style="font-size:16px;line-height:1.45">Get a code to send your friends. Your PC hosts the room.</span>
      </button>
      <button class="card-click stack" style="padding:28px;gap:14px" data-act="openJoin" ${ui.working ? 'disabled' : ''}>
        <span class="tile-icon" style="background:var(--good-bg)">${ICON.arrow}</span>
        <span style="font-size:22px;font-weight:900">Join Room</span>
        <span class="muted" style="font-size:16px;line-height:1.45">Enter room code to join host.</span>
      </button>
    </div>
    ${ui.renameFor ? '' : errorLine()}
    <div class="stack" style="gap:12px">
      <h2 class="label" style="font-size:15px">Your rooms</h2>
      ${roomRows()}
    </div>
  </main>`;
}

function screenJoin() {
  return `<main><div class="narrow stack" style="gap:20px;text-align:center;max-width:460px">
    <h1 class="h1">What's the code?</h1>
    <p class="lead">Your friend can copy it from the top of their room.</p>
    <label for="code" class="sr">Room code</label>
    <input id="code" class="input code-input" placeholder="XXXX-XXXX-XXXX-XXXX" maxlength="24" autocomplete="off" spellcheck="false" value="${esc(ui.code)}" data-autofocus>
    <span class="muted" style="font-size:14px">Only join rooms from people you trust. Everyone in a room is on the same network as your PC.</span>
    ${errorLine()}
    ${busyButton('Join room', 'joinRoom', 'join', 'btn-primary btn-big')}
    <button class="btn btn-ghost" data-act="home">Back</button>
  </div></main>`;
}

const ROOM_STATE = {
  joining: { cls: 'warn', text: 'Knocking on the door…' },
  slow: { cls: 'warn', text: 'Still knocking… Make sure the host has Burrow open.' },
  denied: { cls: 'bad', text: 'Waiting for the host to let you in. They need Burrow open, and we’ll keep trying.' },
  notfound: { cls: 'bad', text: 'We couldn’t find that room. Double-check the code with your friend.' },
  error: { cls: 'bad', text: 'Something’s off with this room. Try the check-up.' },
};

function friendRows(room) {
  if (room.state !== 'ok') {
    const s = ROOM_STATE[room.state] || ROOM_STATE.joining;
    return `<div class="stack" style="align-items:center;gap:10px;padding:24px 12px;text-align:center">
      <span class="${s.cls === 'warn' ? 'pulse' : ''}" style="font-size:17px;font-weight:800;color:var(--muted)">${esc(s.text)}</span>
      ${room.state === 'denied' && room.myId ? `<span class="muted" style="font-size:15px">Your Burrow ID is <b>${esc(room.myId)}</b>, so the host knows it’s you.</span>` : ''}</div>`;
  }
  // You, first, so you can see your own bunny in the room too.
  const p = S.profile;
  const myActivity = S.myGame ? `Playing ${S.myGame}` : p.status === 'away' ? 'Away' : p.status === 'invisible' ? 'Invisible to friends' : 'In the lobby';
  const me = `<div class="friend">
      <div class="row" style="gap:14px">${bunny(p.avatar, p.color, 48, p.bg)}
      <div class="stack"><span style="font-size:17px;font-weight:900">${esc(p.name)} <span class="muted" style="font-weight:700">(you)</span></span><span class="muted" style="font-size:14px;font-weight:600">${esc(myActivity)}</span></div></div>
      <span class="chip k-wait">${room.isHost ? 'Host' : 'Here'}</span>
    </div>`;
  // Host only: people asking to join ("ask first" rooms), waiting for Let in / Remove.
  const waiting = (room.waiting || []).map((n) => `<div class="friend">
      <div class="stack"><span style="font-size:17px;font-weight:900">Someone wants to join</span><span class="muted" style="font-size:14px;font-weight:600">Burrow ID ${esc(n)}</span></div>
      <span class="row" style="gap:8px">${busyButton('Let in', 'letIn', 'letIn' + n, 'btn-primary btn-small').replace('data-act=', `data-node="${esc(n)}" data-act=`)}
      <button class="btn btn-small btn-danger" data-act="removeAsk" data-node="${esc(n)}">Remove</button></span>
    </div>`).join('');
  const confirmRow = (n, who) => `<div class="friend"><span style="font-size:15px;font-weight:800">Remove ${esc(who)}? They can’t rejoin with the code until you let them back in.</span>
      <span class="row" style="gap:8px"><button class="btn btn-small btn-danger" data-act="removeYes" data-node="${esc(n)}">Remove</button><button class="btn btn-small btn-ghost" data-act="removeNo">Cancel</button></span></div>`;
  const friends = room.friends.map((f) => {
    if (room.isHost && f.node && ui.confirmRemove === f.node) return confirmRow(f.node, f.name);
    const key = room.id + '/' + f.name;
    const fresh = !ui.seenFriends.has(key);
    ui.seenFriends.add(key);
    return `<div class="friend${fresh ? ' pop' : ''}">
      <div class="row" style="gap:14px">${bunny(f.avatar, f.bunnyColor, 48, f.bunnyBg)}
      <div class="stack"><span style="font-size:17px;font-weight:900">${esc(f.name)}</span><span class="muted" style="font-size:14px;font-weight:600">${esc(f.activity)}</span></div></div>
      <span class="row" style="gap:8px"><span class="chip k-${esc(f.kind)}"><span class="dot" style="width:9px;height:9px;background:currentColor"></span>${esc(f.statusText)}</span>
      ${room.isHost && f.node ? `<button class="btn btn-small btn-ghost" data-act="removeAsk" data-node="${esc(f.node)}">Remove</button>` : ''}</span>
    </div>`;
  }).join('');
  const removed = (room.removed || []).map((n) => `<div class="friend">
      <div class="stack"><span style="font-size:16px;font-weight:800">Removed</span><span class="muted" style="font-size:14px;font-weight:600">Burrow ID ${esc(n)}</span></div>
      <button class="btn btn-small btn-soft" data-act="letIn" data-node="${esc(n)}">Let back in</button>
    </div>`).join('');
  const empty = !room.friends.length && !waiting
    ? `<p class="muted" style="font-size:15px;text-align:center;padding:16px 12px 6px">Friends will show up here as they join.</p>` : '';
  return me + waiting + friends + empty + removed;
}

/** Rename (host) / nickname (friend) form shown in place of the room title. */
function roomRenameInline(r) {
  const info = S.rooms.find((x) => x.id === r.id) || { hostName: r.name };
  return `<div class="stack room-rename" style="gap:8px">
    <label for="rename" class="label">${r.isHost ? 'Rename room' : 'Nickname for this room'}</label>
    <span class="row" style="gap:8px;flex-wrap:wrap">
      <input id="rename" class="input" style="flex:1 1 220px;min-width:0" maxlength="40" autocomplete="off" value="${esc(ui.renameDraft)}" placeholder="${esc(info.hostName)}">
      ${busyButton('Save', 'renameSave', 'rename', 'btn-primary btn-small')}<button class="btn btn-small btn-ghost" data-act="renameCancel">Cancel</button>
    </span>
    <span class="muted" style="font-size:14px">${r.isHost ? 'Friends in this room see the new name too.' : `Only you see this. Leave it blank to use “${esc(info.hostName)}”.`}</span>
  </div>`;
}

function screenRoom() {
  const r = S.room;
  const needsFix = !!r.needsFix;
  return `<main>
    <button class="btn btn-ghost btn-small back-btn" data-act="home">${ICON.back}Back</button>
    <div class="room-layout">
    <div class="room-main">
      ${needsFix ? `<div class="banner warn" style="justify-content:space-between"><span>One quick setup so games see this room as “${esc(r.adapterName)}” and can find your friends. Windows will ask once${S.engine.helper ? '' : ', and after that Burrow sets up new rooms by itself'}.</span>${busyButton('Fix it for me', 'fixNetwork', 'fix', 'btn-primary btn-small')}</div>` : ''}
      ${r.state === 'ok' && r.isHost && !r.friends.length ? `<div class="banner good">${ICON.check}Your room is ready! Copy the code and send it to your friends.</div>` : ''}
      ${errorLine()}
      <div class="room-head">
        ${ui.renameFor === r.id ? roomRenameInline(r) : `<div class="stack" style="gap:4px"><span class="label">Room</span>
          <span class="row" style="gap:6px"><h1 class="h1" style="font-size:30px">${esc(r.name)}</h1>
          <button class="icon-x" data-act="renameStart" data-id="${esc(r.id)}" aria-label="${r.isHost ? 'Rename room' : 'Change nickname'}" title="${r.isHost ? 'Rename room' : 'Change nickname'}">${ICON.pencil}</button></span></div>`}
        <div class="codebox"><span class="code">${esc(r.code)}</span><button class="btn btn-primary btn-small" data-act="copyCode">${ICON.copy}Copy code</button></div>
      </div>
      <section class="panel" aria-label="Friends in this room">
        ${friendRows(r)}
      </section>
    </div>
    <aside class="room-side">
      <div style="background:var(--accent-soft);border-radius:24px;padding:20px" class="stack">
        <span class="label" style="color:var(--accent-ink)">Your LAN address</span>
        <span style="font-size:26px;font-weight:900;margin:8px 0">${r.ip ? esc(r.ip) : '<span class="pulse" style="font-size:18px">Getting one…</span>'}</span>
        <span style="font-size:14px;line-height:1.45;color:var(--lan-ink)">If a game asks for an IP to join, give friends this one.</span>
        <button class="btn btn-soft btn-small" style="background:var(--surface);align-self:flex-start;margin-top:10px" data-act="copyIp" ${r.ip ? '' : 'disabled'}>Copy address</button>
      </div>
      <div style="background:var(--tip-bg);border-radius:24px;padding:20px;display:flex;gap:14px;align-items:flex-start">
        ${ICON.pad}
        <div class="stack" style="gap:4px">
          <span style="font-size:16px;font-weight:900">${r.game ? esc(r.game.name) + ' spotted' : 'Ready when you are'}</span>
          <span style="font-size:14px;line-height:1.45;color:var(--tip-ink)">${r.game ? esc(r.game.tip) : 'Start your game and look for a LAN or Direct Connect option. Friends in this room count as being on your LAN.'}</span>
        </div>
      </div>
      ${r.isHost ? `<div class="toggles"><label>Ask before letting new friends in<input type="checkbox" id="askFirst" ${r.askFirst ? 'checked' : ''}></label></div>` : ''}
      <button class="btn btn-soft" style="width:100%" data-act="openHelp">${ICON.help}Something not working?</button>
      ${busyButton('Leave room', 'leaveRoom', 'leave', 'btn-danger')}
    </aside>
  </div></main>`;
}

function check(title, detail, kind, chip, fixAct) {
  return `<div class="check">
    <div class="stack" style="gap:4px;flex:1 1 300px;min-width:0"><span style="font-size:17px;font-weight:900">${esc(title)}</span><span class="muted" style="font-size:15px;line-height:1.45">${esc(detail)}</span></div>
    <div class="row" style="gap:10px"><span class="chip k-${kind}">${esc(chip)}</span>${fixAct ? busyButton('Fix it for me', fixAct, fixAct === 'fixNetwork' ? 'fix' : 'setup', 'btn-primary btn-small') : ''}</div>
  </div>`;
}

function screenHelp() {
  const r = S.room;
  const e = S.engine;
  const rows = [];
  rows.push(e.online
    ? check('Internet', 'You’re online and Burrow can reach the wider network.', 'direct', 'All good')
    : check('Internet', 'Burrow can’t reach the internet right now. Check your Wi-Fi or cable.', 'bad', 'Offline'));
  rows.push(e.running
    ? check('Network engine', 'ZeroTier is running, so your PC can join Burrow rooms.', 'direct', 'All good')
    : check('Network engine', 'The ZeroTier engine isn’t answering. Burrow can set it up again.', 'bad', 'Not running', 'setupEngine'));
  if (r.state === 'ok') rows.push(check('Room connection', 'You’re in the room and have a LAN address.', 'direct', 'All good'));
  else rows.push(check('Room connection', (ROOM_STATE[r.state] || ROOM_STATE.joining).text, r.state === 'joining' ? 'wait' : 'relay', r.state === 'joining' ? 'Connecting' : 'Needs attention'));
  if (r.needsFix) {
    const why = [];
    if (r.netPrivate === false) why.push('Windows treats this room as a public network, which hides games from friends');
    if (r.adapterOk === false) why.push(`games list this network as “ZeroTier” instead of “${r.adapterName}”`);
    rows.push(check('Windows network setup', why.join(', and ') + '. Windows will ask permission once.', 'relay', 'Needs a fix', 'fixNetwork'));
  } else if (r.netPrivate === true) {
    rows.push(check('Windows network setup', `Games see this room as “${r.adapterName}”, a private network, so they can find each other.`, 'direct', 'All good'));
  }
  r.friends.filter((f) => f.kind === 'relay').forEach((f) => rows.push(check(`Connection to ${f.name}`,
    `A direct link to ${f.name} isn’t possible (often their internet provider shares one address between many homes), so traffic goes through a relay. It still works, just a little slower.`, 'relay', 'Relayed · fine')));
  const problems = !e.online || !e.running || r.state !== 'ok' || r.needsFix;
  return `<main style="max-width:780px">
    <button class="btn btn-ghost btn-small back-btn" data-act="goRoom">${ICON.back}Back to room</button>
    <div class="stack" style="gap:8px"><h1 class="h1">Connection check-up</h1>
    <p class="lead">${problems ? 'Here’s what we found. Anything with a button, Burrow can fix for you.' : 'Everything looks good. You’re ready to play!'}</p></div>
    ${errorLine()}
    ${rows.join('')}
    <button class="btn btn-soft" style="align-self:flex-start" data-act="goRoom">Back to room</button>
  </main>`;
}

function aboutBlock() {
  const u = S.update || { current: '?' };
  let status, button;
  if (u.installing) {
    status = 'Downloading the update. Burrow will restart by itself.';
    button = '<button class="btn btn-small btn-primary" disabled><span class="spinner" aria-hidden="true"></span>Updating…</button>';
  } else if (u.available) {
    status = `Burrow ${esc(u.available)} is ready to install.`;
    button = busyButton('Install update', 'installUpdate', 'installUpdate', 'btn-primary btn-small');
  } else {
    status = u.checking ? 'Checking for updates…' : u.error ? esc(u.error) : u.checked ? 'You have the latest version.' : 'Burrow checks for updates on its own.';
    button = busyButton('Check for updates', 'checkUpdate', 'checkUpdate', 'btn-soft btn-small');
  }
  return `<div class="check">
    <div class="stack" style="gap:4px;flex:1 1 240px;min-width:0"><span style="font-size:16px;font-weight:900">Burrow ${esc(u.current)}</span><span class="muted" style="font-size:14px">${status}</span></div>
    ${button}
  </div>`;
}

function screenProfile() {
  return `<main><div class="narrow stack" style="gap:24px">
    <div class="row" style="gap:20px;flex-wrap:wrap">
      <button class="portrait" data-act="togglePicker" aria-expanded="${ui.showPicker}" aria-label="Change your bunny" title="Change your bunny">
        ${bunny(ui.draftAvatar, ui.draftColor, 104, ui.draftBg)}<span class="portrait-edit" aria-hidden="true">${ICON.pencil}</span>
      </button>
      <div class="stack" style="gap:4px"><h1 class="h1" style="font-size:30px">Your profile</h1>
      <span class="muted" style="font-size:15px">${ui.showPicker ? 'Pick a bunny and a color. Friends see it next to your name.' : 'Click your bunny to change it.'}</span></div>
    </div>
    ${ui.showPicker ? `<div class="picker">
    <div class="stack" style="gap:10px">
      <span style="font-size:15px;font-weight:900">Bunny</span>
      <div class="bunny-grid" role="group" aria-label="Bunny style">${BUNNY_STYLES.map(([v, l]) =>
        `<button class="bunny-pick" data-act="pickBunny" data-v="${v}" aria-pressed="${ui.draftAvatar === v}" aria-label="${l} bunny">${bunny(v, ui.draftColor, 56, ui.draftBg)}<span>${l}</span></button>`).join('')}</div>
    </div>
    <div class="stack" style="gap:10px">
      <span style="font-size:15px;font-weight:900">Bunny color</span>
      <div class="swatches" role="group" aria-label="Bunny color">${Object.entries(BUNNY_COLORS).map(([v, c]) =>
        `<button class="swatch${v === 'snow' ? ' swatch-light' : ''}" data-act="pickColor" data-v="${v}" aria-pressed="${ui.draftColor === v}" aria-label="${c.label} bunny" title="${c.label}" style="background:${c.head}"></button>`).join('')}</div>
    </div>
    <div class="stack" style="gap:10px">
      <span style="font-size:15px;font-weight:900">Background</span>
      <div class="swatches" role="group" aria-label="Background color">
        <button class="swatch swatch-match" data-act="pickBg" data-v="" aria-pressed="${!ui.draftBg}" aria-label="Match the bunny" title="Match the bunny" style="background:${badgeColor(ui.draftColor, '')}">${ICON.match}</button>
        ${Object.entries(BUNNY_BGS).map(([v, b]) =>
          `<button class="swatch" data-act="pickBg" data-v="${v}" aria-pressed="${ui.draftBg === v}" aria-label="${b.label} background" title="${b.label}" style="background:${b.color}"></button>`).join('')}
      </div>
    </div>
    ${avatarDirty() ? `<div class="row">${busyButton('Save', 'saveAvatar', 'saveAvatar', 'btn-primary btn-small')}</div>` : ''}
    </div>` : ''}
    <div class="stack" style="gap:8px">
      <label for="name" style="font-size:15px;font-weight:900">Username</label>
      <input id="name" class="input" maxlength="20" autocomplete="off" value="${esc(ui.draftName)}">
      ${ui.nameHint ? `<span class="err" style="font-size:14px">${esc(ui.nameHint)}</span>` : '<span class="muted" style="font-size:14px">This is what friends see in rooms.</span>'}
    </div>
    <div class="stack" style="gap:8px">
      <span style="font-size:15px;font-weight:900">Look</span>
      <div class="seg" role="group" aria-label="Look">${[['system', 'Match Windows'], ['light', 'Day'], ['dark', 'Night']].map(([v, l]) =>
        `<button class="btn btn-small" data-act="theme" data-v="${v}" aria-pressed="${themeSetting() === v}">${l}</button>`).join('')}</div>
    </div>
    <div class="toggles">
      <label>Start Burrow when Windows starts<input type="checkbox" id="startup" ${ui.draftStartup ? 'checked' : ''}></label>
      <label>Let me know when a friend joins<input type="checkbox" id="notify" ${ui.draftNotify ? 'checked' : ''}></label>
    </div>
    ${ui.confirmUninstall ? '' : errorLine()}
    ${aboutBlock()}
    <p class="muted" style="font-size:14px;line-height:1.5">Burrow uses ZeroTier, a free, open-source networking engine. <a href="#" data-act="learnMore">Learn more</a></p>
    ${uninstallBlock()}
  </div></main>`;
}

function avatarDirty() {
  const p = S.profile;
  return ui.draftAvatar !== (p.avatar || 'classic') || ui.draftColor !== (p.color || 'grape') || (ui.draftBg || '') !== (p.bg || '');
}

function uninstallBlock() {
  if (!ui.confirmUninstall) {
    return `<div style="border-top:2px solid var(--line);padding-top:20px">
      <button class="btn btn-danger" data-act="uninstallAsk">Uninstall Burrow</button></div>`;
  }
  const working = ui.working === 'uninstall';
  return `<div class="uninstall-card" role="alertdialog" aria-labelledby="un-h">
    <h2 id="un-h" style="font-size:20px;font-weight:900">Uninstall Burrow?</h2>
    <p style="font-size:15px;line-height:1.5">This removes Burrow from this PC:</p>
    <ul class="steps" style="color:inherit">
      <li>Leaves your rooms, and closes the ones you host (their codes stop working)</li>
      <li>Removes the Burrow Helper, Burrow's firewall rules and your Burrow settings</li>
    </ul>
    <label class="row" style="gap:10px;font-weight:800;cursor:pointer">
      <input type="checkbox" id="uninstallExe" ${ui.uninstallExe !== false ? 'checked' : ''} style="width:20px;height:20px;accent-color:var(--accent)">
      Also delete Burrow.exe after it closes
    </label>
    <label class="row" style="gap:10px;font-weight:800;cursor:pointer">
      <input type="checkbox" id="uninstallEngine" ${ui.uninstallEngine !== false ? 'checked' : ''} style="width:20px;height:20px;accent-color:var(--accent)">
      Also remove the ZeroTier engine
    </label>
    <p class="muted" style="font-size:14px">Uncheck that if you use ZeroTier for anything else. Windows will ask once.</p>
    ${working && S.busy ? `<div class="banner warn"><span class="spinner" aria-hidden="true"></span>${esc(S.busy)}</div>` : ''}
    ${errorLine()}
    <div class="row" style="gap:10px">${busyButton('Uninstall', 'uninstallGo', 'uninstall', 'btn-danger')}<button class="btn btn-ghost" data-act="uninstallCancel" ${working ? 'disabled' : ''}>Cancel</button></div>
  </div>`;
}

const SCREENS = { welcome: screenWelcome, engine: screenEngine, home: screenHome, join: screenJoin, room: screenRoom, help: screenHelp, profile: screenProfile };

// ---------------------------------------------------------------- render (keeps focus and caret while typing)
let lastTop = '', lastMain = '';
function hideSplash() {
  if (ui.splashDone) return;
  ui.splashDone = true;
  // Keep the hopping bunny up for at least ~0.8 s so it reads as a loading screen, not a flicker.
  setTimeout(() => {
    const s = $('splash');
    if (!s) return;
    s.classList.add('gone');
    setTimeout(() => s.remove(), 400);
  }, Math.max(0, 800 - performance.now()));
}

function render() {
  if (!S) return;
  hideSplash();
  document.body.className = isDark() ? 'theme-dark' : 'theme-light';
  const screen = currentScreen();
  const top = topbar();
  if (top !== lastTop) { $('topbar').innerHTML = top; lastTop = top; }

  let html = (SCREENS[screen] || screenHome)();
  const changed = screen !== ui.lastScreen;
  if (changed) html = html.replace('<main', '<main class="pop"');
  if (html === lastMain) return;

  const a = document.activeElement;
  const focusId = a && a.id;
  const sel = a && typeof a.selectionStart === 'number' ? [a.selectionStart, a.selectionEnd] : null;

  $('main').innerHTML = html;
  lastMain = html;
  ui.lastScreen = screen;

  if (focusId) {
    const el = document.getElementById(focusId);
    if (el) { el.focus(); if (sel && el.setSelectionRange) el.setSelectionRange(sel[0], sel[1]); }
  } else if (changed) {
    const f = document.querySelector('[data-autofocus]');
    if (f) f.focus();
  }
}
