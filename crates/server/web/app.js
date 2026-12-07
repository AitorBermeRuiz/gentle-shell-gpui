// Gentle Shell on the phone: the host's sessions across every machine, by
// state; a session's conversation; and new sessions. It speaks the host
// server's HTTP API: Server-Sent Events in (api/events, api/session) and JSON
// POSTs out (api/command, api/answer, api/open), plus api/browse.
// Agent text is untrusted: it only ever reaches the page as text nodes.

// ---------------------------------------------------------------------------
// DOM helpers

function h(tag, attrs, ...children) {
  const el = document.createElement(tag);
  for (const [name, value] of Object.entries(attrs || {})) {
    if (value == null || value === false) continue;
    if (name.startsWith('on')) el.addEventListener(name.slice(2), value);
    else if (name === 'class') el.className = value;
    else el.setAttribute(name, value === true ? '' : String(value));
  }
  append(el, children);
  return el;
}

function append(el, children) {
  for (const child of [children].flat(Infinity)) {
    if (child == null || child === false) continue;
    el.append(child instanceof Node ? child : String(child));
  }
}

const SVG = 'http://www.w3.org/2000/svg';
function icon(name, cls = '', label) {
  const svg = document.createElementNS(SVG, 'svg');
  svg.setAttribute('class', `i ${cls}`.trim());
  if (label) {
    svg.setAttribute('role', 'img');
    svg.setAttribute('aria-label', label);
  } else {
    svg.setAttribute('aria-hidden', 'true');
  }
  const use = document.createElementNS(SVG, 'use');
  use.setAttribute('href', `#i-${name}`);
  svg.append(use);
  return svg;
}

// Absent when the unit tests import the pure helpers below.
const screen = globalThis.document?.getElementById('screen');
const banner = globalThis.document?.getElementById('banner');

// ---------------------------------------------------------------------------
// Formatting

function basename(path) {
  if (!path) return '';
  const trimmed = String(path).replace(/[\\/]+$/, '');
  return trimmed.split(/[\\/]/).pop() || trimmed || '/';
}

function clip(text, max) {
  const line = String(text);
  return line.length > max ? `${line.slice(0, max - 1)}…` : line;
}

function firstLine(text, max = 120) {
  return clip(String(text || '').trim().split('\n')[0] || '', max);
}

function plural(n, one, many = `${one}s`) {
  return `${n.toLocaleString()} ${n === 1 ? one : many}`;
}

// A unix-ms time a Date can hold; anything else reads as an unknown time.
export function validTime(ms) {
  return typeof ms === 'number' && Number.isFinite(ms) && Math.abs(ms) <= 8.64e15;
}
const UNKNOWN_TIME = 'unknown time';

export function ago(ms) {
  if (!validTime(ms)) return UNKNOWN_TIME;
  const s = Math.max(0, Math.round((Date.now() - ms) / 1000));
  if (s < 10) return 'now';
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m`;
  const hours = Math.floor(m / 60);
  if (hours < 24) return `${hours}h`;
  return `${Math.floor(hours / 24)}d`;
}

function clock(ms) {
  if (!validTime(ms)) return UNKNOWN_TIME;
  const at = new Date(ms);
  const time = at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  if (at.toDateString() === new Date().toDateString()) return time;
  return `${at.toLocaleDateString([], { month: 'short', day: 'numeric' })} ${time}`;
}

function elapsed(ms) {
  const s = Math.max(0, Math.floor(ms / 1000));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ${s % 60}s`;
  return `${Math.floor(m / 60)}h ${m % 60}m`;
}

function lastSeen(machine) {
  return machine.lastSeen ? `last seen ${clock(machine.lastSeen)}` : 'not reachable';
}

const OS = { macos: 'macOS', darwin: 'macOS', linux: 'Linux', windows: 'Windows' };
function osName(os) {
  return OS[String(os || '').toLowerCase()] || os || '';
}
function osIcon(os) {
  const name = String(os || '').toLowerCase();
  if (name === 'windows') return 'desk';
  if (name === 'macos' || name === 'darwin') return 'laptop';
  return 'server';
}

// ---------------------------------------------------------------------------
// Host connection: the machines and their sessions

const state = {
  machines: null, // null until the first `machines` event
  linked: false, // the events stream is open
  tried: false, // a connection attempt finished, either way
  doneOpen: false,
  latest: new Map(), // `${machine}\n${session}` -> {lead, code} seen in its records
};

const key = (machine, session) => `${machine}\n${session}`;
const sessionHref = (machine, session) =>
  `#/s/${encodeURIComponent(machine)}/${encodeURIComponent(session)}`;

function hostMachine() {
  return (state.machines || []).find((m) => m.host) || null;
}
function hostName() {
  return hostMachine()?.name || 'the host';
}
function findSession(machineId, sessionId) {
  const machine = (state.machines || []).find((m) => m.id === machineId) || null;
  const session = machine?.sessions?.find((s) => s.id === sessionId) || null;
  return { machine, session };
}

// One EventSource with automatic reconnection. The browser retries on its
// own after a dropped connection; when it gives up (an HTTP error), retry
// with backoff, and right away when the phone comes back online or to the
// foreground.
// `onLink(up, refusals)` counts the refusals since the stream last opened.
function stream(url, handlers, onLink) {
  let source = null;
  let timer = 0;
  let retry = 0;
  let refusals = 0;
  let stopped = false;
  const open = () => {
    clearTimeout(timer);
    if (stopped) return;
    source?.close();
    source = new EventSource(url);
    source.addEventListener('open', () => {
      retry = 0;
      refusals = 0;
      onLink(true, 0);
    });
    source.addEventListener('error', () => {
      const refused = source.readyState === EventSource.CLOSED;
      if (refused) refusals++;
      onLink(false, refusals);
      if (refused && !stopped) {
        timer = setTimeout(open, Math.min(15000, 1000 * 2 ** retry++));
      }
    });
    for (const [name, handle] of Object.entries(handlers)) {
      source.addEventListener(name, (event) => {
        let data;
        try {
          data = JSON.parse(event.data);
        } catch {
          return;
        }
        handle(data);
      });
    }
  };
  const revive = () => {
    if (!stopped && (!source || source.readyState === EventSource.CLOSED)) open();
  };
  open();
  return {
    revive,
    close() {
      stopped = true;
      clearTimeout(timer);
      source?.close();
    },
  };
}

// An inbox card's latest action holds only while its session keeps the state
// and since it was seen under.
function forgetStaleLatest(before, after) {
  const sessions = (list) => new Map((list || []).flatMap((m) => (m?.sessions || []).map((s) => [key(m.id, s.id), s])));
  const was = sessions(before);
  const now = sessions(after);
  for (const k of [...state.latest.keys()]) {
    const prev = was.get(k);
    const next = now.get(k);
    if (prev && (!next || next.state !== prev.state || next.since !== prev.since)) state.latest.delete(k);
  }
}

let events = null; // the host's machines stream, opened by boot()
function openEvents() {
  return stream(
    'api/events',
    {
      machines(list) {
        if (!Array.isArray(list)) return;
        forgetStaleLatest(state.machines, list);
        state.machines = list;
        state.linked = true;
        state.tried = true;
        showBanner();
        view?.machines?.();
      },
    },
    (up) => {
      state.linked = up;
      state.tried = true;
      showBanner();
    },
  );
}

function reviveAll() {
  events?.revive();
  view?.revive?.();
}

function showBanner() {
  let text = null;
  if (!state.linked && state.tried) {
    text = state.machines
      ? `Disconnected from ${hostName()}. Reconnecting…`
      : "Can't reach the host. Retrying…";
  } else if (view?.streamDown?.()) {
    text = 'Lost this session’s live updates. Reconnecting…';
  }
  banner.hidden = !text;
  banner.replaceChildren(...(text ? [icon('off'), h('span', {}, text)] : []));
}

