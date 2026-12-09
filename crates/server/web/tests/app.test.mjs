// Phone client tests: `node --test crates/server/web/tests/app.test.mjs crates/server/web/tests/rich.test.mjs`.
import test from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import * as app from '../app.js';
import {
  ago,
  diffRows,
  groupOf,
  joinPath,
  parentPath,
  profilesOf,
  renderItem,
  routeParts,
  testSummary,
  toolLine,
  toolResult,
  transcriptModel,
} from '../app.js';

test('testSummary sums cargo crates and reads node and plain summaries', () => {
  const cargo = 'test result: ok. 3 passed; 0 failed; 0 ignored\n…\ntest result: FAILED. 4 passed; 2 failed; 0 ignored';
  assert.deepEqual(testSummary(cargo), { passed: 7, failed: 2 });
  assert.deepEqual(testSummary('# tests 5\n# pass 4\n# fail 1\n'), { passed: 4, failed: 1 });
  assert.deepEqual(testSummary('Tests: 1 failed, 40 passed, 41 total'), { passed: 40, failed: 1 });
  assert.deepEqual(testSummary('=== 20 passed in 1.2s ==='), { passed: 20, failed: 0 });
  assert.equal(testSummary('compiled'), null);
});

test('diffRows reads added, removed, context and gap lines', () => {
  assert.deepEqual(diffRows('+12 added\n-3 removed\n 4 kept\n   ...\n'), [
    { kind: 'add', sign: '+', num: '12', text: 'added' },
    { kind: 'del', sign: '−', num: '3', text: 'removed' },
    { kind: 'ctx', sign: ' ', num: '4', text: 'kept' },
    { kind: 'gap', sign: ' ', num: '', text: '...' },
  ]);
});

test('toolResult summarizes bash, edit, read and running tools', () => {
  assert.deepEqual(toolResult({ name: 'bash', status: 'running' }), { text: 'Running…' });
  assert.deepEqual(
    toolResult({ name: 'bash', status: 'done', output: 'test result: ok. 9 passed; 1 failed; 0 ignored' }),
    { text: '9 passed · 1 failed', tone: 'bad' },
  );
  assert.deepEqual(
    toolResult({ name: 'bash', status: 'failed', output: 'boom\nexited with code 2' }),
    { text: 'Exit code 2', tone: 'bad' },
  );
  assert.deepEqual(
    toolResult({ name: 'edit', status: 'done', details: { diff: '+1 a\n+2 b\n-3 c' } }),
    { text: 'Added 2 lines, removed 1' },
  );
  assert.deepEqual(toolResult({ name: 'read', status: 'done', output: 'a\nb\nc' }), { text: 'Read 3 lines' });
});

test('applyRecord builds a turn from live records', () => {
  const latest = [];
  const { c, loadSnapshot, applyRecord } = transcriptModel({ onLatest: (l) => latest.push(l) });
  loadSnapshot({ messages: [], state: { isStreaming: false }, questions: [] });
  for (const r of [
    { type: 'agent_start' },
    { type: 'message_start', message: { role: 'user', content: 'run the tests' } },
    { type: 'message_start', message: { role: 'assistant', content: [] } },
    { type: 'message_update', assistantMessageEvent: { type: 'text_delta', contentIndex: 0, delta: 'On it' } },
    { type: 'message_end', message: { role: 'assistant', content: [{ type: 'text', text: 'On it.' }] } },
    { type: 'tool_execution_start', toolCallId: 't1', toolName: 'bash', args: { command: 'cargo test' } },
    { type: 'tool_execution_update', toolCallId: 't1', partialResult: { content: [{ type: 'text', text: 'Compiling' }] } },
    { type: 'tool_execution_end', toolCallId: 't1', isError: false, result: { content: [{ type: 'text', text: 'ok' }] } },
    { type: 'agent_settled' },
  ]) applyRecord(r);
  assert.deepEqual(c.items.map((i) => i.kind), ['user', 'assistant', 'tool', 'worked']);
  assert.equal(c.items[1].blocks[0].text, 'On it.');
  assert.equal(c.items[1].streaming, false);
  assert.equal(c.items[2].status, 'done');
  assert.equal(c.items[2].output, 'ok');
  assert.equal(c.working, false);
  assert.deepEqual(latest, [{ lead: 'On it.' }, { lead: 'Running', code: 'cargo test' }]);
});

test('a message update before its start leaves a pending block for the gap', () => {
  const { c, loadSnapshot, applyRecord } = transcriptModel();
  loadSnapshot({ messages: [] });
  applyRecord({ type: 'message_update', assistantMessageEvent: { type: 'text_delta', contentIndex: 1, delta: 'hi' } });
  assert.deepEqual(c.items[0].blocks, [{ type: 'pending', text: '' }, { type: 'text', text: 'hi' }]);
});

const turn = [
  { role: 'user', content: 'go' },
  {
    role: 'assistant',
    content: [
      { type: 'toolCall', id: 'ok', name: 'read', arguments: { path: 'a' } },
      { type: 'toolCall', id: 'bad', name: 'read', arguments: { path: 'b' } },
      { type: 'toolCall', id: 'open', name: 'bash', arguments: { command: 'sleep 9' } },
    ],
  },
  { role: 'toolResult', toolCallId: 'ok', content: 'x' },
  { role: 'toolResult', toolCallId: 'bad', content: 'nope', isError: true },
];
const statuses = (c) => c.items.filter((i) => i.kind === 'tool').map((i) => [i.id, i.status]);

test('loadSnapshot keeps unanswered calls running while the agent streams', () => {
  const { c, loadSnapshot, applyRecord } = transcriptModel();
  loadSnapshot({ messages: turn, state: { isStreaming: true } });
  assert.deepEqual(statuses(c), [['ok', 'done'], ['bad', 'failed'], ['open', 'running']]);
  // Its start record reuses the snapshot's item instead of adding a second.
  applyRecord({ type: 'tool_execution_start', toolCallId: 'open', toolName: 'bash', args: { command: 'sleep 9' } });
  assert.deepEqual(statuses(c), [['ok', 'done'], ['bad', 'failed'], ['open', 'running']]);
});

test('loadSnapshot marks unanswered calls failed once the agent stopped', () => {
  const { c, loadSnapshot } = transcriptModel();
  loadSnapshot({ messages: turn, state: { isStreaming: false } });
  assert.deepEqual(statuses(c), [['ok', 'done'], ['bad', 'failed'], ['open', 'failed']]);
});

test('a new snapshot keeps each still-asked question\u2019s answer state and draft', () => {
  const { c, loadSnapshot } = transcriptModel();
  const ask = (id) => ({ id, method: 'input', title: `Q ${id}` });
  loadSnapshot({ messages: [], questions: [ask('a'), ask('b'), ask('c')] });
  Object.assign(c.questions.get('a'), { done: true });
  Object.assign(c.questions.get('b'), { busy: true, draft: 'half typed' });
  loadSnapshot({ messages: [], questions: [ask('a'), ask('b')] });
  assert.deepEqual([...c.questions.keys()], ['a', 'b']);
  assert.equal(c.questions.get('a').done, true);
  assert.equal(c.questions.get('b').busy, true);
  assert.equal(c.questions.get('b').draft, 'half typed');
});

test('parentPath and joinPath handle POSIX and Windows paths', () => {
  assert.equal(parentPath('/'), null);
  assert.equal(parentPath(''), null);
  assert.equal(parentPath('/home'), '/');
  assert.equal(parentPath('/home/me/'), '/home');
  assert.equal(parentPath('C:\\'), null);
  assert.equal(parentPath('C:/'), null);
  assert.equal(parentPath('C:\\Users'), 'C:\\');
  assert.equal(parentPath('C:\\Users\\me'), 'C:\\Users');
  assert.equal(parentPath('C:/Users/me'), 'C:/Users');
  assert.equal(joinPath('/', 'home'), '/home');
  assert.equal(joinPath('/home', 'me'), '/home/me');
  assert.equal(joinPath('C:\\', 'Users'), 'C:\\Users');
  assert.equal(joinPath('C:\\Users', 'me'), 'C:\\Users\\me');
});

