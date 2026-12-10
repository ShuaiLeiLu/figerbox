import assert from 'node:assert/strict';
import { randomUUID } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { Readable } from 'node:stream';
import { createInterface } from 'node:readline';

const base = new URL(process.env.FINGERBOX_QA_BACKEND);
assert.equal(base.hostname, '127.0.0.1');
const db = process.argv[2];
assert.match(db, /^fingerbox-login-[0-9a-f]{32}-db$/);
function sql(statement) {
  execFileSync('docker', ['exec', db, 'psql', '-Xq', '-v', 'ON_ERROR_STOP=1',
    '-U', 'fingerbox', '-d', 'fingerbox', '-c', statement]);
}
function post(route, body, token, signal = AbortSignal.timeout(10000)) {
  const headers = { 'Content-Type': 'application/json' };
  if (token) headers.Authorization = 'Bearer ' + token;
  return fetch(new URL(route, base), { method: 'POST', headers, body: JSON.stringify(body), signal });
}
async function ok(route, body, token) {
  const result = await (await post(route, body, token)).json();
  assert.equal(result.success, true, result.msg);
  return result.data;
}
async function account() {
  return (await ok('/auth/register', { username: 'qa_' + randomUUID().slice(0, 8), password: randomUUID().slice(0, 24) })).token;
}
const owner = await account();
const other = await account();
const profile = (name, token) => ok('/browser/update', { name }, token);
const first = await profile('First', owner);
const second = await profile('Second', owner);
const closed = await profile('Closed', owner);
const foreign = await profile('Other team', other);
// Only state reports and layout commands are exchanged. No window is launched.
const report = (record, seq) => ({
  id: record.id, seq, pid: 12345, http: 'http://127.0.0.1:1',
  ws: 'ws://127.0.0.1:1/devtools/browser/qa',
});
await ok('/browser/event/opened', report(foreign, 10), other);
const stream = await post('/internal/desktop/commands', {
  windows: [report(first, 10), report(second, 20)],
}, owner, AbortSignal.timeout(20000));
assert.equal(stream.status, 200);
const connectionId = stream.headers.get('x-desktop-connection-id');
const input = Readable.fromWeb(stream.body);
const lines = createInterface({ input });
const frames = lines[Symbol.asyncIterator]();
async function verifyCommand(route, body, expected, ids, receivedCount) {
  const result = ok(route, body, owner);
  const inspect = async () => {
    const frame = JSON.parse((await frames.next()).value);
    assert.equal(frame.operation, expected);
    const layout = frame.layout ?? frame;
    assert.deepEqual([...layout.ids].sort(), [...ids].sort());
    assert.equal(layout.orderBy, 'desc');
    if (frame.layout) {
      assert.equal(layout.startX, -12);
      assert.equal(layout.type, 'diagonal');
      assert.deepEqual(layout.seqlist, []);
    }
    const reply = await post('/internal/desktop/reply', {
      connectionId, requestId: frame.request_id, success: true, value: { arranged: receivedCount },
    }, owner);
    assert.equal(reply.status, 204);
  };
  const [response] = await Promise.all([result, inspect()]);
  assert.deepEqual(response, { arranged: receivedCount });
}
try {
  assert.deepEqual(JSON.parse((await frames.next()).value), {});
  sql('ALTER TABLE profiles RENAME COLUMN team_id TO qa_team_unavailable');
  try {
    const reconnect = await post('/internal/desktop/commands', { windows: [report(first, 10)] }, owner);
    assert.equal(reconnect.status, 503);
  } finally {
    sql('ALTER TABLE profiles RENAME COLUMN qa_team_unavailable TO team_id');
  }
  assert.equal((await post('/windowbounds', { ids: [closed.id, foreign.id] }, owner)).status, 403);
  assert.equal((await post('/windowbounds', { ids: ['missing'] }, owner)).status, 403);
  assert.deepEqual(await ok('/windowbounds', { ids: [closed.id] }, owner), { arranged: 0 });
  assert.deepEqual(await ok('/windowbounds/flexable', { seqlist: [99] }, owner), { arranged: 0 });
  await verifyCommand('/windowbounds', {
    ids: [first.id, first.id, closed.id], seqlist: [20], type: 'diagonal', startX: -12, orderBy: 'desc',
  }, 'arrangeCustom', [first.id], 1);
  await verifyCommand('/windowbounds/flexable', { seqlist: [10], orderBy: 'desc' },
    'arrangeFlexable', [first.id], 1);
  await verifyCommand('/windowbounds/flexable', { orderBy: 'desc' },
    'arrangeFlexable', [first.id, second.id], 1);
  const retry = await post('/internal/desktop/commands', { windows: [report(first, 10)] }, owner);
  try {
    assert.equal(retry.status, 200);
    assert.notEqual(retry.headers.get('x-desktop-connection-id'), connectionId);
    const { list } = await ok('/browser/list', { page: 0, pageSize: 20 }, owner);
    assert.equal(list.find(window => window.id === first.id).status, 1);
    assert.equal(list.find(window => window.id === second.id).status, 0);
  } finally {
    await retry.body.cancel();
  }
  console.log('PASS: failed snapshot authorization preserves the active connection and windows; retry reconciles the new snapshot');
  console.log('PASS: explicit, duplicate, closed, missing and cross-team IDs, sequence filters, layout and partial receipt');
} finally {
  lines.close();
  input.destroy();
}