// ---------------------------------------------------------------------------
// POSTs and GETs, with the host's refusal as the error

async function request(url, body) {
  let response;
  try {
    response = await fetch(url, body === undefined
      ? { headers: { accept: 'application/json' } }
      : { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
  } catch {
    throw new Error(`Couldn't reach ${hostName()}. Check the connection and try again.`);
  }
  let data = null;
  try {
    data = await response.json();
  } catch {
    // An empty or non-JSON body; the status says the rest.
  }
  if (!response.ok || data?.success === false || data?.error || data?.type === 'error') {
    throw new Error(data?.error || data?.message || `${hostName()} answered ${response.status} ${response.statusText}`.trim());
  }
  return data;
}

// ---------------------------------------------------------------------------
// Router

let view = null; // the current screen: {machines?, revive?, streamDown?, leave?}
let firstRoute = true;

// The hash's path segments; a malformed escape leads to the inbox.
export function routeParts(hash) {
  try {
    return String(hash).replace(/^#\/?/, '').split('/').filter(Boolean).map(decodeURIComponent);
  } catch {
    return [];
  }
}

function route() {
  view?.leave?.();
  view = null;
  const parts = routeParts(location.hash);
  if (parts[0] === 's' && parts.length === 3) view = conversation(parts[1], parts[2]);
  else if (parts[0] === 'machines') view = machinesScreen();
  else if (parts[0] === 'settings') view = settingsScreen();
  else view = inbox();
  showBanner();
  if (!firstRoute) screen.querySelector('h1')?.focus();
  firstRoute = false;
}

function backLink() {
  return h('a', { class: 'back', href: '#/', 'aria-label': 'Back to Inbox' }, icon('back'), 'Inbox');
}

function navbar(title) {
  return h('header', { class: 'navbar' }, backLink(), h('h1', { tabindex: '-1' }, title), h('span', { class: 'pad' }));
}

// Replace a region's children, keeping focus on the element with the same
// data-key when it is still there.
function refill(region, children) {
  const focused = document.activeElement?.closest?.('[data-key]');
  const keep = focused && region.contains(focused) ? focused.dataset.key : null;
  region.replaceChildren();
  append(region, children);
  if (keep) [...region.querySelectorAll('[data-key]')].find((el) => el.dataset.key === keep)?.focus();
}

function every(ms, fn) {
  const id = setInterval(fn, ms);
  return () => clearInterval(id);
}

// ---------------------------------------------------------------------------
// 1 · Inbox by state

const GROUPS = [
  { id: 'need', label: 'Needs you', states: ['waiting'] },
  { id: 'error', label: 'Error', states: ['error'] },
  { id: 'working', label: 'Working', states: ['working'] },
  { id: 'done', label: 'Done', states: ['idle'], collapsible: true },
];

// The inbox group of a session state; an unknown state counts as done.
export function groupOf(sessionState) {
  return GROUPS.find((g) => g.states.includes(sessionState))?.id || 'done';
}

const sinceOf = (session) => (validTime(session.since) ? session.since : 0);

const STATE_WORDS = {
  waiting: 'Waiting for you',
  working: 'Working…',
  idle: 'Finished',
  error: 'Stopped with an error',
};

function inbox() {
  const badge = h('span', { class: 'dotbadge', 'aria-hidden': 'true' });
  const inboxLink = h('a', { class: 'iconbtn', href: '#/', 'aria-current': 'page', 'aria-label': 'Inbox' }, icon('inbox'), badge);
  const notices = h('div', {});
  const list = h('div', { class: 'scroll' });
  screen.replaceChildren(
    h('header', { class: 'topbar' },
      h('h1', { tabindex: '-1' }, 'Inbox'),
      h('nav', { 'aria-label': 'Sections' },
        inboxLink,
        h('a', { class: 'iconbtn', href: '#/machines', 'aria-label': 'Machines and new session' }, icon('server')),
        h('a', { class: 'iconbtn', href: '#/settings', 'aria-label': 'Settings' }, icon('gear')))),
    h('main', { 'aria-label': 'Sessions by state' }, notices, list),
  );

  const draw = () => {
    if (!state.machines) {
      badge.hidden = true;
      refill(list, h('p', { class: 'loading', role: 'status' }, icon('spin', 'spin'), 'Loading sessions…'));
      return;
    }
    const all = [];
    for (const machine of state.machines) for (const session of machine.sessions || []) all.push({ machine, session });
    const need = all.filter((x) => x.session.state === 'waiting').length;
    badge.hidden = need === 0;
    badge.textContent = String(need);
    inboxLink.setAttribute('aria-label', need ? `Inbox, ${need} need you` : 'Inbox');

    refill(notices, state.machines
      .filter((m) => m.status === 'unreachable')
      .map((m) => h('p', { class: 'notice' }, icon('off'), h('span', {}, h('b', {}, m.name), ` not reachable · ${lastSeen(m)}`))));

    if (state.machines.length === 0) {
      refill(list, h('div', { class: 'empty' },
        h('h2', {}, 'No machines yet'),
        h('p', {}, 'Add machines in Gentle Shell on a computer, in Settings › Remote access, then make one of them the host.')));
      return;
    }
    const sections = [];
    const active = all.filter((x) => x.session.state !== 'idle').length;
    if (active === 0) {
      sections.push(h('div', { class: 'empty' },
        h('h2', {}, 'Nothing needs you'),
        h('p', {}, 'Sessions that ask for you, work or finish on any machine show up here.'),
        h('a', { class: 'btn sec', href: '#/machines' }, icon('plus'), 'New session')));
    }
    for (const group of GROUPS) {
      const items = all
        .filter((x) => groupOf(x.session.state) === group.id)
        .sort((a, b) => sinceOf(b.session) - sinceOf(a.session));
      if (!items.length) continue;
      const id = `group-${group.id}`;
      const label = h('span', { class: `eyebrow ${group.id}` }, group.label);
      const count = h('span', { class: 'count' }, String(items.length));
      const cards = h('ul', { class: 'cards', id }, items.map((x) => h('li', {}, card(x))));
      if (group.collapsible) {
        cards.hidden = !state.doneOpen;
        sections.push(h('h2', {}, h('button', {
          class: 'shead', 'aria-expanded': String(state.doneOpen), 'aria-controls': id, 'data-key': id,
          onclick: () => {
            state.doneOpen = !state.doneOpen;
            draw();
          },
        }, label, count, icon('chev', 'tw'))), cards);
      } else {
        sections.push(h('h2', { class: 'shead' }, label, count), cards);
      }
    }
    refill(list, sections);
  };
  draw();
  const stopTick = every(30000, draw);
  return { machines: draw, leave: stopTick };
}

function card({ machine, session }) {
  const off = machine.status === 'unreachable';
  const group = groupOf(session.state);
  const title = session.title?.trim() || basename(session.cwd) || 'Untitled session';
  return h('a', { class: `card ${group}${off ? ' off' : ''}`, href: sessionHref(machine.id, session.id), 'data-key': key(machine.id, session.id) },
    h('span', { class: 'ct' }, title),
    h('span', { class: 'ca' }, actionLine(machine, session)),
    h('span', { class: 'mark' }, stateMark(group, off)),
    h('span', { class: 'chips' },
      session.cwd ? h('span', { class: 'chip', title: session.cwd }, icon('folder'), basename(session.cwd)) : null,
      h('span', { class: 'chip' }, icon(osIcon(machine.os)), machine.name),
      off
        ? h('span', { class: 'time' }, lastSeen(machine))
        : !session.since ? null
          : validTime(session.since) ? h('time', { class: 'time', datetime: new Date(session.since).toISOString() }, ago(session.since))
            : h('span', { class: 'time' }, UNKNOWN_TIME)));
}

function stateMark(group, off) {
  if (off) return icon('off', 'off', 'Not reachable');
  if (group === 'need') return h('span', { class: 'dot need', role: 'img', 'aria-label': 'Needs you' });
  if (group === 'error') return icon('error', 'error', 'Error');
  if (group === 'working') return icon('spin', 'spin', 'Working');
  return h('span', { class: 'dot done', role: 'img', 'aria-label': 'Done' });
}

function actionLine(machine, session) {
  if (session.state === 'error' && session.error) return firstLine(session.error, 160);
  const latest = state.latest.get(key(machine.id, session.id));
  if (latest) return [latest.lead, latest.lead && latest.code ? ' ' : '', latest.code ? h('code', {}, latest.code) : ''];
  if (session.state === 'idle' && session.restored) return 'Restored after a restart';
  return STATE_WORDS[session.state] || session.state || '';
}

// ---------------------------------------------------------------------------
// 3 · Conversation

const TOOL_TITLES = { bash: 'Bash', edit: 'Edit', write: 'Write', read: 'Read', grep: 'Grep', find: 'Find', ls: 'List', todo: 'Todo' };
const TOOL_VERBS = { bash: 'Running', edit: 'Editing', write: 'Writing', read: 'Reading', grep: 'Searching', find: 'Finding', ls: 'Listing' };
const DIALOGS = new Set(['confirm', 'select', 'input', 'editor']);
const AGENT_WAKE = '[System-generated Gentle Agents notification, not written by the user]';
const PATH_TOOLS = new Set(['edit', 'write', 'read', 'ls']);
const OUTPUT_LINES = 400;
const GONE_AFTER = 3; // refused session streams before asking whether it still exists

function toolTitle(name) {
  if (TOOL_TITLES[name]) return TOOL_TITLES[name];
  const words = String(name || 'tool').replace(/_/g, ' ');
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function toolSubject(name, args) {
  const a = args || {};
  const pick = (...keys) => keys.map((k) => a[k]).find((v) => typeof v === 'string' && v) || '';
  switch (name) {
    case 'bash': return firstLine(pick('command'));
    case 'edit': case 'write': case 'read': case 'ls': return pick('path');
    case 'grep': case 'find': return pick('pattern');
    case 'todo': return pick('action');
    default: return firstLine(pick('path', 'command', 'query', 'url', 'pattern', 'prompt', 'task'));
  }
}

// A tool call's one quiet line, like the desktop app's collapsed tool rows:
// the file name of a path, a command's or prompt's first line, a subagent's
// label.
export function toolLine(item) {
  const result = toolResult(item);
  if (item.kind === 'shell') return { name: 'Shell', subject: firstLine(item.command), result };
  const a = item.args || {};
  const line = (v) => (typeof v === 'string' ? firstLine(v) : '');
  const subject = PATH_TOOLS.has(item.name) ? basename(toolSubject(item.name, a))
    : item.name === 'subagent_run' ? line(a.label) || line(a.prompt) || line(a.task) || line(a.agent)
      : toolSubject(item.name, a);
  return { name: toolTitle(item.name), subject, result };
}

function argsText(item) {
  if (item.kind === 'shell') return item.command;
  return Object.entries(item.args || {}).map(([k, v]) => {
    const text = typeof v === 'string' ? v : JSON.stringify(v, null, 2);
    return text.includes('\n') ? `${k}:\n${text}` : `${k}: ${text}`;
  }).join('\n');
}

function textOf(content) {
  if (typeof content === 'string') return content;
  if (!Array.isArray(content)) return '';
  return content.filter((b) => b?.type === 'text').map((b) => b.text || '').join('\n');
}

function blocksOf(content) {
  if (typeof content === 'string') return [{ type: 'text', text: content }];
  return (Array.isArray(content) ? content : []).map((b) => ({ type: b?.type, text: b?.text || '' }));
}

function diffCounts(diff) {
  let added = 0;
  let removed = 0;
  for (const line of diff.split('\n')) {
    if (line.startsWith('+')) added++;
    else if (line.startsWith('-')) removed++;
  }
  return [added, removed];
}

// `cargo test` (summed over crates), `node --test`, or a line like
// `Tests: 1 failed, 40 passed` / `=== 20 passed in 1.2s ===`.
export function testSummary(output) {
  const cargo = [...output.matchAll(/test result: \w+\. (\d+) passed; (\d+) failed/g)];
  if (cargo.length) {
    const sum = (i) => cargo.reduce((n, m) => n + Number(m[i]), 0);
    return { passed: sum(1), failed: sum(2) };
  }
  const nodePass = /^# pass (\d+)/m.exec(output);
  const nodeFail = /^# fail (\d+)/m.exec(output);
  if (nodePass) return { passed: Number(nodePass[1]), failed: Number(nodeFail?.[1] || 0) };
  const line = output.split('\n').reverse().find((l) => /\b\d+ passed\b/i.test(l));
  if (!line) return null;
  return {
    passed: Number(/(\d+) passed/i.exec(line)[1]),
    failed: Number(/(\d+) failed/i.exec(line)?.[1] || 0),
  };
}

export function toolResult(tool) {
  if (tool.status === 'running') return { text: 'Running…' };
  const output = tool.output || '';
  const lines = output.split('\n').map((l) => l.trimEnd()).filter(Boolean);
  const failed = tool.status === 'failed';
  if (tool.name === 'bash' || tool.kind === 'shell') {
    const tests = testSummary(output);
    const code = tool.kind === 'shell'
      ? tool.exitCode
      : /(?:exited with code|exit code|exit status)\s*:?\s*(-?\d+)/i.exec(output)?.[1];
    const testText = tests ? `${tests.passed.toLocaleString()} passed · ${tests.failed.toLocaleString()} failed` : '';
    if (failed || (code != null && Number(code) !== 0)) {
      return { text: [code != null ? `Exit code ${code}` : 'Failed', testText].filter(Boolean).join(' · '), tone: 'bad' };
    }
    if (tests) return { text: testText, tone: tests.failed ? 'bad' : 'ok' };
    return { text: lines.length ? clip(lines.at(-1), 160) : 'Done' };
  }
  if (failed) return { text: clip(lines[0] || 'Failed', 160), tone: 'bad' };
  if (tool.name === 'edit' && typeof tool.details?.diff === 'string') {
    const [added, removed] = diffCounts(tool.details.diff);
    return { text: `Added ${plural(added, 'line')}, removed ${removed.toLocaleString()}` };
  }
  if (tool.name === 'write' && typeof tool.args?.content === 'string') {
    return { text: `Wrote ${plural(tool.args.content.split('\n').length, 'line')}` };
  }
  if (tool.name === 'read') return { text: `Read ${plural(output.split('\n').length, 'line')}` };
  return { text: clip(lines[0] || 'Done', 160) };
}

// Pi's edit diff: `+12 text`, `-3 text`, ` 4 context`, and `   ...` gaps.
export function diffRows(diff) {
  return diff.split('\n').filter((l) => l.length).map((line) => {
    const m = /^([+\- ])\s*(\d+)?\s?(.*)$/.exec(line);
    if (!m) return { kind: 'ctx', sign: ' ', num: '', text: line };
    const kind = m[1] === '+' ? 'add' : m[1] === '-' ? 'del' : m[2] ? 'ctx' : 'gap';
    return { kind, sign: m[1] === '-' ? '−' : m[1] === '+' ? '+' : ' ', num: m[2] || '', text: m[3] };
  });
}

function diffList(rows, label) {
  return h('ul', { class: 'diff', 'aria-label': label },
    rows.map((r) => h('li', { class: r.kind }, h('span', { class: 'ln' }, r.num), h('span', { class: 'sg' }, r.sign), h('span', {}, r.text))));
}

function outputBlock(output) {
  if (!output || !output.trim()) return null;
  let lines = output.replace(/\n+$/, '').split('\n');
  const total = lines.length;
  let note = null;
  if (total > OUTPUT_LINES) {
    lines = lines.slice(-OUTPUT_LINES);
    note = h('p', { class: 'line' }, `Showing the last ${OUTPUT_LINES} of ${total.toLocaleString()} lines`);
  }
  return [note, h('pre', { 'aria-label': 'Output' }, lines.join('\n'))];
}

// The full arguments and output of an expanded tool call.
function toolDetail(item) {
  const diff = item.name === 'edit' && typeof item.details?.diff === 'string' ? diffRows(item.details.diff) : null;
  const input = argsText(item);
  return [
    input ? h('pre', { class: 'in', 'aria-label': 'Arguments' }, input) : null,
    diff ? diffList(diff, 'Diff') : outputBlock(item.output),
  ].flat().filter(Boolean);
}

// Collapsed to one line; a tap shows the arguments and output until tapped
// again. `expanded` holds the open calls' ids, so re-renders keep them open.
function toolRow(item, expanded) {
  const { name, subject, result } = toolLine(item);
  const key = item.id;
  const detail = h('div', { class: 'tool-detail', id: `tool-${key}` });
  const button = h('button', {
    class: 'tool-line', type: 'button', 'aria-expanded': 'false', 'aria-controls': `tool-${key}`,
    onclick: () => show(!expanded.has(key)),
  },
  h('span', { class: 'b', 'aria-hidden': 'true' }, '●'),
  h('span', { class: 'name' }, name),
  subject ? h('span', { class: 'arg' }, subject) : null,
  h('span', { class: `res ${result.tone || ''}`.trim() }, result.text),
  h('span', { class: 'sr' }, `, ${item.status}`),
  icon('chev', 'tw'));
  function show(open) {
    if (open) expanded.add(key);
    else expanded.delete(key);
    button.setAttribute('aria-expanded', String(open));
    detail.hidden = !open;
    detail.replaceChildren(...(open ? toolDetail(item) : []));
  }
  const row = h('div', { class: `tool ${item.status}` }, button, detail);
  show(expanded.has(key));
  return row;
}

// Paragraphs, fenced code, `code` and **bold**; everything else as typed.
function richText(text) {
  const nodes = [];
  String(text).split('```').forEach((part, i) => {
    if (i % 2) {
      const nl = part.indexOf('\n');
      const code = nl >= 0 && /^[\w+#.-]*$/.test(part.slice(0, nl).trim()) ? part.slice(nl + 1) : part;
      nodes.push(h('pre', {}, code.replace(/\n$/, '')));
      return;
    }
    for (const para of part.split(/\n{2,}/)) if (para.trim()) nodes.push(h('p', {}, inline(para.replace(/^\n+|\n+$/g, ''))));
  });
  return nodes;
}

function inline(text) {
  const out = [];
  const re = /`([^`\n]+)`|\*\*([^*\n]+)\*\*/g;
  let last = 0;
  let m;
  while ((m = re.exec(text))) {
    if (m.index > last) out.push(text.slice(last, m.index));
    out.push(m[1] != null ? h('code', {}, m[1]) : h('strong', {}, m[2]));
    last = re.lastIndex;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

export function renderItem(item, expanded = new Set()) {
  switch (item.kind) {
    case 'user':
      return h('div', { class: 'prompt' }, h('span', {}, item.text));
    case 'assistant': {
      const text = item.blocks.filter((b) => b.type === 'text').map((b) => b.text).join('\n\n').trim();
      if (!text && !item.error) return h('span', { hidden: true });
      return h('div', { class: 'say' }, h('div', {},
        text ? richText(text) : null,
        item.error ? h('p', { class: 'fail' }, item.error) : null));
    }
    case 'tool':
    case 'shell':
      return toolRow(item, expanded);
    case 'custom':
      return h('div', { class: 'say aside' }, h('div', {}, richText(item.text)));
    case 'notice':
      return h('p', { class: `line ${item.tone || ''}` }, item.text);
    case 'worked':
      return h('p', { class: 'worked' }, `Worked for ${elapsed(item.ms)}`);
    default:
      return h('span', { hidden: true });
  }
}

// A session transcript, built from its snapshot and live records. The
// conversation screen renders `items` (re-rendering those in `dirty`, or all
// of them after `reset`); `session()` is its inbox entry and `onLatest(latest)`
// gets the latest action for the inbox card.
export function transcriptModel({ session = () => null, onLatest = () => {} } = {}) {
  const c = {
    items: [],
    tools: new Map(),
    streamIx: null,
    questions: new Map(), // id -> {req, busy, error, done, draft}
    working: false,
    startedAt: null,
    loaded: false,
    ended: null,
    model: null,
    queue: [],
    dirty: new Set(),
    reset: true,
  };

  function push(item) {
    c.items.push(item);
    c.dirty.add(item);
    return item;
  }
  function touch(item) {
    c.dirty.add(item);
  }

  function closeStream() {
    const item = c.items[c.streamIx];
    if (item) {
      item.streaming = false;
      touch(item);
    }
    c.streamIx = null;
  }

  function settleTools() {
    for (const tool of c.tools.values()) {
      if (tool.status === 'running') {
        tool.status = 'failed';
        touch(tool);
      }
    }
  }

  function remember(latest) {
    if (latest) onLatest(latest);
  }

  function toolLatest(name, args) {
    const verb = TOOL_VERBS[name];
    const subject = toolSubject(name, args);
    return verb ? { lead: verb, code: subject } : { lead: toolTitle(name), code: subject };
  }

  function userText(message) {
    const text = textOf(message.content);
    return text.startsWith(AGENT_WAKE) ? null : text;
  }

  function assistantError(message) {
    if (message.stopReason === 'error') return message.errorMessage || 'The provider returned an error';
    if (message.stopReason === 'aborted') return 'Aborted';
    return null;
  }

  // `kept` holds the questions from before a new snapshot: one still asked
  // keeps its sending/answered state and draft.
  function addQuestion(req, kept) {
    if (!req?.id || !DIALOGS.has(req.method) || c.questions.has(req.id)) return;
    const q = kept?.get(req.id);
    if (q) q.req = req;
    c.questions.set(req.id, q || { req, busy: false, error: '', done: false });
  }

  function loadSnapshot(snap) {
    c.items = [];
    c.tools.clear();
    c.streamIx = null;
    c.reset = true;
    c.dirty.clear();
    const messages = Array.isArray(snap?.messages) ? snap.messages : [];
    // A call with no result yet is still running while the agent streams.
    const streaming = Boolean(snap?.state?.isStreaming);
    const results = new Map();
    for (const m of messages) if (m?.role === 'toolResult') results.set(m.toolCallId, m);
    for (const m of messages) {
      switch (m?.role) {
        case 'user': {
          const text = userText(m);
          if (text != null) push({ kind: 'user', text });
          break;
        }
        case 'assistant': {
          push({ kind: 'assistant', blocks: blocksOf(m.content), streaming: false, error: assistantError(m) });
          for (const block of Array.isArray(m.content) ? m.content : []) {
            if (block?.type !== 'toolCall') continue;
            const result = results.get(block.id);
            const tool = push({
              kind: 'tool', id: block.id, name: block.name, args: block.arguments || {},
              status: result ? (result.isError ? 'failed' : 'done') : streaming ? 'running' : 'failed',
              output: result ? textOf(result.content) : '',
              details: result?.details || null,
            });
            c.tools.set(block.id, tool);
          }
          break;
        }
        case 'bashExecution':
          // Its place in the history names it, the same in every snapshot.
          push({ kind: 'shell', id: `shell-${c.items.length}`, command: m.command || '', output: m.output || '', exitCode: m.exitCode ?? null, status: m.exitCode ? 'failed' : 'done' });
          break;
        case 'custom':
          if (m.display !== false && textOf(m.content).trim()) push({ kind: 'custom', text: textOf(m.content) });
          break;
        default:
          break;
      }
    }
    c.working = streaming;
    const entry = session();
    c.startedAt = c.working ? (entry?.state === 'working' && validTime(entry.since) && entry.since) || Date.now() : null;
    c.model = snap?.state?.model?.id || null;
    const kept = c.questions;
    c.questions = new Map();
    for (const q of Array.isArray(snap?.questions) ? snap.questions : []) addQuestion(q, kept);
    c.loaded = true;
    c.ended = null;
    // The latest action, for the inbox card.
    for (let i = c.items.length - 1; i >= 0; i--) {
      const item = c.items[i];
      if (item.kind === 'tool') {
        remember(toolLatest(item.name, item.args));
        break;
      }
      if (item.kind === 'assistant') {
        const text = item.blocks.filter((b) => b.type === 'text').map((b) => b.text).join(' ').trim();
        if (text) {
          remember({ lead: firstLine(text, 140) });
          break;
        }
      }
    }
    const open = [...c.questions.values()].at(-1);
    if (open) remember({ lead: open.req.title || open.req.message || 'Asks a question' });
  }

  function applyRecord(r) {
    switch (r?.type) {
      case 'agent_start':
        c.working = true;
        if (c.startedAt == null) c.startedAt = Date.now();
        break;
      case 'agent_end':
        c.working = false;
        break;
      case 'agent_settled':
        c.working = false;
        closeStream();
        settleTools();
        if (c.startedAt != null) push({ kind: 'worked', ms: Date.now() - c.startedAt });
        c.startedAt = null;
        break;
      case 'message_start': {
        const m = r.message || {};
        if (m.role === 'user') {
          const text = userText(m);
          if (text != null) push({ kind: 'user', text });
        } else if (m.role === 'assistant') {
          closeStream();
          push({ kind: 'assistant', blocks: blocksOf(m.content), streaming: true, error: null });
          c.streamIx = c.items.length - 1;
        }
        break;
      }
      case 'message_update': {
        const update = r.assistantMessageEvent || {};
        if (c.streamIx == null) {
          // Attached mid-message: the snapshot didn't hold it yet.
          push({ kind: 'assistant', blocks: [], streaming: true, error: null });
          c.streamIx = c.items.length - 1;
        }
        const item = c.items[c.streamIx];
        const at = Number(update.contentIndex) || 0;
        // Blocks before this one that the stream hasn't described yet.
        while (item.blocks.length <= at) item.blocks.push({ type: 'pending', text: '' });
        const block = item.blocks[at];
        switch (update.type) {
          case 'text_start': item.blocks[at] = { type: 'text', text: '' }; break;
          case 'text_delta':
            if (block.type === 'text') block.text += update.delta || '';
            else item.blocks[at] = { type: 'text', text: update.delta || '' };
            break;
          case 'text_end': item.blocks[at] = { type: 'text', text: update.content || block.text || '' }; break;
          case 'thinking_start': case 'thinking_delta': case 'thinking_end': item.blocks[at] = { type: 'thinking', text: '' }; break;
          default: break;
        }
        touch(item);
        break;
      }
      case 'message_end': {
        const m = r.message || {};
        if (m.role === 'custom') {
          if (m.display !== false && textOf(m.content).trim()) push({ kind: 'custom', text: textOf(m.content) });
        } else if (m.role === 'assistant' && c.streamIx != null) {
          const item = c.items[c.streamIx];
          item.blocks = blocksOf(m.content);
          item.streaming = false;
          item.error = assistantError(m);
          touch(item);
          c.streamIx = null;
          const text = item.blocks.filter((b) => b.type === 'text').map((b) => b.text).join(' ').trim();
          if (text) remember({ lead: firstLine(text, 140) });
        }
        break;
      }
      case 'tool_execution_start': {
        // The snapshot may already hold this call, still running.
        const known = c.tools.get(r.toolCallId);
        if (known) {
          known.status = 'running';
          touch(known);
        } else {
          c.tools.set(r.toolCallId, push({ kind: 'tool', id: r.toolCallId, name: r.toolName, args: r.args || {}, status: 'running', output: '', details: null }));
        }
        remember(toolLatest(r.toolName, r.args));
        break;
      }
      case 'tool_execution_update': {
        const tool = c.tools.get(r.toolCallId);
        if (tool) {
          tool.output = textOf(r.partialResult?.content);
          touch(tool);
        }
        break;
      }
      case 'tool_execution_end': {
        const tool = c.tools.get(r.toolCallId);
        if (tool) {
          tool.status = r.isError ? 'failed' : 'done';
          tool.output = textOf(r.result?.content);
          tool.details = r.result?.details || null;
          touch(tool);
          if (r.isError) remember({ lead: `${toolTitle(tool.name)} failed`, code: toolSubject(tool.name, tool.args) });
        }
        break;
      }
      case 'extension_ui_request':
        if (DIALOGS.has(r.method)) {
          addQuestion(r);
          remember({ lead: r.title || r.message || 'Asks a question' });
        } else if (r.method === 'notify' && r.message) {
          push({ kind: 'notice', text: r.message, tone: r.notifyType === 'error' ? 'bad' : r.notifyType === 'warning' ? 'warn' : '' });
        }
        break;
      case 'queue_update':
        c.queue = [...(r.steering || []), ...(r.followUp || [])].map(String);
        break;
      case 'auto_retry_start':
        push({ kind: 'notice', tone: 'warn', text: `Retrying (${r.attempt || 0}/${r.maxAttempts || 0}): ${r.errorMessage || 'provider error'}` });
        break;
      case 'auto_retry_end':
        if (r.success === false) push({ kind: 'notice', tone: 'bad', text: r.finalError || 'Retries exhausted' });
        break;
      case 'compaction_start':
        push({ kind: 'notice', text: 'Compacting context…' });
        break;
      case 'extension_error':
        push({ kind: 'notice', tone: 'bad', text: `Extension error (${r.event || '?'}): ${r.error || ''}` });
        break;
      default:
        break;
    }
  }

  return { c, loadSnapshot, applyRecord };
}

function conversation(machineId, sessionId) {
  const meta = () => findSession(machineId, sessionId);
  const { c, loadSnapshot, applyRecord } = transcriptModel({
    session: () => meta().session,
    onLatest: (latest) => state.latest.set(key(machineId, sessionId), latest),
  });
  Object.assign(c, {
    linked: true,
    sending: false,
    refusals: 0, // the host refused the stream this many times in a row
    gone: false, // and lists no such session
    asked: null, // the questions as last drawn
    stick: true, // the transcript follows its end until the reader scrolls up
  });
  const expanded = new Set(); // the tool calls the reader opened, by id

  const title = h('h1', { tabindex: '-1' });
  const where = h('p', { class: 'where' });
  const tx = h('div', { class: 'tx', role: 'log', 'aria-label': 'Transcript' });
  const ended = h('p', { class: 'ended', role: 'status', hidden: true });
  const asks = h('section', { class: 'asks', 'aria-label': 'Questions from the agent' });
  const elapsedText = h('span', { class: 'el' });
  const thinkingLabel = h('span', {});
  const stopButton = h('button', { class: 'stop', type: 'button', 'aria-label': 'Stop the agent', onclick: stop }, icon('stop', 'fill'), 'Stop');
  const thinking = h('div', { class: 'thinking', role: 'status', hidden: true },
    h('span', { class: 'flower', 'aria-hidden': 'true' }, '✻'), thinkingLabel, elapsedText, stopButton);
  const stopError = h('p', { class: 'err', role: 'alert' });
  const queued = h('ul', { class: 'queued', 'aria-label': 'Queued messages' });
  const input = h('textarea', { id: 'composer', rows: '1', placeholder: 'Message the agent…', autocomplete: 'off', oninput: grow, onkeydown: (e) => {
    if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
      e.preventDefault();
      send();
    }
  } });
  const sendButton = h('button', { class: 'round send', type: 'submit', 'aria-label': 'Send' }, icon('up'));
  const sendError = h('p', { class: 'err', role: 'alert' });
  const form = h('form', { class: 'composer', onsubmit: (e) => {
    e.preventDefault();
    send();
  } }, h('div', { class: 'box' }, h('label', { class: 'sr', for: 'composer' }, 'Message to the agent'), input, sendButton), sendError);

  screen.replaceChildren(
    h('header', { class: 'convhead' }, backLink(), h('div', { class: 'tw' }, title, where)),
    h('main', {}, tx, ended, asks, h('div', { class: 'thinkwrap' }, thinking, stopError), queued, form),
  );
  tx.append(h('p', { class: 'loading', role: 'status' }, icon('spin', 'spin'), 'Loading the conversation…'));
  const follow = () => {
    if (c.stick) tx.scrollTop = tx.scrollHeight;
  };
  tx.addEventListener('scroll', () => {
    c.stick = tx.scrollHeight - tx.scrollTop - tx.clientHeight < 80;
  });
  // A question card, the keyboard or a new line resizing the transcript.
  const resized = new ResizeObserver(follow);
  resized.observe(tx);

  function grow() {
    input.style.height = 'auto';
    input.style.height = `${input.scrollHeight}px`;
  }

  // -- model

  const isWorking = () => (c.loaded ? c.working : meta().session?.state === 'working');

  // -- view

  let frame = 0;
  function schedule() {
    if (!frame) frame = requestAnimationFrame(flush);
  }

  function flush() {
    frame = 0;
    if (c.reset) {
      c.stick = true;
      tx.replaceChildren();
      for (const item of c.items) tx.append((item.el = renderItem(item, expanded)));
      if (c.loaded && !c.items.length) tx.append(h('p', { class: 'line first' }, 'No messages yet. Write the first one below.'));
      c.reset = false;
    } else {
      tx.querySelector(':scope > .line.first')?.remove();
      for (const item of c.dirty) {
        const node = renderItem(item, expanded);
        if (item.el?.isConnected) {
          item.el.replaceWith(node);
        } else {
          tx.append(node);
        }
        item.el = node;
      }
    }
    c.dirty.clear();
    drawChrome();
  }

  function drawHeader() {
    const { machine, session } = meta();
    const name = session?.title?.trim() || basename(session?.cwd) || 'Session';
    title.textContent = name;
    title.title = name;
    document.title = `${name} · Gentle Shell`;
    where.textContent = [machine?.name, session?.cwd, c.model].filter(Boolean).join(' · ');
  }

  function drawChrome() {
    drawHeader();
    const { machine } = meta();
    const off = machine?.status === 'unreachable';
    const working = isWorking() && !c.ended && !c.gone;
    const waits = [...c.questions.values()].some((q) => !q.done);
    thinking.hidden = !working;
    thinking.classList.toggle('waits', waits);
    thinkingLabel.textContent = waits ? 'Waiting for you' : 'Thinking…';
    tick();
    tx.setAttribute('aria-busy', String(working));

    ended.hidden = !c.ended && !off;
    ended.textContent = c.ended
      ? `This session ended${c.ended === true ? '' : `: ${c.ended}`}.`
      : off ? `${machine.name} is not reachable (${lastSeen(machine)}). Messages can't be sent until it is back.` : '';

    // Redraw the questions only when one changed, so typing an answer keeps
    // its field while records stream in.
    const asked = JSON.stringify([...c.questions.values()].map((q) => [q.req.id, q.busy, q.done, q.error]));
    if (asked !== c.asked) {
      c.asked = asked;
      refill(asks, [...c.questions.values()].map(askCard));
    }
    refill(queued, c.queue.map((text) => h('li', {}, `Queued · ${firstLine(text, 120)}`)));

    const blocked = Boolean(c.ended) || c.gone || off;
    input.disabled = blocked;
    sendButton.disabled = blocked || c.sending;
    input.placeholder = working ? 'Steer the agent…' : 'Message the agent…';
    sendButton.setAttribute('aria-label', working ? 'Send to the running agent' : 'Send');
    follow();
  }

  function tick() {
    elapsedText.textContent = isWorking() && c.startedAt ? elapsed(Date.now() - c.startedAt) : '';
  }

  function askCard(q) {
    const r = q.req;
    const id = `ask-${r.id}`;
    const disabled = q.busy || q.done;
    const answer = (payload) => sendAnswer(q, payload);
    let body;
    if (r.method === 'confirm') {
      body = [
        r.message ? h('div', { class: 'cmd' }, r.message) : null,
        h('div', { class: 'acts' },
          h('button', { class: 'btn sec', type: 'button', disabled, 'data-key': `${id}-deny`, onclick: () => answer({ confirmed: false }) }, 'Deny'),
          h('button', { class: 'btn primary', type: 'button', disabled, 'data-key': `${id}-ok`, onclick: () => answer({ confirmed: true }) }, 'Approve')),
      ];
    } else if (r.method === 'select') {
      body = [
        r.message ? h('p', { class: 'msg' }, r.message) : null,
        h('div', { class: 'choices' }, (r.options || []).map((option, i) => {
          const label = typeof option === 'string' ? option : option?.label ?? String(option);
          return h('button', { class: 'btn sec', type: 'button', disabled, 'data-key': `${id}-${i}`, onclick: () => answer({ value: label }) }, label);
        })),
        h('button', { class: 'dismiss', type: 'button', disabled, 'data-key': `${id}-x`, onclick: () => answer({ cancelled: true }) }, 'Dismiss'),
      ];
    } else {
      const field = r.method === 'editor'
        ? h('textarea', { id: `${id}-v`, disabled }, r.prefill || '')
        : h('input', { id: `${id}-v`, type: 'text', placeholder: r.placeholder || '', disabled, autocomplete: 'off' });
      field.dataset.key = `${id}-v`;
      if (q.draft != null) field.value = q.draft;
      field.addEventListener('input', () => { q.draft = field.value; });
      body = h('form', { class: 'choices', onsubmit: (e) => {
        e.preventDefault();
        answer({ value: field.value });
      } },
      h('label', { class: 'sr', for: `${id}-v` }, r.title || 'Answer'),
      field,
      h('div', { class: 'acts' },
        h('button', { class: 'btn sec', type: 'button', disabled, 'data-key': `${id}-x`, onclick: () => answer({ cancelled: true }) }, 'Cancel'),
        h('button', { class: 'btn primary', type: 'submit', disabled, 'data-key': `${id}-ok` }, 'Send')));
    }
    return h('article', { class: 'ask', 'aria-labelledby': `${id}-q` },
      h('h2', { class: 'q', id: `${id}-q` }, r.title || (r.method === 'confirm' ? 'Allow this?' : 'The agent asks')),
      body,
      h('p', { class: 'outcome', role: 'status' }, q.busy ? 'Sending…' : q.done ? 'Answered. Waiting for the agent…' : ''),
      h('p', { class: 'err', role: 'alert' }, q.error));
  }

  // -- actions

  async function sendAnswer(q, payload) {
    q.busy = true;
    q.error = '';
    drawChrome();
    try {
      await request('api/answer', { machine: machineId, session: sessionId, id: q.req.id, ...payload });
      q.done = true;
    } catch (error) {
      q.error = `${error.message} Your answer wasn't recorded; you can try again.`;
    }
    q.busy = false;
    drawChrome();
  }

  async function send() {
    const text = input.value.trim();
    if (!text || c.sending || input.disabled) return;
    const steer = isWorking();
    c.sending = true;
    sendError.textContent = '';
    drawChrome();
    try {
      await request('api/command', { machine: machineId, session: sessionId, command: steer ? { type: 'steer', message: text } : { type: 'prompt', message: text } });
      if (input.value.trim() === text) input.value = '';
      grow();
    } catch (error) {
      sendError.textContent = error.message;
    }
    c.sending = false;
    drawChrome();
  }

  async function stop() {
    stopButton.disabled = true;
    stopError.textContent = '';
    try {
      await request('api/command', { machine: machineId, session: sessionId, command: { type: 'abort' } });
    } catch (error) {
      stopError.textContent = `Couldn't stop it: ${error.message}`;
    }
    stopButton.disabled = false;
  }

  // -- live stream

  const live = stream(
    `api/session?machine=${encodeURIComponent(machineId)}&session=${encodeURIComponent(sessionId)}`,
    {
      snapshot(snap) {
        loadSnapshot(snap);
        schedule();
      },
      record(r) {
        if (!c.loaded) return;
        applyRecord(r);
        schedule();
      },
      resolved(data) {
        c.questions.delete(data?.id);
        drawChrome();
      },
      ended(data) {
        c.ended = data?.reason || true;
        c.working = false;
        live.close();
        c.linked = true;
        showBanner();
        drawChrome();
      },
    },
    (up, refusals) => {
      c.linked = up;
      c.refusals = refusals;
      showBanner();
      checkGone();
    },
  );

  // The host keeps refusing this session's stream and its machine, connected,
  // doesn't list it: say so instead of loading forever.
  function checkGone() {
    if (c.gone || c.ended || c.refusals < GONE_AFTER || !state.linked || !state.machines) return;
    const { machine, session } = meta();
    if (session || (machine && machine.status !== 'connected')) return;
    live.close();
    c.linked = true;
    showBanner();
    if (c.loaded) {
      c.ended = true;
    } else {
      c.gone = true;
      tx.replaceChildren(h('div', { class: 'empty' },
        h('h2', {}, 'This session isn’t there'),
        h('p', {}, `It ended, or it was closed on ${machine?.name || 'its machine'}.`),
        h('a', { class: 'btn sec', href: '#/' }, icon('back'), 'Back to Inbox')));
    }
    drawChrome();
  }

  drawChrome();
  const stopTick = every(1000, tick);
  return {
    machines() {
      drawChrome();
      checkGone();
    },
    revive: () => live.revive(),
    streamDown: () => !c.linked,
    leave() {
      live.close();
      stopTick();
      resized.disconnect();
      cancelAnimationFrame(frame);
      document.title = 'Gentle Shell';
    },
  };
}

// ---------------------------------------------------------------------------
// 4 · Machines and a new session

// The folder above `path` (POSIX or Windows), or null at a root.
export function parentPath(path) {
  const trimmed = String(path || '').replace(/[\\/]+$/, '');
  if (!trimmed || /^[A-Za-z]:$/.test(trimmed)) return null;
  const at = Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\'));
  if (at < 0) return null;
  const parent = trimmed.slice(0, at);
  const sep = trimmed[at];
  if (!parent) return sep; // `/a` -> `/`
  return /^[A-Za-z]:$/.test(parent) ? parent + sep : parent; // `C:\a` -> `C:\`
}

// `name` inside `path`, with the separator `path` already uses.
export function joinPath(path, name) {
  const base = String(path || '');
  if (/[\\/]$/.test(base)) return base + name;
  const sep = base.match(/[\\/]/g)?.at(-1) || '/';
  return `${base}${sep}${name}`;
}

function machineStatus(machine) {
  if (machine.status === 'connected') return { text: 'Online', tone: 'on', icon: 'check' };
  if (machine.status === 'connecting') return { text: 'Connecting…', tone: 'wait', icon: 'spin' };
  return { text: `Not reachable · ${lastSeen(machine)}`, tone: 'off', icon: 'off' };
}

function sessionCounts(machine) {
  const sessions = machine.sessions || [];
  const working = sessions.filter((s) => s.state === 'working').length;
  const need = sessions.filter((s) => s.state === 'waiting').length;
  const parts = [];
  if (working) parts.push(`${working} working`);
  if (need) parts.push(`${need} ${need === 1 ? 'needs' : 'need'} you`);
  if (!parts.length) parts.push(plural(sessions.length, 'session'));
  return parts.join(', ');
}

function machinesScreen() {
  const pick = { machine: null, path: null, entries: null, loading: false, error: '', opening: false, openError: '', seq: 0 };
  let left = false; // the screen was left: ignore what still comes back
  const machineList = h('div', {});
  const folders = h('div', {});
  const startButton = h('button', { class: 'btn primary', type: 'button', onclick: start });
  const openError = h('p', { class: 'err', role: 'alert' });
  screen.replaceChildren(
    navbar('Machines'),
    h('main', {}, h('div', { class: 'scroll' }, machineList, folders), h('div', { class: 'foot' }, openError, startButton)),
  );

  const selected = () => (state.machines || []).find((m) => m.id === pick.machine) || null;

  function choose(machine) {
    if (machine.status !== 'connected' || machine.id === pick.machine) return;
    pick.machine = machine.id;
    pick.path = null;
    pick.entries = null;
    browse('');
    draw();
  }

  async function browse(path) {
    const seq = ++pick.seq;
    pick.loading = true;
    pick.error = '';
    drawFolders();
    drawFoot();
    try {
      const data = await request(`api/browse?machine=${encodeURIComponent(pick.machine)}&path=${encodeURIComponent(path)}`);
      if (seq !== pick.seq) return;
      pick.path = data.path;
      pick.entries = Array.isArray(data.entries) ? data.entries : [];
    } catch (error) {
      if (seq !== pick.seq) return;
      pick.error = error.message;
    }
    pick.loading = false;
    drawFolders();
    drawFoot();
  }

  async function start() {
    const machine = selected();
    if (!machine || !pick.path || pick.loading || pick.opening) return;
    pick.opening = true;
    openError.textContent = '';
    drawFoot();
    try {
      const data = await request('api/open', { machine: machine.id, cwd: pick.path });
      if (left) return;
      if (!data?.session) throw new Error(`${machine.name} didn't say which session it started.`);
      location.hash = sessionHref(machine.id, data.session);
      return;
    } catch (error) {
      if (left) return;
      openError.textContent = `Couldn't start a session: ${error.message}`;
    }
    pick.opening = false;
    drawFoot();
  }

  function radioKeys(event) {
    const radios = [...machineList.querySelectorAll('[role=radio]:not(:disabled)')];
    const at = radios.indexOf(document.activeElement);
    if (at < 0) return;
    const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key];
    if (!step) return;
    event.preventDefault();
    const next = radios[(at + step + radios.length) % radios.length];
    next.focus();
    next.click();
  }

  function drawMachines() {
    if (!state.machines) {
      refill(machineList, h('p', { class: 'loading', role: 'status' }, icon('spin', 'spin'), 'Loading machines…'));
      return;
    }
    if (!pick.machine || selected()?.status !== 'connected') {
      const first = [...state.machines].sort((a, b) => Number(b.host) - Number(a.host)).find((m) => m.status === 'connected');
      if (first && first.id !== pick.machine) {
        pick.machine = first.id;
        pick.path = null;
        pick.entries = null;
        browse('');
      }
    }
    const items = state.machines.map((machine) => {
      const status = machineStatus(machine);
      const descId = `m-${machine.id}-d`;
      const checked = machine.id === pick.machine;
      const selectable = machine.status === 'connected';
      return h('li', {}, h('button', {
        class: 'opt', type: 'button', role: 'radio', 'aria-checked': String(checked), disabled: !selectable,
        tabindex: checked || (!pick.machine && selectable) ? '0' : '-1', 'aria-describedby': descId, 'data-key': `m-${machine.id}`,
        onclick: () => choose(machine),
      },
      h('span', { class: 'oi' }, icon(machine.status === 'unreachable' ? 'off' : osIcon(machine.os))),
      h('span', { class: 'ol' },
        h('b', {}, machine.name, machine.host ? h('span', { class: 'tag' }, 'Host') : null),
        h('span', { id: descId }, [osName(machine.os), status.text, machine.status === 'connected' ? sessionCounts(machine) : null].filter(Boolean).join(' · '))),
      h('span', { class: 'radio' })));
    });
    refill(machineList, [
      h('h2', { class: 'label eyebrow', id: 'start-on' }, 'Start a session on'),
      state.machines.length
        ? h('ul', { class: 'opts', role: 'radiogroup', 'aria-labelledby': 'start-on', onkeydown: radioKeys }, items)
        : h('p', { class: 'hint' }, 'No machines yet. Add them in Gentle Shell on a computer: Settings › Remote access.'),
      state.machines.length && !state.machines.some((m) => m.status === 'connected')
        ? h('p', { class: 'hint' }, 'No machine is connected right now. Sessions can start once one is back.')
        : null,
    ]);
  }

  function drawFolders() {
    const machine = selected();
    if (!machine) {
      refill(folders, []);
      return;
    }
    const parent = parentPath(pick.path);
    const recent = [...new Set((machine.sessions || []).map((s) => s.cwd).filter(Boolean))].slice(0, 5);
    const children = [
      h('h2', { class: 'label eyebrow', id: 'folder-on' }, `Folder on ${machine.name}`),
      h('div', { class: 'where-row' },
        h('span', { class: 'path' }, pick.path || '~'),
        h('button', { class: 'btn sec small', type: 'button', disabled: !parent || pick.loading, 'data-key': 'up', onclick: () => browse(parent) }, icon('up'), 'Up')),
    ];
    if (recent.length) {
      children.push(h('ul', { class: 'opts', 'aria-label': 'Recent folders' }, recent.map((cwd) => h('li', {}, h('button', {
        class: 'opt compact', type: 'button', 'data-key': `r-${cwd}`, onclick: () => browse(cwd),
      }, h('span', { class: 'oi' }, icon('folder')), h('span', { class: 'ol' }, h('b', {}, basename(cwd)), h('span', { class: 'path' }, `Recent · ${cwd}`)), icon('chev', 'go'))))));
    }
    if (pick.loading) {
      children.push(h('p', { class: 'loading', role: 'status' }, icon('spin', 'spin'), 'Reading the folder…'));
    } else if (pick.error) {
      children.push(h('p', { class: 'err', role: 'alert' }, `Couldn't read the folder: ${pick.error}`),
        h('button', { class: 'btn sec small', type: 'button', onclick: () => browse(pick.path || '') }, 'Try again'));
    } else if (pick.entries) {
      const dirs = pick.entries
        .filter((e) => e?.dir && e.name && !e.name.startsWith('.'))
        .sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }));
      children.push(dirs.length
        ? h('ul', { class: 'opts', 'aria-label': `Folders in ${basename(pick.path)}` }, dirs.map((entry) => h('li', {}, h('button', {
          class: 'opt compact', type: 'button', 'data-key': `f-${entry.name}`, onclick: () => browse(joinPath(pick.path, entry.name)),
        }, h('span', { class: 'oi' }, icon('folder')), h('span', { class: 'ol' }, h('b', {}, entry.name, entry.repo ? h('span', { class: 'tag' }, 'Repo') : null)), icon('chev', 'go')))))
        : h('p', { class: 'hint' }, 'No folders inside this one.'));
    }
    refill(folders, children);
  }

  function drawFoot() {
    const machine = selected();
    const ready = machine?.status === 'connected' && pick.path && !pick.loading;
    startButton.disabled = !ready || pick.opening;
    startButton.textContent = pick.opening
      ? 'Starting…'
      : ready ? `Start in ${basename(pick.path)}` : 'Start a session';
  }

  function draw() {
    drawMachines();
    drawFolders();
    drawFoot();
  }
  draw();
  return {
    machines: draw,
    leave() {
      left = true;
      pick.seq++;
    },
  };
}