test('a malformed hash routes to the inbox and an invalid time reads as unknown', () => {
  assert.deepEqual(routeParts('#/s/%E0%A4%A/x'), []);
  assert.deepEqual(routeParts('#/s/m%201/s1'), ['s', 'm 1', 's1']);
  assert.equal(ago(Number.NaN), 'unknown time');
  assert.equal(ago(1e20), 'unknown time');
  assert.equal(ago('soon'), 'unknown time');
});

test('groupOf maps states to inbox groups, unknown ones to done', () => {
  assert.deepEqual(['waiting', 'error', 'working', 'idle', 'odd'].map(groupOf), ['need', 'error', 'working', 'open', 'open']);
});

// The declarations of the stylesheet's rule for exactly `selector`.
const css = readFileSync(new URL('../app.css', import.meta.url), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '');
const rule = (selector) => {
  const found = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].find(([, sel]) => sel.split(',').map((s) => s.trim()).includes(selector));
  return found ? found[2].replace(/\s+/g, ' ') : '';
};

test('only the lists scroll: the page stays put and the keyboard resizes the layout', () => {
  const html = readFileSync(new URL('../index.html', import.meta.url), 'utf8');
  assert.match(html, /name="viewport" content="[^"]*interactive-widget=resizes-content/);
  for (const page of ['html', 'body']) {
    assert.match(rule(page), /overflow: hidden/, page);
    assert.match(rule(page), /overscroll-behavior: none/, page);
  }
  for (const list of ['.scroll', '.tx', '.asks']) {
    assert.match(rule(list), /overflow-y: auto/, list);
    assert.match(rule(list), /overscroll-behavior: contain/, list);
  }
});

test('toolLine gives each tool call one short line: name, subject and result', () => {
  const lines = (n) => Array.from({ length: n }, (_, i) => `line ${i}`).join('\n');
  assert.deepEqual(
    toolLine({ kind: 'tool', name: 'write', status: 'done', output: 'ok', args: { path: '/Users/me/work/odd/tasks/path-consent-reads-and-children.md', content: lines(24) } }),
    { name: 'Write', subject: 'path-consent-reads-and-children.md', result: { text: 'Wrote 24 lines' } },
  );
  assert.deepEqual(
    toolLine({ kind: 'tool', name: 'read', status: 'done', output: 'a\nb', args: { path: 'C:\\src\\main.rs' } }),
    { name: 'Read', subject: 'main.rs', result: { text: 'Read 2 lines' } },
  );
  assert.deepEqual(
    toolLine({ kind: 'tool', name: 'bash', status: 'failed', output: 'boom\nexited with code 1', args: { command: '  cargo test -p gentle-shell-server\n&& echo done' } }),
    { name: 'Bash', subject: 'cargo test -p gentle-shell-server', result: { text: 'Exit code 1', tone: 'bad' } },
  );
  const prompt = 'Spec: odd/tasks/remote-server-stack-help.md, T39\nRead the document until `## Log`';
  const started = 'Started gentle-ai-worker in the background as task t_1.\nUse subagent_wait.';
  assert.deepEqual(
    toolLine({ kind: 'tool', name: 'subagent_run', status: 'done', output: started, args: { agent: 'gentle-ai-worker', label: 'Phone tool rows', prompt } }),
    { name: 'Subagent run', subject: 'Phone tool rows', result: { text: 'Started gentle-ai-worker in the background as task t_1.' } },
  );
  assert.deepEqual(
    toolLine({ kind: 'tool', name: 'subagent_run', status: 'running', output: '', args: { agent: 'gentle-ai-worker', prompt } }).subject,
    'Spec: odd/tasks/remote-server-stack-help.md, T39',
  );
  assert.deepEqual(toolLine({ kind: 'tool', name: 'todo', status: 'running', args: { action: 'write' } }).result, { text: 'Running…' });
});

// Just enough of a DOM for renderItem: elements, text, attributes and clicks.
class FakeNode {
  get textContent() { return this.data ?? this.childNodes.map((n) => n.textContent).join(''); }
}
class FakeText extends FakeNode {
  constructor(data) { super(); this.data = data; }
}
class FakeElement extends FakeNode {
  constructor(tag) { super(); Object.assign(this, { tagName: tag.toUpperCase(), attrs: new Map(), childNodes: [], listeners: {}, className: '' }); }
  setAttribute(name, value) { this.attrs.set(name, String(value)); }
  getAttribute(name) { return this.attrs.has(name) ? this.attrs.get(name) : null; }
  removeAttribute(name) { this.attrs.delete(name); }
  hasAttribute(name) { return this.attrs.has(name); }
  get hidden() { return this.attrs.has('hidden'); }
  set hidden(on) { if (on) this.attrs.set('hidden', ''); else this.attrs.delete('hidden'); }
  addEventListener(type, fn) { (this.listeners[type] ||= []).push(fn); }
  fire(type) { return Promise.all((this.listeners[type] || []).map((fn) => fn({ type, currentTarget: this, preventDefault() {} }))); }
  click() { return this.fire('click'); }
  focus() { document.activeElement = this; }
  set textContent(value) { this.replaceChildren(value); }
  get textContent() { return super.textContent; }
  append(...nodes) { this.childNodes.push(...nodes.map((n) => (n instanceof FakeNode ? n : new FakeText(String(n))))); }
  replaceChildren(...nodes) { this.childNodes = []; this.append(...nodes); }
}
const all = (el) => [el, ...(el.childNodes || []).flatMap(all)];
const byTag = (el, tag) => all(el).filter((n) => n.tagName === tag);
const fakeDom = () => {
  globalThis.Node = FakeNode;
  globalThis.document = { createElement: (t) => new FakeElement(t), createElementNS: (_, t) => new FakeElement(t) };
};

test('a tool call renders collapsed as one button, and a tap expands it until tapped again', (t) => {
  fakeDom();
  t.after(() => { delete globalThis.document; delete globalThis.Node; });
  const expanded = new Set();
  const item = { kind: 'tool', id: 'w1', name: 'write', status: 'running', output: '', args: { path: '/a/b/notes.md', content: 'one\ntwo' } };
  const row = renderItem(item, expanded);
  const [button] = byTag(row, 'BUTTON');
  assert.ok(button, 'the line is a button');
  assert.equal(button.getAttribute('type'), 'button');
  assert.equal(button.getAttribute('aria-expanded'), 'false');
  assert.match(button.textContent, /Write.*notes\.md.*Running…/);
  const region = all(row).find((n) => n.getAttribute?.('id') === button.getAttribute('aria-controls'));
  assert.ok(region, 'aria-controls names the detail region');
  assert.equal(byTag(row, 'PRE').length, 0, 'collapsed: no arguments or output shown');

  button.click();
  assert.equal(button.getAttribute('aria-expanded'), 'true');
  assert.ok(expanded.has('w1'));
  assert.match(byTag(row, 'PRE').map((p) => p.textContent).join('\n'), /\/a\/b\/notes\.md/);

  // A stream update re-renders the call: it stays open and shows the new output.
  Object.assign(item, { status: 'done', output: 'wrote it\nall' });
  const again = renderItem(item, expanded);
  const [button2] = byTag(again, 'BUTTON');
  assert.equal(button2.getAttribute('aria-expanded'), 'true');
  assert.match(button2.textContent, /Wrote 2 lines/);
  assert.match(byTag(again, 'PRE').map((p) => p.textContent).join('\n'), /wrote it\nall/);

  button2.click();
  assert.equal(button2.getAttribute('aria-expanded'), 'false');
  assert.equal(expanded.has('w1'), false);
  assert.equal(byTag(again, 'PRE').length, 0);
});

test('an expanded tool shows its output in its own contained scroll', () => {
  assert.match(rule('.tool-detail'), /max-height:/);
  assert.match(rule('.tool-detail'), /overflow-y: auto/);
  assert.match(rule('.tool-detail'), /overscroll-behavior: contain/);
  assert.match(rule('.tool-line'), /font: [^;]*var\(--ui\)/);
  assert.match(rule('.tool-line'), /text-overflow: ellipsis|overflow: hidden/);
});

