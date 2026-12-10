const assert = require('node:assert/strict');
const { spawn } = require('node:child_process');
const { EventEmitter, once } = require('node:events');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const test = require('node:test');
const { HostBrowserManager } = require('../electron/host-browser.cjs');

function fixture(t, child) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'fingerbox-close-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const host = new HostBrowserManager(dir, dir, '');
  host.captureRunningProfileCookies = async () => {};
  const events = [];
  host._api = async route => {
    assert.ok(child.exitCode !== null || child.signalCode !== null, 'closure reported before process exit');
    events.push(route);
  };
  host.running.set('qa',{proc:child,pid:child.pid,seq:1,http:'',ws:'',sessionGeneration:host.sessionGeneration});
  return { host, events };
}

test('concurrent close requests confirm the exit of the owned test process once', async t => {
  const child = spawn(process.execPath,['-e','process.stdin.resume()'],{stdio:['pipe','ignore','ignore'],windowsHide:true});
  const exited = once(child,'exit');
  t.after(async () => {
    if (child.exitCode === null && child.signalCode === null) child.kill();
    await exited;
  });
  await once(child,'spawn');
  const { host, events } = fixture(t,child);
  await Promise.all([host.closeBrowser('qa'),host.closeBrowser('qa')]);
  assert.equal(host.running.has('qa'),false);
  assert.deepEqual(events,['/browser/event/closed']);
});

test('an unconfirmed Unix exit keeps the window registered for retry', {skip:process.platform === 'win32'}, async t => {
  const child = Object.assign(new EventEmitter(), {exitCode:null,signalCode:null,kill:()=>false});
  const { host, events } = fixture(t,child);
  await assert.rejects(host.closeBrowser('qa'),/未确认窗口进程退出/);
  assert.equal(host.running.has('qa'),true);
  assert.deepEqual(events,[]);
  child.exitCode = 0;
  await host.closeBrowser('qa');
  assert.deepEqual(events,['/browser/event/closed']);
});

test('explicit close waits for registration and does not report into a different session', async t => {
  const child = Object.assign(new EventEmitter(), {exitCode:0,signalCode:null});
  const { host, events } = fixture(t,child);
  let finishRegistration;
  host.running.get('qa').registered = new Promise(resolve=>{finishRegistration=resolve;});
  const pending = host.closeBrowser('qa');
  await new Promise(resolve=>setImmediate(resolve));
  assert.deepEqual(events,[]);
  host.setAuthToken('new-test-session');
  finishRegistration();
  await assert.rejects(pending,/本机窗口已关闭，会话已切换/);
  assert.deepEqual(events,[]);
});

test('retry after a lost close acknowledgement only resends the event',async t => {
  const child = Object.assign(new EventEmitter(), {exitCode:0,signalCode:null});
  const {host,events} = fixture(t,child);
  const deliver = host._api;
  host._api = async () => { throw new Error('offline'); };
  await assert.rejects(host.closeBrowser('qa'),/本机窗口已关闭.*可重试/);
  assert.equal(host.running.size,0);
  assert.equal(host.pendingCloseReports.size,1);
  host._api = deliver;
  await Promise.all([host.closeBrowser('qa'),host.closeBrowser('qa')]);
  await host.closeBrowser('qa');
  assert.deepEqual(events,['/browser/event/closed']);
  assert.equal(host.pendingCloseReports.size,0);
});

if (process.env.FINGERBOX_QA_BACKEND) test('Rust ignores stale close acknowledgements and preserves session ownership',async () => {
  const base = new URL(process.env.FINGERBOX_QA_BACKEND);
  assert.equal(base.hostname,'127.0.0.1');
  async function post(route, body, token) {
    const headers = {'Content-Type':'application/json'};
    if (token) headers.Authorization = 'Bearer '+token;
    return (await fetch(new URL(route,base),{method:'POST',headers,body:JSON.stringify(body)})).json();
  }
  async function ok(route,body,token) {
    const result = await post(route,body,token);
    assert.equal(result.success,true,result.msg);
    return result.data;
  }
  const {randomUUID} = require('node:crypto');
  const account = () => ({ username:'qw_'+randomUUID().slice(0,8), password:randomUUID().slice(0,24) });
  const owner = (await ok('/auth/register',account())).token;
  const record = await ok('/browser/update',{name:'Window state QA'},owner);
  const role = await ok('/role/add',{roleName:'QA window operator',permissions:['browser:list','browser:open']},owner);
  const credentials = account();
  await ok('/user/add',{...credentials,name:'QA operator',userType:4,roleId:role.id},owner);
  const member = (await ok('/auth/login',credentials)).token;
  await ok('/browser/share',{profileId:record.id,username:credentials.username},owner);
  const event = { id:record.id, seq:record.seq, pid:12345 };
  // Synthetic state only. No browser or debugging service listens at these addresses.
  await ok('/browser/event/opened',{...event,http:'http://127.0.0.1:1',ws:'ws://127.0.0.1:1/devtools/browser/qa'},owner);
  const status = async () => (await ok('/browser/list',{page:0,pageSize:20},owner)).list.find(p=>p.id===record.id).status;
  assert.equal(await status(),1);
  const wrongOwner = await post('/browser/event/closed',event,member);
  assert.equal(wrongOwner.success,false);
  assert.match(wrongOwner.msg,/其他账号/);
  await ok('/browser/event/closed',{...event,pid:event.pid-1},owner);
  assert.equal(await status(),1);
  await ok('/browser/event/closed',{id:event.id,seq:event.seq},owner); // older desktop without pid
  await ok('/browser/event/closed',event,owner);
  assert.equal(await status(),0);
});