// ---------------------------------------------------------------------------
// Settings: the host and its machines; notifications come later

function settingsScreen() {
  const body = h('div', { class: 'scroll' });
  screen.replaceChildren(navbar('Settings'), h('main', {}, body));
  const draw = () => {
    if (!state.machines) {
      refill(body, h('p', { class: 'loading', role: 'status' }, icon('spin', 'spin'), 'Loading…'));
      return;
    }
    const host = hostMachine();
    const row = (machine) => {
      const status = machineStatus(machine);
      return h('div', { class: 'srow' },
        h('span', { class: 'ci' }, icon(osIcon(machine.os))),
        h('b', {}, machine.name, machine.host ? h('span', { class: 'tag' }, 'Host') : null),
        h('span', { class: 'd' }, [osName(machine.os), sessionCounts(machine)].filter(Boolean).join(' · ')),
        h('span', { class: `st ${status.tone}` }, icon(status.icon, status.tone === 'wait' ? 'spin' : ''), status.tone === 'off' ? 'Not reachable' : status.text));
    };
    refill(body, [
      h('h2', { class: 'label eyebrow' }, 'Host'),
      h('div', { class: 'sgroup' }, host
        ? h('div', { class: 'srow' }, h('span', { class: 'ci' }, icon('server')), h('b', {}, host.name), h('span', { class: 'd' }, 'Serves this page and keeps the machine list'))
        : h('p', { class: 'hint' }, 'The host didn’t name itself.')),
      h('h2', { class: 'label eyebrow' }, 'Machines'),
      h('div', { class: 'sgroup' }, state.machines.length
        ? state.machines.map(row)
        : h('p', { class: 'hint' }, 'No machines yet. Add them in Gentle Shell on a computer: Settings › Remote access.')),
      h('h2', { class: 'label eyebrow' }, 'Notifications'),
      h('div', { class: 'sgroup' }, h('button', { class: 'srow', type: 'button', disabled: true },
        h('span', { class: 'ci' }, icon('bell')), h('b', {}, 'Notifications · coming soon'))),
    ]);
  };
  draw();
  return { machines: draw };
}

// ---------------------------------------------------------------------------

function boot() {
  events = openEvents();
  for (const name of ['online', 'focus']) window.addEventListener(name, reviveAll);
  document.addEventListener('visibilitychange', () => {
    if (document.visibilityState === 'visible') reviveAll();
  });
  window.addEventListener('hashchange', route);
  route();
  if ('serviceWorker' in navigator && window.isSecureContext) {
    navigator.serviceWorker.register('sw.js').catch(() => {});
  }
}

if (globalThis.document) boot();