test('the Profiles sheet names the machine whose profiles it shows when it is not the host', () => {
  const there = profilesOf({ id: 'ssh://me@bee', name: 'bee', host: false });
  assert.equal(there.title, 'Profiles on bee');
  assert.equal(there.using('openai'), 'Using \u201copenai\u201d in this session on bee.');
  assert.equal(there.failed('the session did not answer the request'), 'bee can\u2019t show its profiles here: the session did not answer the request');
  assert.match(there.empty, /No profiles on bee yet/);
  const here = profilesOf({ id: 'this', name: 'mac', host: true });
  assert.equal(here.title, 'Profiles');
  assert.equal(here.using('openai'), 'Using \u201copenai\u201d in this session.');
  assert.equal(here.failed('nope'), 'nope');
  assert.equal(profilesOf(null).title, 'Profiles');
});

const botCatalog = JSON.parse(readFileSync(new URL('../../../core/locales/en.json', import.meta.url), 'utf8'));
const thisBot = '0000000000000001';
const thatBot = '0000000000000002';
const machinesForBots = [
  { id: 'one', name: 'One', status: 'connected' },
  { id: 'ssh://two', name: 'Two', status: 'connected' },
  { id: 'off', name: 'Off', status: 'unreachable' },
  { id: 'legacy', name: 'Legacy', status: 'connected' },
];
const answer = (data, status = 200) => ({ ok: status === 200, status, json: async () => data });
const pickOption = (select, value) => { select.value = value; return select.fire('change'); };
const submitForm = (form, input, text) => {
  input.value = text;
  return input.fire('input').then(() => form.fire('submit'));
};

function openBots(t, fetch) {
  fakeDom();
  t.mock.method(globalThis, 'fetch', fetch);
  t.after(() => { delete globalThis.document; delete globalThis.Node; });
  function mount() {
    const root = new FakeElement('div');
    const view = app.botsScreen(root, botCatalog);
    view.machines(machinesForBots);
    return { root, selects: byTag(root, 'SELECT'), machines: view.machines, reopen() { view.leave(); return mount(); } };
  }
  return mount();
}

test('private bots and history follow the selected machine, ignoring a late history reply', async (t) => {
  let resolveHistory;
  const { root, selects: [machine, bot] } = openBots(t, async (path) => {
    if (path === 'api/bots?machine=one') return answer({ machine: 'one', bots: [{ id: thisBot, name: 'Notes' }, { id: 'private', name: 'Only One' }] });
    if (path === `api/bot-assignments?machine=one&botId=${thisBot}`) return new Promise((resolve) => { resolveHistory = resolve; });
    if (path === 'api/bots?machine=ssh%3A%2F%2Ftwo') return answer({ machine: 'ssh://two', bots: [{ id: thatBot, name: 'Notes' }] });
    if (path === `api/bot-assignments?machine=ssh%3A%2F%2Ftwo&botId=${thatBot}`) return answer({ machine: 'ssh://two', botId: thatBot, assignments: [] });
    if (path === 'api/bots?machine=legacy') return answer({ error: 'private bots are not available on this connection' }, 501);
    assert.fail(`unexpected request: ${path}`);
  });
  await pickOption(machine, 'one');
  assert.match(root.textContent, /Only One/);
  const historyOne = pickOption(bot, thisBot);
  assert.match(root.textContent, /Loading assignment history/);
  const switchMachine = pickOption(machine, 'ssh://two');
  assert.doesNotMatch(root.textContent, /Only One/);
  await switchMachine;
  await pickOption(bot, thatBot);
  assert.match(root.textContent, /No assignments yet/);
  resolveHistory(answer({ machine: 'one', botId: thisBot, assignments: [{
    id: '000000000000000a', botId: thisBot, submissionId: 'original', text: 'Private to One', state: 'queued',
  }] }));
  await historyOne;
  assert.doesNotMatch(root.textContent, /Private to One/);
  await pickOption(machine, 'off');
  assert.match(root.textContent, /This machine is not reachable/);
  assert.equal(byTag(root, 'TEXTAREA')[0].disabled, true);
  await pickOption(machine, 'legacy');
  assert.match(root.textContent, /Private bots are not available on this connection/);
  assert.equal(bot.disabled, true);
});

test('bot intake shows a refusal or unconfirmed status, reuses only the ambiguous submission, and shows server history as queued', async (t) => {
  // A non-loopback HTTP origin has getRandomValues, but not randomUUID.
  const httpCrypto = { getRandomValues: crypto.getRandomValues.bind(crypto) };
  t.mock.getter(globalThis, 'crypto', () => httpCrypto);
  const sent = [];
  const records = [];
  const { root, selects: [machine, bot] } = openBots(t, async (path, request) => {
    if (path === 'api/bots?machine=one') return answer({ machine: 'one', bots: [{ id: thisBot, name: 'Notes' }] });
    if (path === `api/bot-assignments?machine=one&botId=${thisBot}`) return answer({ machine: 'one', botId: thisBot, assignments: records });
    if (path === 'api/bots?machine=ssh%3A%2F%2Ftwo') return answer({ machine: 'ssh://two', bots: [] });
    assert.equal(path, 'api/bot-assignments');
    assert.equal(request.method, 'POST');
    const body = JSON.parse(request.body);
    assert.deepEqual(body, { machine: 'one', botId: thisBot, submissionId: body.submissionId, text: 'Review notes.' });
    assert.ok(body.submissionId);
    sent.push(body);
    if (sent.length === 1) return answer({ error: 'could not save private bot assignment' });
    if (sent.length === 2) throw new Error('dropped connection');
    if (sent.length === 4) return answer({ machine: 'ssh://two', assignment: records[0] });
    const assignment = { id: sent.length === 3 ? '000000000000000a' : '000000000000000b', botId: thisBot, submissionId: body.submissionId, text: body.text, state: 'queued' };
    records.push(assignment);
    if (sent.length === 5) throw new Error('answer lost after save');
    return answer({ machine: 'one', assignment });
  });
  await pickOption(machine, 'one');
  await pickOption(bot, thisBot);
  const [form] = byTag(root, 'FORM');
  const [input] = byTag(root, 'TEXTAREA');
  await submitForm(form, input, 'Review notes.');
  assert.match(root.textContent, /The server refused the assignment/);
  assert.doesNotMatch(root.textContent, /Recorded/);
  assert.equal(input.value, 'Review notes.');
  await form.fire('submit');
  assert.match(root.textContent, /The server didn’t confirm the assignment/);
  assert.doesNotMatch(root.textContent, /Recorded/);
  assert.equal(input.readOnly, true);
  await pickOption(machine, 'ssh://two');
  assert.equal(input.value, '');
  assert.doesNotMatch(root.textContent, /didn’t confirm the assignment/);
  await pickOption(machine, 'one');
  await pickOption(bot, thisBot);
  assert.equal(input.value, 'Review notes.');
  assert.match(root.textContent, /The server didn’t confirm the assignment/);
  await form.fire('submit');
  assert.equal(sent[1].submissionId, sent[2].submissionId);
  assert.match(root.textContent, /Recorded.*Review notes\./s);
  assert.equal(input.value, '');
  await submitForm(form, input, 'Review notes.');
  assert.match(root.textContent, /The server didn’t confirm the assignment/);
  assert.notEqual(sent[2].submissionId, sent[3].submissionId);
  await byTag(root, 'BUTTON').find((b) => b.textContent === 'Start a new assignment').click();
  assert.equal(input.readOnly, false);
  await submitForm(form, input, 'Review notes.');
  assert.notEqual(sent[3].submissionId, sent[4].submissionId);
  assert.match(root.textContent, /The server didn’t confirm the assignment/);
  assert.equal((root.textContent.match(/Review notes\./g) || []).length, 1);
  await byTag(root, 'BUTTON').find((b) => b.textContent === 'Refresh history').click();
  assert.match(root.textContent, /Assignment queued\. It hasn’t started\./);
  assert.equal((root.textContent.match(/Review notes\./g) || []).length, 2);
  assert.equal(input.readOnly, false);
  assert.equal(input.value, '');
});

