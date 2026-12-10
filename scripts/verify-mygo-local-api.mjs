import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdir } from 'node:fs/promises';
import { createServer } from 'node:net';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

const [host, resources, data] = process.argv.slice(2);
assert.ok(host && resources && data, 'expected host, resources and disposable data paths');
await mkdir(data, { recursive: true });

async function withHost(port, backend, verify) {
  const env = {
    ...process.env,
    FINGERBOX_RESOURCES_DIR: resources,
    FINGERBOX_DATA_DIR: data,
    FINGERBOX_BACKEND_URL: backend,
  };
  if (port === undefined) delete env.FINGERBOX_LOCAL_API_PORT;
  else env.FINGERBOX_LOCAL_API_PORT = String(port);
  const child = spawn(host, [], { env, stdio: ['pipe', 'pipe', 'inherit'], windowsHide: true });
  const closed = once(child, 'close');
  void closed.catch(() => {});
  child.stdin.on('error', () => {});
  const replies = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  const watchdog = setTimeout(() => child.kill('SIGKILL'), 25_000);
  let sequence = 0;
  async function readStatus() {
    const id = String(++sequence);
    const request = JSON.stringify({ id, method: 'getLocalApiStatus' }) + '\n';
    await new Promise((resolve, reject) => {
      child.stdin.write(request, error => error ? reject(error) : resolve());
    });
    const reply = await replies.next();
    assert.ok(!reply.done, 'Rust host exited before reporting Local API status');
    const frame = JSON.parse(reply.value);
    assert.equal(frame.id, id);
    assert.ok(frame.result && !frame.error, reply.value);
    return frame.result;
  }
  try {
    await verify(readStatus);
  } finally {
    child.stdin.end();
    try {
      const [code, signal] = await closed;
      assert.equal(code, 0, `Rust host shut down unexpectedly (${signal ?? code})`);
    } finally {
      clearTimeout(watchdog);
    }
  }
}

async function waitForStatus(readStatus, port, predicate) {
  const deadline = Date.now() + 15_000;
  let status;
  do {
    status = await readStatus();
    assert.equal(status.port, port, 'Local API changed the configured port');
    if (predicate(status)) return status;
    await delay(100);
  } while (Date.now() < deadline);
  assert.fail(`unexpected Local API status: ${JSON.stringify(status)}`);
}

await withHost(undefined, '', readStatus =>
  waitForStatus(readStatus, 54345, status =>
    (status.listening === true && status.error === '') ||
    (status.listening === false && status.error === 'EADDRINUSE')));

for (const [port, error] of [[0, 'DISABLED'], ['', 'INVALID_PORT'], ['invalid', 'INVALID_PORT']]) {
  await withHost(port, '', async readStatus => {
    const status = await readStatus();
    assert.equal(status.listening, false);
    assert.equal(status.error, error);
  });
}

const occupied = createServer();
function closeOccupied() {
  return new Promise((resolve, reject) => {
    occupied.close(error => error ? reject(error) : resolve());
  });
}
let port;
do {
  occupied.listen(0, '127.0.0.1');
  await once(occupied, 'listening');
  port = occupied.address().port;
  if (port === 54345) await closeOccupied();
} while (port === 54345);
const url = `http://127.0.0.1:${port}`;
try {
  await withHost(port, url + '/api', async readStatus => {
    const status = await readStatus();
    assert.equal(status.port, port);
    assert.equal(status.listening, false);
    assert.equal(status.error, 'BACKEND_CONFLICT');
  });
  await withHost(port, '', async readStatus => {
    await waitForStatus(readStatus, port, status => !status.listening && status.error === 'EADDRINUSE');
    await closeOccupied();
    await waitForStatus(readStatus, port, status => status.listening && status.error === '');
    const health = await fetch(url + '/health', { signal: AbortSignal.timeout(3_000) });
    assert.equal(health.status, 200);
    assert.equal((await health.json()).data?.compatible, 'bitbrowser');
  });
  await assert.rejects(fetch(url + '/health', { signal: AbortSignal.timeout(3_000) }), /fetch failed/);
} finally {
  if (occupied.listening) await closeOccupied();
}
console.log('PASS: Local API default, disabled and invalid settings, backend collision, and isolated port recovery');
