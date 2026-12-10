import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';

const base = new URL(process.env.FINGERBOX_QA_BACKEND);
const db = process.argv[2];
assert.equal(base.hostname, '127.0.0.1');
assert.match(db, /^fingerbox-login-[a-f0-9]{32}-db$/);
let token;
async function request(route, payload) {
  const headers = { 'Content-Type': 'application/json' };
  if (token) headers.Authorization = 'Bearer ' + token;
  return (await fetch(new URL(route, base), {
    method: payload === undefined ? 'GET' : 'POST', headers, body: JSON.stringify(payload),
  })).json();
}
async function ok(route, payload) {
  const result = await request(route, payload);
  assert.equal(result.success, true, result.msg);
  return result.data;
}
const registration = await ok('/auth/register', {
  username: 'qs_' + randomUUID().slice(0,8), password: randomUUID().slice(0,24),
});
token = registration.token;
const save = '/configs/extended/save';
const get = '/configs/extended';
const mark = index => ok('/configs/bookmarks/import', {
  mode: 'merge', html: `<A HREF="https://example.invalid/${index}">QA ${index}</A>`,
});
await Promise.all([mark(1), mark(2), mark(3), ok(save, { closeAction: 'tray' }), ok(save, { pageZoom: 105 })]);
const before = await ok(get);
assert.equal(before.closeAction, 'tray');
assert.equal(before.pageZoom, 105);
assert.equal(before.bookmarks.length, 3);
const originalCache = (await ok('/configs/all')).cacheDir;
// Reject only the synthetic legacy value. The JSON edit in the same save
// must also roll back. The harness owns and discards this entire database.
execFileSync('docker', ['exec', db, 'psql', '-Xq', '-v', 'ON_ERROR_STOP=1', '-U', 'fingerbox', '-d', 'fingerbox',
  '-c', "ALTER TABLE settings ADD CHECK (config_value <> 'qa-rejected-path')"]);
assert.equal((await request(save, { cacheDir: 'qa-rejected-path', closeAction: 'exit' })).success, false);
assert.deepEqual(await ok(get), before);
assert.equal((await ok('/configs/all')).cacheDir, originalCache);
await ok(save, { cacheDir:'qa-retry-path', closeAction:'exit' });
assert.equal((await ok('/configs/all')).cacheDir, 'qa-retry-path');
assert.equal((await ok(get)).closeAction, 'exit');
await ok('/configs/save', { cacheDir:'qa-legacy-path', maxMemPercent:80 });
const legacyEdit = await ok(get);
assert.equal(legacyEdit.cacheDir,'qa-legacy-path');
assert.equal(legacyEdit.maxMemPercent,80);
assert.deepEqual(legacyEdit.bookmarks,before.bookmarks);
assert.equal((await request('/configs/save', { cacheDir:'qa-rejected-path', maxMemPercent:99 })).success,false);
assert.deepEqual(await ok(get),legacyEdit);
assert.equal((await ok('/configs/all')).maxMemPercent,80);
// A damaged pre-existing document must remain recoverable. Never replace it
// with default values on the next save or bookmark import.
const psql = sql => execFileSync('docker', ['exec', db, 'psql', '-XAtq', '-v', 'ON_ERROR_STOP=1',
  '-U','fingerbox','-d','fingerbox','-c',sql], {encoding:'utf8'}).trim();
const key = psql("SELECT config_name FROM settings WHERE config_name LIKE 'team:%:extended_settings_json' AND config_value LIKE '%qa-legacy-path%'");
assert.match(key,/^team:[a-zA-Z0-9-]+:extended_settings_json$/);
psql(`UPDATE settings SET config_value='invalid-qa' WHERE config_name='${key}'`);
assert.equal((await request(get)).success,false);
assert.equal((await request(save,{closeAction:'tray'})).success,false);
assert.equal((await request('/configs/bookmarks/import',{mode:'merge',html:'<A HREF="https://example.invalid/test">QA</A>'})).success,false);
assert.equal(psql(`SELECT config_value FROM settings WHERE config_name='${key}'`),'invalid-qa');
console.log('PASS: concurrent bookmark imports and settings edits, atomic legacy settings rollback and retry');