test('reopening a bot during submission restores refresh and retry only for that machine', async (t) => {
  const sent = [];
  let rejectPost;
  let historyReads = 0;
  const first = openBots(t, async (path, request) => {
    if (path === 'api/bot-assignments') {
      assert.equal(request.method, 'POST');
      sent.push(JSON.parse(request.body));
      return new Promise((_, reject) => { rejectPost = reject; });
    }
    const url = new URL(path, 'https://phone.invalid/');
    const machine = url.searchParams.get('machine');
    if (url.pathname === '/api/bots') return answer({ machine, bots: [{ id: thatBot, name: 'Notes' }] });
    assert.equal(url.pathname, '/api/bot-assignments');
    assert.equal(url.searchParams.get('botId'), thatBot);
    historyReads++;
    return answer({ machine, botId: thatBot, assignments: [] });
  });
  const selectBot = async ({ root, selects: [machine, bot] }, id) => {
    await pickOption(machine, id);
    await pickOption(bot, thatBot);
    return {
      form: byTag(root, 'FORM')[0],
      input: byTag(root, 'TEXTAREA')[0],
      submit: byTag(root, 'BUTTON').find((button) => button.getAttribute('type') === 'submit'),
      refresh: byTag(root, 'BUTTON').find((button) => button.textContent === 'Refresh history'),
    };
  };
  const original = await selectBot(first, 'one');
  original.input.value = 'Only for One';
  await original.input.fire('input');
  const beforeLeaving = original.form.fire('submit');
  assert.equal(sent.length, 1);
  assert.ok(sent[0].submissionId);
  assert.deepEqual(sent[0], { machine: 'one', botId: thatBot, submissionId: sent[0].submissionId, text: 'Only for One' });
  const reopened = first.reopen();
  const same = await selectBot(reopened, 'one');
  assert.equal(same.submit.textContent, 'Submitting…');
  assert.equal(same.refresh.disabled, true);

  rejectPost(new Error('answer was lost'));
  await beforeLeaving;
  assert.equal(original.submit.textContent, 'Submitting…', 'the abandoned screen was not updated');
  assert.match(reopened.root.textContent, /The server didn’t confirm the assignment/);
  assert.doesNotMatch(reopened.root.textContent, /Recorded/);
  assert.equal(same.input.value, 'Only for One');
  assert.equal(same.submit.textContent, 'Retry same submission');
  assert.equal(same.submit.disabled, false);
  assert.equal(same.refresh.disabled, false);
  assert.equal(sent.length, 1, 'settling does not resend');
  const beforeRefresh = historyReads;
  await same.refresh.click();
  assert.equal(historyReads, beforeRefresh + 1);
  assert.equal(sent.length, 1, 'refresh does not submit');
  const retry = same.form.fire('submit');
  assert.deepEqual(sent, [sent[0], sent[0]], 'only the explicit retry uses the same identity and text');

  const otherMachine = reopened.reopen();
  const other = await selectBot(otherMachine, 'ssh://two');
  other.input.value = 'Only for Two';
  await other.input.fire('input');
  rejectPost(new Error('retry answer was lost'));
  await retry;
  assert.doesNotMatch(otherMachine.root.textContent, /didn’t confirm|Recorded/);
  assert.equal(other.input.value, 'Only for Two');
  assert.equal(other.submit.textContent, 'Queue assignment');
  assert.equal(other.submit.disabled, false);
  assert.equal(other.refresh.disabled, false);
  assert.equal(sent.length, 2);
});

const firstAssignment = '000000000000000a';
const secondAssignment = '000000000000000b';
const replyButton = (root, label) => byTag(root, 'BUTTON').find((b) => b.textContent === label);
const selectReplyBot = async ({ selects: [machine, bot] }, id, botId) => {
  await pickOption(machine, id);
  await pickOption(bot, botId);
};

function replyFixture(path) {
  const url = new URL(path, 'https://phone.invalid/');
  const machine = url.searchParams.get('machine');
  const botId = url.searchParams.get('botId');
  if (url.pathname === '/api/bots') return answer({ machine, bots: [thisBot, thatBot].map((id) => ({ id, name: id })) });
  if (url.pathname === '/api/bot-assignments') return answer({ machine, botId, assignments: [firstAssignment, secondAssignment].map((id, i) => ({
    id, botId, submissionId: `work-${i}`, text: `Original ${i + 1}`, state: 'queued',
  })) });
}

test('a phone reply continues only the selected assignment and retries a lost confirmation without duplicating it', async (t) => {
  // Non-loopback HTTP does not expose randomUUID.
  const httpCrypto = { getRandomValues: crypto.getRandomValues.bind(crypto) };
  t.mock.getter(globalThis, 'crypto', () => httpCrypto);
  const sent = [], saved = [];
  let loseAnswer;
  const first = openBots(t, async (path, request) => {
    const fixture = replyFixture(path);
    if (fixture) return fixture;
    if (request.method === 'POST') {
      assert.equal(path, 'api/bot-assignment-replies');
      const { machine, ...reply } = JSON.parse(request.body);
      assert.equal(machine, 'one');
      assert.deepEqual(reply, { botId: thisBot, assignmentId: firstAssignment, replyId: reply.replyId, text: '  Private follow-up.\n' });
      assert.ok(reply.replyId);
      sent.push(reply);
      if (sent.length === 1) {
        return new Promise((_, reject) => {
          loseAnswer = () => {
            saved.push(reply);
            reject(new Error('answer was lost after save'));
          };
        });
      }
      assert.deepEqual(reply, saved[0]);
      return answer({ machine, reply: saved[0] });
    }
    const url = new URL(path, 'https://phone.invalid/');
    assert.equal(url.pathname, '/api/bot-assignment-replies');
    const { machine, botId, assignmentId } = Object.fromEntries(url.searchParams);
    const selected = machine === 'one' && botId === thisBot && assignmentId === firstAssignment;
    return answer({ machine, botId, assignmentId, replies: selected ? [
      { botId, assignmentId, replyId: 'earlier', text: 'Earlier reply.' }, ...saved,
    ] : [] });
  });
  await selectReplyBot(first, 'one', thisBot);
  assert.equal(byTag(first.root, 'FORM').length, 1, 'new assignment is still its own form');
  assert.doesNotMatch(first.root.textContent, /Earlier reply\./, 'select an assignment before reading replies');
  await replyButton(first.root, 'Reply').click();
  assert.match(first.root.textContent, /Original 1.*Queued.*Earlier reply\./s);
  const [, form] = byTag(first.root, 'FORM');
  const [, input] = byTag(first.root, 'TEXTAREA');
  await input.focus();
  input.value = '  Private follow-up.\n';
  await input.fire('input');
  assert.doesNotMatch(first.root.textContent, /Private follow-up/);
  const inFlight = form.fire('submit');
  assert.equal(sent.length, 1);
  const reopened = first.reopen();
  await selectReplyBot(reopened, 'one', thisBot);
  await replyButton(reopened.root, 'Reply').click();
  assert.equal(replyButton(reopened.root, 'Submitting…').disabled, true);

  const [, second] = byTag(reopened.root, 'BUTTON').filter((b) => b.textContent === 'Reply');
  await second.click();
  assert.equal(byTag(reopened.root, 'TEXTAREA')[1].value, '');
  assert.doesNotMatch(reopened.root.textContent, /Earlier reply\.|Private follow-up|didn’t confirm the reply/);
  for (const [machine, botId] of [['one', thatBot], ['ssh://two', thisBot]]) {
    await selectReplyBot(reopened, machine, botId);
    await replyButton(reopened.root, 'Reply').click();
    assert.equal(byTag(reopened.root, 'TEXTAREA')[1].value, '');
    assert.doesNotMatch(reopened.root.textContent, /Earlier reply\.|Private follow-up|didn’t confirm the reply/);
  }
  await selectReplyBot(reopened, 'one', thisBot);
  await replyButton(reopened.root, 'Reply').click();
  assert.equal(sent.length, 1, 'navigation never resends');
  loseAnswer();
  await inFlight;
  assert.match(reopened.root.textContent, /The server didn’t confirm the reply/);
  assert.doesNotMatch(reopened.root.textContent, /Private follow-up/);
  assert.equal(byTag(reopened.root, 'TEXTAREA')[1].value, sent[0].text);
  assert.equal(byTag(reopened.root, 'TEXTAREA')[1].readOnly, true);
  assert.equal(replyButton(reopened.root, 'Retry same submission').disabled, false);
  await byTag(reopened.root, 'FORM')[1].fire('submit');
  assert.deepEqual(sent, [saved[0], saved[0]]);
  assert.match(reopened.root.textContent, /Earlier reply\..*Private follow-up.*Reply queued\./s);
  assert.equal(reopened.root.textContent.match(/Private follow-up/g).length, 1);
  assert.equal(byTag(reopened.root, 'TEXTAREA')[1].value, '');
  assert.match(reopened.root.textContent, /Original 1.*Original 2/s);
});

test('a phone reply waits for a supported, scoped history and ignores a late reply list', async (t) => {
  let late;
  const view = openBots(t, async (path, request) => {
    const fixture = replyFixture(path);
    if (fixture) return fixture;
    assert.notEqual(request.method, 'POST', 'unsupported or loading history must not send');
    const url = new URL(path, 'https://phone.invalid/');
    assert.equal(url.pathname, '/api/bot-assignment-replies');
    const { machine, botId, assignmentId } = Object.fromEntries(url.searchParams);
    if (assignmentId === firstAssignment) return new Promise((resolve) => { late = resolve; });
    return answer({ error: 'private bot replies are not available on this connection' }, 501);
  });
  await selectReplyBot(view, 'one', thisBot);
  const [first, second] = byTag(view.root, 'BUTTON').filter((b) => b.textContent === 'Reply');
  assert.ok(first && second, 'each stored assignment can be explicitly selected');
  const opening = first.click();
  const [, loadingForm] = byTag(view.root, 'FORM');
  assert.equal(replyButton(view.root, 'Queue reply').disabled, true);
  await loadingForm.fire('submit');
  await second.click();
  assert.match(view.root.textContent, /Replies are not available on this connection/);
  assert.equal(replyButton(view.root, 'Queue reply').disabled, true);
  await byTag(view.root, 'FORM')[1].fire('submit');
  late(answer({ machine: 'one', botId: thisBot, assignmentId: firstAssignment, replies: [
    { botId: thisBot, assignmentId: firstAssignment, replyId: 'one-only', text: 'Late private reply.' },
  ] }));
  await opening;
  assert.doesNotMatch(view.root.textContent, /Late private reply\./);
  assert.match(view.root.textContent, /Replies are not available on this connection/);
  assert.equal(byTag(view.root, 'TEXTAREA')[0].disabled, false, 'new assignment still works');
});

const runPath = 'api/bot-assignment-run';
const runSession = '0000000000000010';
const runTarget = { machine: 'ssh://two', botId: thisBot, assignmentId: firstAssignment };
const runButton = (view, label) => replyButton(view.root, label);
const sessionLink = (view) => byTag(view.root, 'A').find((a) => a.textContent === 'Open session');
const runStatus = (target, state = 'queued', sessionId = null, sessionAvailable = false) =>
  ({ ...target, state, sessionId, sessionAvailable });

test('phone bot run waits for an explicit start and links to the existing session without claiming completion', async (t) => {
  const calls = [];
  let phase = 'queued';
  const view = openBots(t, (path, request) => {
    const fixture = replyFixture(path);
    if (fixture) return fixture;
    calls.push([path, request.method, request.body]);
    if (request.method === 'POST') {
      assert.equal(path, runPath);
      assert.deepEqual(JSON.parse(request.body), runTarget);
      phase = 'delivered';
    } else assert.equal(path, `${runPath}?${new URLSearchParams(runTarget)}`);
    if (phase === 'delivered') return answer(runStatus(runTarget, phase, runSession, true));
    if (phase === 'ended') return answer({ ...runStatus(runTarget, 'delivered', runSession), unavailableReason: 'Saved conversation could not be resumed' });
    return answer(runStatus(runTarget));
  });
  await selectReplyBot(view, runTarget.machine, runTarget.botId);
  assert.deepEqual(calls, [], 'loading the bot does not start assignments');
  assert.ok(runButton(view, 'Run status'), 'each assignment has a run status action');
  await runButton(view, 'Run status').click();
  assert.match(view.root.textContent, /Queued; not started/);
  assert.equal(sessionLink(view), undefined);
  assert.equal(calls.length, 1, 'opening status only reads');
  await runButton(view, 'Start assignment').click();
  assert.equal(calls.filter(([, method]) => method === 'POST').length, 1);
  assert.match(view.root.textContent, /Assignment text acknowledged.*doesn’t confirm completion/s);
  assert.equal(sessionLink(view)?.getAttribute('href'), '#/s/ssh%3A%2F%2Ftwo/0000000000000010');
  assert.deepEqual(routeParts(sessionLink(view).getAttribute('href')), ['s', runTarget.machine, runSession]);
  assert.equal(runButton(view, 'Start assignment'), undefined);
  phase = 'ended';
  await runButton(view, 'Refresh run status').click();
  assert.equal(sessionLink(view), undefined);
  assert.match(view.root.textContent, /Session unavailable.*Saved conversation could not be resumed/s);
  view.machines(machinesForBots.map((machine) => machine.id === runTarget.machine ? { ...machine, status: 'unreachable' } : machine));
  view.machines(machinesForBots);
  await selectReplyBot(view, runTarget.machine, runTarget.botId);
  assert.equal(calls.filter(([, method]) => method === 'POST').length, 1, 'reconnection never starts again');
});

test('phone bot run scopes late answers and keeps unsupported and uncertain starts from submitting again', async (t) => {
  let lateStart, lateRead;
  const starts = [];
  let phase = 'queued';
  const view = openBots(t, (path, request) => {
    const fixture = replyFixture(path);
    if (fixture) return fixture;
    if (request.method === 'POST') {
      assert.equal(path, runPath);
      const target = JSON.parse(request.body);
      starts.push(target);
      assert.deepEqual(target, runTarget);
      if (phase === 'queued') return new Promise((resolve) => { lateStart = resolve; });
      if (phase === 'fails') return Promise.reject(new Error('lost response'));
      assert.fail('must not resubmit');
    }
    const url = new URL(path, 'https://phone.invalid/');
    assert.equal(url.pathname, `/${runPath}`);
    const target = Object.fromEntries(url.searchParams);
    if (target.machine === 'one') return answer({ error: 'unsupported' }, 501);
    if (target.botId === thatBot) return new Promise((resolve) => { lateRead = resolve; });
    if (phase === 'notDelivered') return answer({ ...runStatus(target, phase), reason: 'Missing prepared profile' });
    if (phase === 'unconfirmed') return answer(runStatus(target, phase, runSession, true));
    if (phase === 'mismatch') return answer(runStatus({ ...target, botId: thatBot }, 'delivered', runSession, true));
    return answer(runStatus(target));
  });
  await selectReplyBot(view, runTarget.machine, thisBot);
  assert.ok(runButton(view, 'Run status'), 'the selected assignment can read status');
  await runButton(view, 'Run status').click();
  const starting = runButton(view, 'Start assignment').click();
  assert.equal(runButton(view, 'Refresh run status').disabled, true);
  await selectReplyBot(view, runTarget.machine, thatBot);
  const reading = runButton(view, 'Run status').click();
  await selectReplyBot(view, 'one', thisBot);
  await runButton(view, 'Run status').click();
  lateStart(answer(runStatus(runTarget, 'delivered', runSession, true)));
  lateRead(answer(runStatus({ ...runTarget, botId: thatBot }, 'delivered', runSession, true)));
  await Promise.all([reading, starting]);
  assert.match(view.root.textContent, /Assignment runs are not available on this connection/);
  assert.doesNotMatch(view.root.textContent, /Assignment text acknowledged/);
  assert.equal(sessionLink(view), undefined);
  assert.equal(runButton(view, 'Start assignment'), undefined);
  assert.deepEqual(starts, [runTarget]);

  await selectReplyBot(view, runTarget.machine, thisBot);
  await runButton(view, 'Run status').click();
  phase = 'fails';
  await runButton(view, 'Start assignment').click();
  assert.match(view.root.textContent, /Couldn’t confirm the start.*Refresh the run status/s);
  assert.equal(runButton(view, 'Start assignment'), undefined);
  phase = 'notDelivered';
  await runButton(view, 'Refresh run status').click();
  assert.match(view.root.textContent, /Assignment text was not sent.*Missing prepared profile/s);
  assert.ok(runButton(view, 'Start assignment'), 'a known failure without reservation may be retried explicitly');
  phase = 'unconfirmed';
  await runButton(view, 'Refresh run status').click();
  assert.match(view.root.textContent, /Assignment text may have reached the session/);
  assert.ok(sessionLink(view), 'availability is independent of delivery');
  assert.equal(runButton(view, 'Start assignment'), undefined);
  phase = 'mismatch';
  await runButton(view, 'Refresh run status').click();
  assert.match(view.root.textContent, /Couldn’t load the run status/);
  assert.equal(sessionLink(view), undefined);
  assert.equal(runButton(view, 'Start assignment'), undefined);
  assert.deepEqual(starts, [runTarget, runTarget]);
});

test('phone bot history shows each assignment’s state at a glance and opens an available session directly', async (t) => {
  const session = (n) => `00000000000000${n}0`;
  const rows = [
    ['Queued', { state: 'queued', sessionId: null, sessionAvailable: false }],
    ['Working', { state: 'delivered', sessionId: session(1), sessionAvailable: true, activity: 'working' }],
    ['Needs you', { state: 'delivered', sessionId: session(2), sessionAvailable: true, activity: 'waiting' }],
    ['Idle', { state: 'delivered', sessionId: session(3), sessionAvailable: true, activity: 'idle' }],
    ['Not delivered', { state: 'notDelivered', sessionId: null, sessionAvailable: false, reason: 'the bot workspace is unavailable' }],
    ['Unconfirmed', { state: 'unconfirmed', sessionId: session(4), sessionAvailable: false }],
    ['Session unavailable', { state: 'delivered', sessionId: session(5), sessionAvailable: false, unavailableReason: 'Saved conversation could not be resumed' }],
    ['Recorded', { state: 'delivered', sessionId: 'not-an-id', sessionAvailable: true, activity: 'idle' }],
    ['Recorded', undefined],
  ];
  const ids = rows.map((_, i) => `00000000000000a${i}`);
  const runs = Object.fromEntries(rows.flatMap(([, run], i) => run ? [[ids[i], run]] : []));
  const calls = [];
  let late;
  const view = openBots(t, (path, request) => {
    calls.push([path, request?.method]);
    const url = new URL(path, 'https://phone.invalid/');
    const { machine, botId } = Object.fromEntries(url.searchParams);
    if (url.pathname === '/api/bots') return answer({ machine, bots: [thisBot, thatBot].map((id) => ({ id, name: id })) });
    assert.equal(url.pathname, '/api/bot-assignments');
    if (botId === thatBot) return new Promise((resolve) => { late = resolve; });
    return answer({ machine, botId, runs, assignments: ids.map((id, i) => ({
      id, botId, submissionId: `work-${i}`, text: `Work ${i}`, state: 'queued',
    })) });
  });
  const [machine, bot] = view.selects;
  await pickOption(machine, 'ssh://two');
  const switched = pickOption(bot, thatBot);
  await pickOption(bot, thisBot);
  late(answer({ machine: 'ssh://two', botId: thatBot, runs: { [ids[0]]: rows[1][1] }, assignments: [
    { id: ids[0], botId: thatBot, submissionId: 'late', text: 'Late work', state: 'queued' },
  ] }));
  await switched;
  assert.doesNotMatch(view.root.textContent, /Late work/);
  const cards = all(view.root).filter((node) => node.className === 'kb-card');
  assert.deepEqual(cards.map((card) => all(card).find((node) => node.className === 'chip').textContent), rows.map(([label]) => label));
  assert.match(cards[4].textContent, /the bot workspace is unavailable/);
  assert.match(cards[6].textContent, /Saved conversation could not be resumed/);
  const links = cards.map((card) => byTag(card, 'A').find((a) => a.textContent === 'Open session')?.getAttribute('href'));
  assert.deepEqual(links, [undefined, ...[1, 2, 3].map((n) => `#/s/ssh%3A%2F%2Ftwo/${session(n)}`), undefined, undefined, undefined, undefined, undefined]);
  assert.ok(cards.every((card) => byTag(card, 'BUTTON').some((b) => b.textContent === 'Run status')), 'the status control stays on every row');
  assert.doesNotMatch(view.root.textContent, /Completed/);
  assert.ok(calls.every(([path, method]) => method !== 'POST' && !path.startsWith(runPath)), 'listing reads only the history');
});

// The Bots tab: every connected machine's bots with their latest assignment.
const settle = () => new Promise((resolve) => setImmediate(resolve));
const assignment = (botId, n) => ({ id: `00000000000000c${n}`, botId, submissionId: `w${n}`, text: `Work ${n}`, state: 'queued' });
function openOverview(t, fetch) {
  fakeDom();
  const calls = [];
  t.mock.method(globalThis, 'fetch', (path, request) => {
    calls.push([path, request?.method]);
    return fetch(path, request);
  });
  t.after(() => { delete globalThis.document; delete globalThis.Node; });
  const root = new FakeElement('div');
  return { root, calls, view: app.botsOverview(root, botCatalog) };
}
const overviewRows = (root) => byTag(root, 'A').filter((a) => a.className === 'opt').map((a) => [a.getAttribute('href'), [
  ...all(a).find((n) => n.className === 'ol').childNodes.map((n) => n.textContent),
  all(a).find((n) => n.className === 'chip').textContent,
]]);

test('a Bots tab right after Inbox lists every connected machine’s bots with their latest state, only reading', async (t) => {
  fakeDom();
  t.after(() => { delete globalThis.document; delete globalThis.Node; });
  const tabs = app.sectionLinks(botCatalog);
  assert.deepEqual(tabs.map((a) => a.getAttribute('href')), ['#/all-bots', '#/machines', '#/stats', '#/settings']);
  assert.equal(tabs[0].getAttribute('aria-label'), 'Bots');
  assert.equal(tabs[0].className, 'iconbtn');

  const { root, view, calls } = openOverview(t, async (path) => {
    const url = new URL(path, 'https://phone.invalid/');
    const { machine, botId } = Object.fromEntries(url.searchParams);
    if (url.pathname === '/api/bots') {
      if (machine === 'legacy') return answer({ error: 'private bots are not available on this connection' }, 501);
      return answer({ machine, bots: machine === 'one' ? [{ id: thisBot, name: 'Notes' }] : [{ id: thatBot, name: 'Daily' }] });
    }
    assert.equal(url.pathname, '/api/bot-assignments');
    if (botId === thisBot) return answer({ machine, botId, assignments: [assignment(botId, 1), assignment(botId, 2)], runs: {
      '00000000000000c1': { state: 'queued', sessionId: null, sessionAvailable: false },
      '00000000000000c2': { state: 'delivered', sessionId: '0000000000000010', sessionAvailable: true, activity: 'working' },
    } });
    return answer({ machine, botId, assignments: [] });
  });
  view.machines(null);
  assert.match(root.textContent, /Loading bots…/);
  view.machines(machinesForBots);
  await settle();
  assert.deepEqual(overviewRows(root), [
    [`#/bots/one/${thisBot}`, ['Notes', 'One', 'Working']],
    [`#/bots/ssh%3A%2F%2Ftwo/${thatBot}`, ['Daily', 'Two', 'No assignments yet.']],
  ]);
  assert.deepEqual(byTag(root, 'H2').map((h2) => h2.textContent), ['One', 'Two']);
  assert.ok(calls.every(([path, method]) => method === undefined && !/run|daily/.test(path)), 'the tab only reads lists');
  const before = calls.length;
  view.machines(machinesForBots);
  await settle();
  assert.equal(calls.length, before, 'the same machines are not read again on every machines event');
});

test('a Bots tab row opens that bot’s screen with its machine and bot already chosen', async (t) => {
  const href = `#/bots/ssh%3A%2F%2Ftwo/${thatBot}`;
  assert.deepEqual(routeParts(href), ['bots', 'ssh://two', thatBot]);
  const { root, selects: [machine, bot] } = (() => {
    fakeDom();
    t.mock.method(globalThis, 'fetch', async (path) => {
      const url = new URL(path, 'https://phone.invalid/');
      const { machine: id, botId } = Object.fromEntries(url.searchParams);
      if (url.pathname === '/api/bots') return answer({ machine: id, bots: [{ id: thisBot, name: 'Notes' }, { id: thatBot, name: 'Daily' }] });
      return answer({ machine: id, botId, assignments: [{ ...assignment(botId, 3), text: `History of ${id}` }] });
    });
    t.after(() => { delete globalThis.document; delete globalThis.Node; });
    const root = new FakeElement('div');
    const view = app.botsScreen(root, botCatalog, { machine: 'ssh://two', bot: thatBot });
    view.machines(machinesForBots);
    return { root, selects: byTag(root, 'SELECT') };
  })();
  await settle();
  assert.equal(machine.value, 'ssh://two');
  assert.equal(bot.value, thatBot);
  assert.match(root.textContent, /History of ssh:\/\/two/);
  assert.ok(byTag(root, 'FORM')[0].hidden === false, 'the new assignment form is shown');
  await pickOption(machine, 'one');
  assert.equal(bot.value, '', 'choosing another machine drops the preselection');
});

test('the Bots tab skips machines without private bots or out of reach, and says so when none has bots', async (t) => {
  const { root, view, calls } = openOverview(t, async (path) => {
    const url = new URL(path, 'https://phone.invalid/');
    const machine = url.searchParams.get('machine');
    if (machine === 'legacy') return answer({ error: 'private bots are not available on this connection' }, 501);
    return answer({ machine, bots: [] });
  });
  view.machines(machinesForBots);
  await settle();
  assert.deepEqual(calls.map(([path]) => new URL(path, 'https://phone.invalid/').searchParams.get('machine')), ['one', 'ssh://two', 'legacy']);
  assert.deepEqual(overviewRows(root), []);
  assert.doesNotMatch(root.textContent, /Legacy|Off|not available|Couldn’t/);
  assert.match(root.textContent, /No private bots yet/);
  assert.match(root.textContent, /New bot/);
});

test('leaving the Bots tab ignores late replies and asks nothing more', async (t) => {
  let late;
  const { root, view, calls } = openOverview(t, (path) => {
    assert.match(path, /^api\/bots\?/);
    return new Promise((resolve) => { late = resolve; });
  });
  view.machines([machinesForBots[0]]);
  assert.match(root.textContent, /Loading bots…/);
  view.leave();
  late(answer({ machine: 'one', bots: [{ id: thisBot, name: 'Notes' }] }));
  await settle();
  assert.equal(calls.length, 1, 'no history is read after leaving');
  assert.doesNotMatch(root.textContent, /Notes/);
  assert.match(root.textContent, /Loading bots…/);
});

const dailyPath = 'api/bot-daily';
// Whether the time and weekdays are hidden, as for a server that has none.
const hiddenSchedule = (root) => {
  const time = byTag(root, 'INPUT').find((input) => input.getAttribute('type') === 'time');
  return all(root).some((node) => node.hidden && all(node).includes(time));
};

test('phone scheduled work shows, sets and turns off only the selected bot’s rule, ignoring late answers', async (t) => {
  const posts = [];
  const rules = new Map([[`ssh://two ${thisBot}`, { workKey: 'nightly-key', text: 'Review the notes.' }]]);
  let lateRead, lateSave;
  const view = openBots(t, async (path, request) => {
    const fixture = replyFixture(path);
    if (fixture) return fixture;
    if (request.method === 'POST') {
      assert.equal(path, dailyPath);
      const body = JSON.parse(request.body);
      posts.push(body);
      const reply = answer({ machine: body.machine, botId: body.botId, daily: body.daily });
      if (posts.length === 2) return new Promise((resolve) => { lateSave = () => resolve(reply); });
      rules.set(`${body.machine} ${body.botId}`, body.daily);
      return reply;
    }
    const url = new URL(path, 'https://phone.invalid/');
    assert.equal(url.pathname, `/${dailyPath}`);
    const { machine, botId } = Object.fromEntries(url.searchParams);
    if (machine === 'one') return answer({ error: 'private bot activations are not available on this connection' }, 501);
    if (botId === thatBot) return new Promise((resolve) => { lateRead = () => resolve(answer({ machine, botId, daily: { workKey: 'other', text: 'Late rule.' } })); });
    return answer({ machine, botId, daily: rules.get(`${machine} ${botId}`) ?? null });
  });
  const daily = () => replyButton(view.root, 'Scheduled work');
  const dailyInput = () => byTag(view.root, 'TEXTAREA')[0];
  await selectReplyBot(view, 'ssh://two', thisBot);
  assert.doesNotMatch(view.root.textContent, /Review the notes\./, 'reading waits for an explicit open');
  await daily().click();
  assert.match(view.root.textContent, /once a day at 00:00 UTC and starts by itself/);
  assert.ok(hiddenSchedule(view.root), 'a server without chosen times keeps the fixed-time panel');
  assert.match(view.root.textContent, /Scheduled work is on\./);
  assert.equal(dailyInput().value, 'Review the notes.');
  assert.doesNotMatch(view.root.textContent, /nightly-key/, 'the work key is not shown');
  dailyInput().value = 'Summarize yesterday.';
  await dailyInput().fire('input');
  await replyButton(view.root, 'Save scheduled work').click();
  assert.deepEqual(posts, [{ machine: 'ssh://two', botId: thisBot, daily: { workKey: 'nightly-key', text: 'Summarize yesterday.' } }]);
  assert.match(view.root.textContent, /Scheduled work is on\./);
  assert.equal(dailyInput().value, 'Summarize yesterday.');

  const offing = replyButton(view.root, 'Turn off').click();
  const turningOff = posts.length;
  assert.deepEqual(posts.at(-1), { machine: 'ssh://two', botId: thisBot, daily: null });
  await selectReplyBot(view, 'ssh://two', thatBot);
  assert.equal(replyButton(view.root, 'Turn off'), undefined, 'switching bots closes the panel');
  const reading = daily().click();
  await selectReplyBot(view, 'ssh://two', thisBot);
  lateSave();
  lateRead();
  await Promise.all([offing, reading]);
  assert.doesNotMatch(view.root.textContent, /Late rule\.|Scheduled work is off|Scheduled work is on/);
  assert.equal(posts.length, turningOff);

  await daily().click();
  assert.match(view.root.textContent, /Scheduled work is on\./, 'the unconfirmed turn-off was not shown as done');
  await replyButton(view.root, 'Turn off').click();
  assert.match(view.root.textContent, /Scheduled work is off\./);
  assert.equal(dailyInput().value, '');
  assert.equal(replyButton(view.root, 'Turn off').hidden, true);
  await replyButton(view.root, 'Save scheduled work').click();
  assert.equal(posts.length, turningOff + 1, 'blank text is not sent');
  dailyInput().value = 'Check the inbox.';
  await dailyInput().fire('input');
  await replyButton(view.root, 'Save scheduled work').click();
  assert.deepEqual(posts.at(-1), { machine: 'ssh://two', botId: thisBot, daily: { workKey: 'daily', text: 'Check the inbox.' } });

  await selectReplyBot(view, 'one', thisBot);
  await daily().click();
  assert.match(view.root.textContent, /Scheduled work is not available on this connection/);
  assert.equal(replyButton(view.root, 'Save scheduled work').disabled, true);
});

test('phone scheduled work picks a time and weekdays on the machine clock, keeping older rules as they are', async (t) => {
  const posts = [];
  const clock = { time: '14:05', utcOffsetMinutes: -300 };
  const rules = new Map([
    [`ssh://two ${thisBot}`, { workKey: 'notes', text: 'Review the notes.', time: '09:00', days: [1, 2, 3, 4, 5] }],
    [`ssh://two ${thatBot}`, { workKey: 'old', text: 'Old rule.' }],
  ]);
  const view = openBots(t, async (path, request) => {
    const fixture = replyFixture(path);
    if (fixture) return fixture;
    if (request.method === 'POST') {
      const body = JSON.parse(request.body);
      posts.push(body);
      rules.set(`${body.machine} ${body.botId}`, body.daily);
      return answer({ machine: body.machine, botId: body.botId, daily: body.daily });
    }
    const { machine, botId } = Object.fromEntries(new URL(path, 'https://phone.invalid/').searchParams);
    return answer({ machine, botId, daily: rules.get(`${machine} ${botId}`) ?? null, clock });
  });
  const open = () => replyButton(view.root, 'Scheduled work').click();
  const save = () => replyButton(view.root, 'Save scheduled work');
  const time = () => byTag(view.root, 'INPUT').find((input) => input.getAttribute('type') === 'time');
  const names = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];
  const day = (name) => replyButton(view.root, name);
  const pressed = () => names.filter((name) => day(name).getAttribute('aria-pressed') === 'true');
  const setTime = (value) => { time().value = value; return time().fire('input'); };

  await selectReplyBot(view, 'ssh://two', thisBot);
  await open();
  assert.match(view.root.textContent, /Runs Mon–Fri at 09:00, machine time, and starts by itself\./);
  assert.match(view.root.textContent, /Machine time now: 14:05 \(UTC-05:00\)/);
  assert.equal(hiddenSchedule(view.root), false);
  assert.equal(time().value, '09:00');
  assert.deepEqual(pressed(), ['Mon', 'Tue', 'Wed', 'Thu', 'Fri']);
  await setTime('07:30');
  await day('Sat').click();
  await day('Wed').click();
  await save().click();
  assert.deepEqual(posts, [{ machine: 'ssh://two', botId: thisBot,
    daily: { workKey: 'notes', text: 'Review the notes.', time: '07:30', days: [1, 2, 4, 5, 6] } }]);
  assert.match(view.root.textContent, /Runs Mon, Tue, Thu–Sat at 07:30, machine time/);
  // No day, or no valid time, can't be saved; all seven is every day.
  for (const name of ['Mon', 'Tue', 'Thu', 'Fri', 'Sat']) await day(name).click();
  assert.equal(save().disabled, true);
  for (const name of names) await day(name).click();
  await setTime('');
  assert.equal(save().disabled, true);
  await setTime('18:00');
  await save().click();
  assert.deepEqual(posts.at(-1).daily, { workKey: 'notes', text: 'Review the notes.', time: '18:00', days: [0, 1, 2, 3, 4, 5, 6] });
  assert.match(view.root.textContent, /Runs every day at 18:00, machine time/);

  // A rule from before chosen times stays at 00:00 UTC until its time or days change.
  await selectReplyBot(view, 'ssh://two', thatBot);
  await open();
  assert.match(view.root.textContent, /Runs once a day at 00:00 UTC and starts by itself\./);
  assert.equal(time().value, '00:00');
  assert.deepEqual(pressed(), names);
  byTag(view.root, 'TEXTAREA')[0].value = 'Old rule, edited.';
  await byTag(view.root, 'TEXTAREA')[0].fire('input');
  await save().click();
  assert.deepEqual(posts.at(-1).daily, { workKey: 'old', text: 'Old rule, edited.' });
  assert.match(view.root.textContent, /00:00 UTC/);
  await day('Sun').click();
  await save().click();
  assert.deepEqual(posts.at(-1).daily, { workKey: 'old', text: 'Old rule, edited.', time: '00:00', days: [1, 2, 3, 4, 5, 6] });
  assert.match(view.root.textContent, /Runs Mon–Sat at 00:00, machine time/);
});

const PNG = 'iVBORw0KGgo=';
const pic = (mimeType = 'image/png', data = PNG) => ({ type: 'image', mimeType, data });

test('images in user messages and tool results are kept, live and from a snapshot', () => {
  const { c, loadSnapshot, applyRecord } = transcriptModel();
  loadSnapshot({
    messages: [
      { role: 'user', content: [{ type: 'text', text: 'look' }, pic(), pic('image/svg+xml'), pic('image/jpeg', '')] },
      { role: 'assistant', content: [{ type: 'toolCall', id: 'r1', name: 'read', arguments: { path: 'shot.png' } }] },
      { role: 'toolResult', toolCallId: 'r1', content: [{ type: 'text', text: 'Read image file [image/png]' }, pic('image/webp')] },
    ],
    state: { isStreaming: true },
  });
  assert.deepEqual(c.items[0], { kind: 'user', text: 'look', images: [{ mimeType: 'image/png', data: PNG }] });
  assert.deepEqual(c.tools.get('r1').images, [{ mimeType: 'image/webp', data: PNG }]);
  assert.equal(c.tools.get('r1').output, 'Read image file [image/png]');

  applyRecord({ type: 'message_start', message: { role: 'user', content: [pic('image/gif')] } });
  assert.deepEqual(c.items.at(-1), { kind: 'user', text: '', images: [{ mimeType: 'image/gif', data: PNG }] });
  applyRecord({ type: 'tool_execution_start', toolCallId: 'r2', toolName: 'read', args: { path: 'b.jpg' } });
  assert.deepEqual(c.tools.get('r2').images, []);
  applyRecord({ type: 'tool_execution_end', toolCallId: 'r2', isError: false, result: { content: [pic('image/jpeg')] } });
  assert.deepEqual(c.tools.get('r2').images, [{ mimeType: 'image/jpeg', data: PNG }]);
});

test('phone bot deletion asks first, sends nothing on cancel, and removes only the selected bot', async (t) => {
  const posts = [];
  const gone = new Set();
  const view = openBots(t, async (path, request) => {
    if (request.method === 'POST') {
      assert.equal(path, 'api/bot-delete');
      const body = JSON.parse(request.body);
      posts.push(body);
      if (body.machine === 'one') return answer({ error: 'private bot deletion is not available on this connection' }, 501);
      if (body.botId === thatBot) return answer({ error: 'a private bot assignment is being launched; try again once it has started' });
      gone.add(body.botId);
      return answer({ machine: body.machine, botId: body.botId, deleted: true });
    }
    const url = new URL(path, 'https://phone.invalid/');
    if (url.pathname === '/api/bots') {
      const machine = url.searchParams.get('machine');
      return answer({ machine, bots: [thisBot, thatBot].filter((id) => !gone.has(id)).map((id) => ({ id, name: id })) });
    }
    return replyFixture(path);
  });
  const trigger = () => replyButton(view.root, 'Delete bot…');
  const options = () => byTag(view.root, 'OPTION').map((option) => option.textContent);
  await selectReplyBot(view, 'ssh://two', thisBot);
  assert.equal(replyButton(view.root, 'Delete'), undefined, 'nothing is asked until it is chosen');
  await trigger().click();
  assert.match(view.root.textContent, /Its conversations are kept/);
  assert.equal(posts.length, 0, 'asking sends nothing');
  await replyButton(view.root, 'Cancel').click();
  assert.equal(replyButton(view.root, 'Delete'), undefined);
  assert.equal(posts.length, 0, 'cancelling sends nothing');

  await trigger().click();
  await replyButton(view.root, 'Delete').click();
  assert.deepEqual(posts, [{ machine: 'ssh://two', botId: thisBot }]);
  assert.ok(!options().includes(thisBot), 'the bot is gone from the list');
  assert.ok(options().includes(thatBot), 'the other bot stays');

  await pickOption(view.selects[1], thatBot);
  await trigger().click();
  await replyButton(view.root, 'Delete').click();
  assert.match(view.root.textContent, /being launched/, 'the server’s reason shows');
  assert.ok(options().includes(thatBot), 'a refused delete keeps the bot');

  await selectReplyBot(view, 'one', thisBot);
  await trigger().click();
  await replyButton(view.root, 'Delete').click();
  assert.match(view.root.textContent, /Deleting is not available on this connection/);
});
