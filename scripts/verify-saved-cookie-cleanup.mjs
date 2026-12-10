import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { randomUUID } from 'node:crypto';

// Called only with the disposable database created by verify-mygo-login.ps1.
const base = new URL(process.env.FINGERBOX_QA_BACKEND);
const db = process.argv[2];
assert.equal(base.hostname, '127.0.0.1');
assert.match(db, /^fingerbox-login-[a-f0-9]{32}-db$/);
async function post(route, body, token) {
  const headers = { 'Content-Type': 'application/json' };
  if (token) headers.Authorization = 'Bearer ' + token;
  return (await fetch(new URL(route, base), { method: 'POST', headers, body: JSON.stringify(body) })).json();
}
async function account() {
  const registration = await post('/auth/register', {
    username: 'qa_' + randomUUID().slice(0, 8), password: randomUUID().slice(0, 24),
  });
  assert.equal(registration.success, true, registration.msg);
  return registration.data.token;
}
async function profile(token, name) {
  const response = await post('/browser/update', { name }, token);
  assert.equal(response.success, true, response.msg);
  return response.data.id;
}
function sql(query, vars) {
  return execFileSync('docker', ['exec', '-i', db, 'psql', '-XAtq', '-U', 'fingerbox', '-d', 'fingerbox',
    '-v', 'ON_ERROR_STOP=1', ...Object.entries(vars).flatMap(([key,value]) => ['-v', key+'='+value])],
    { input: query, encoding: 'utf8' }).trim();
}
const setExtra = (id, value) => sql("UPDATE profiles SET extra_json=:'value' WHERE id=:'id';", { id, value });
const extra = id => sql("SELECT extra_json FROM profiles WHERE id=:'id';", { id });
const me = await account(), other = await account();
const role = await post('/role/add', { roleName: 'QA read only', permissions: ['browser:list'] }, me);
assert.equal(role.success, true, role.msg);
const credentials = { username: 'qr_' + randomUUID().slice(0, 8), password: randomUUID().slice(0, 24) };
const employee = await post('/user/add', { ...credentials, name: 'QA reader', userType: 4, roleId: role.data.id, authorizedGroupIds: [] }, me);
assert.equal(employee.success, true, employee.msg);
const reader = await post('/auth/login', credentials);
assert.equal(reader.success, true, reader.msg);
assert.equal((await post('/browser/list', { page: 0, pageSize: 100 }, reader.data.token)).success, true);
const denied = await post('/browser/list', { page: 0, pageSize: 100, forCacheCleanup: true }, reader.data.token);
assert.equal(denied.success, false);
assert.match(denied.msg, /权限/);
const shared = await profile(me, 'shared delete QA');
const deniedSelectedCache = await post('/cache/clear/plan',{ids:[shared]},reader.data.token);
assert.equal(deniedSelectedCache.success,false);
assert.match(deniedSelectedCache.msg,/无权/);
assert.equal((await post('/browser/delete/plan', { ids: [shared] }, reader.data.token)).success,false);
const perm = await post('/role/edit', { id:role.data.id, roleName:'QA cleanup', permissions:['browser:list','browser:delete:forever'] }, me);
assert.equal(perm.success,true,perm.msg);
const member = (await post('/auth/login',credentials)).data.token;
const share = await post('/browser/share',{profileId:shared,username:credentials.username},me);
assert.equal(share.success,true,share.msg);
assert.deepEqual((await post('/browser/delete/plan',{ids:[shared]},member)).data.ids,[shared]);
assert.equal((await post('/browser/share/remove',{id:share.data.id},me)).success,true);
assert.deepEqual((await post('/browser/delete/ids',{ids:[shared],includeDeletedIds:true},member)).data.ids,[]);
assert.equal((await post('/browser/detail',{id:shared},me)).data.id,shared);
const group = await post('/group/add',{groupName:'Recovered QA'},me);
assert.equal(group.success,true,group.msg);
const reShared = await post('/browser/share',{profileId:shared,username:credentials.username},me);
assert.equal(reShared.success,true,reShared.msg);
assert.equal((await post('/browser/recycle',{ids:[shared]},me)).data.count,1);
assert.deepEqual((await post('/browser/delete/ids',{ids:[shared],includeDeletedIds:true},me)).data.ids,[]);
assert.equal((await post('/recycle/recover',{ids:[shared],groupId:group.data.id},me)).data.count,1);
assert.deepEqual((await post('/recycle/delete',{ids:[shared]},me)).data,{ids:[],count:0});
assert.equal((await post('/browser/detail',{id:shared},member)).data.id,shared);
assert.equal((await post('/browser/recycle',{ids:[shared]},me)).data.count,1);
assert.deepEqual((await post('/recycle/delete',{ids:[shared,shared]},me)).data,{ids:[shared],count:1});
assert.equal(sql("SELECT count(*) FROM profile_shares WHERE profile_id=:'id';", {id:shared}),'0');
const a = await profile(me, 'first'), b = await profile(me, 'second'), c = await profile(other, 'unshared');
const deletePlan = await post('/browser/delete/plan',{ids:[b,c,a,b]},me);
assert.equal(deletePlan.success,true,deletePlan.msg);
assert.deepEqual(deletePlan.data.ids,[b,a]);
const recycled = await profile(me,'recycle snapshot'), restored = await profile(me,'restore during cleanup');
const later = await profile(me,'recycled later'), foreign = await profile(other,'separate recycle bin');
assert.equal((await post('/browser/event/opening',{id:restored,type:'info'},me)).success,true);
assert.equal((await post('/browser/recycle',{ids:[recycled,restored]},me)).success,false);
assert.equal((await post('/browser/event/opening',{id:restored,type:'error'},me)).success,true);
sql("ALTER TABLE profiles ADD CONSTRAINT qa_block_move CHECK (id <> :'id' OR deleted_at = '');",{id:restored});
assert.equal((await post('/browser/recycle',{ids:[recycled,restored]},me)).success,false);
assert.equal(sql("SELECT count(*) FROM profiles WHERE id IN (:'a',:'b') AND deleted_at='';",{a:recycled,b:restored}),'2');
sql('ALTER TABLE profiles DROP CONSTRAINT qa_block_move;',{});
assert.equal((await post('/browser/recycle',{ids:[recycled,restored]},me)).data.count,2);
assert.equal((await post('/browser/recycle',{ids:[foreign]},other)).data.count,1);
const planBin = (token, ids, all) => post('/recycle/delete/plan',{ids,all},token);
const commitBin = (token, versions, all) => post('/recycle/delete/commit',{versions,all},token);
assert.equal((await planBin(member,[],true)).success,false);
assert.equal((await commitBin(member,{},true)).success,false);
const recycleRole = await post('/role/edit',{id:role.data.id,roleName:'QA recycle',permissions:['browser:list','recycle:delete:all','recycle:delete:selection']},me);
assert.equal(recycleRole.success,true,recycleRole.msg);
const binMember = (await post('/auth/login',credentials)).data.token;
const binShare = await post('/browser/share',{profileId:recycled,username:credentials.username},me);
assert.equal(binShare.success,true,binShare.msg);
const sharedPlan = (await planBin(binMember,[recycled],false)).data;
assert.deepEqual(sharedPlan.ids,[recycled]);
assert.deepEqual((await planBin(binMember,[],true)).data.ids,[]);
assert.deepEqual((await commitBin(binMember,sharedPlan.versions,true)).data.ids,[]);
assert.equal((await post('/browser/share/remove',{id:binShare.data.id},me)).success,true);
assert.deepEqual((await commitBin(binMember,sharedPlan.versions,false)).data.ids,[]);
const snapshot = (await planBin(me,[],true)).data;
assert.deepEqual(snapshot.ids.slice().sort(),[recycled,restored].sort());
assert.equal((await post('/recycle/recover',{ids:[restored],groupId:group.data.id},me)).data.count,1);
assert.equal((await post('/browser/recycle',{ids:[later]},me)).data.count,1);
assert.equal((await post('/browser/recycle',{ids:[restored]},me)).data.count,1);
assert.deepEqual((await commitBin(me,snapshot.versions,true)).data,{ids:[recycled],count:1});
assert.equal((await post('/recycle/recover',{ids:[restored],groupId:group.data.id},me)).data.count,1);
const selectedPlan = (await planBin(me,[foreign,later],false)).data;
assert.deepEqual(selectedPlan.ids,[later]);
assert.deepEqual((await commitBin(me,selectedPlan.versions,false)).data.ids,[later]);
assert.deepEqual((await planBin(other,[],true)).data.ids,[foreign]);
// Exercise the normal clear-all route above the old first-page limit, in the
// disposable database only. Rows outside this team's bin must survive.
sql(`INSERT INTO profiles (id,seq,team_id,owner_id,deleted_at,fingerprint_json,created_time)
  SELECT 'recycle-qa-'||n,-n,p.team_id,p.owner_id,'qa','{}','qa'
  FROM profiles p CROSS JOIN generate_series(1,100001) n WHERE p.id=:'id';`,{id:a});
assert.equal((await post('/recycle/recover/all',{groupId:'missing-qa-group'},me)).success,false);
const recoveredAll = await post('/recycle/recover/all',{groupId:group.data.id},me);
assert.equal(recoveredAll.success,true,recoveredAll.msg);
assert.equal(recoveredAll.data.count,100001);
assert.equal(new Set(recoveredAll.data.ids).size,100001);
assert.equal(sql("SELECT count(*) FROM profiles WHERE id LIKE 'recycle-qa-%' AND deleted_at='' AND group_id=:'group';",{group:group.data.id}),'100001');
sql("UPDATE profiles SET deleted_at='qa' WHERE id LIKE 'recycle-qa-%';",{});
const emptied = await post('/recycle/delete/all',{},me);
assert.equal(emptied.success,true,emptied.msg);
assert.equal(emptied.data.count,100001);
assert.equal(new Set(emptied.data.ids).size,100001);
assert.equal((await planBin(me,[],true)).data.count,0);
assert.deepEqual((await planBin(other,[],true)).data.ids,[foreign]);
assert.equal((await post('/browser/detail',{id:restored},me)).data.id,restored);
console.log('PASS: 100001 recycled profiles recovered and purged; stale row versions and other teams preserved');
const fixture = JSON.stringify({ cookie: 'test-marker', preference: { name: '保留', flags: [1, 2] } });
const clear = ids => post('/browser/cookies/clear-batch', { ids }, me);
for (const id of [a, c]) setExtra(id, fixture);
setExtra(b, 'invalid fixture');
const planned = await post('/browser/cookies/clear-plan', { ids: [a,c,b,a] }, me);
assert.deepEqual(planned.data, { ids: [a,b], count: 2, cacheDir: null });
for (const [token, cacheDir] of [[me, '/home/first/cache'], [other, '/home/second/cache']]) {
  assert.equal((await post('/configs/save', { cacheDir }, token)).success, true);
}
assert.equal((await post('/browser/cookies/clear-plan', { ids: [a] }, me)).data.cacheDir, '/home/first/cache');
assert.equal((await post('/browser/cookies/clear-plan', { ids: [c] }, other)).data.cacheDir, '/home/second/cache');
assert.equal((await post('/configs/save', { cacheDir: '' }, me)).success, true);
assert.equal((await post('/browser/cookies/clear-plan', { ids: [a] }, me)).data.cacheDir, null);
assert.equal(extra(a), fixture);
assert.equal(extra(b), 'invalid fixture');
assert.equal((await clear([a,b])).success, false);
assert.equal(extra(a), fixture);
assert.equal(extra(b), 'invalid fixture');
setExtra(b, '');
const opening = (id, token, type) => post('/browser/event/opening', { id, type }, token);
assert.equal((await opening(b, me, 'info')).success, true);
assert.equal((await clear([a,b])).success, false);
assert.equal(extra(a), fixture);
assert.equal((await opening(b, me, 'error')).success, true);
assert.equal((await opening(c, other, 'info')).success, true);
const cleaned = await clear([b, c, a, a]);
assert.equal(cleaned.success, true, cleaned.msg);
assert.deepEqual(cleaned.data, { ids: [b, a], count: 2 });
assert.deepEqual(JSON.parse(extra(a)), { ...JSON.parse(fixture), cookie: '' });
assert.deepEqual(JSON.parse(extra(b)), { cookie: '' });
assert.equal(extra(c), fixture);
assert.deepEqual((await clear([a,b])).data, { ids: [a,b], count: 2 });
console.log('PASS: batch rollback, active window exclusion, confirmed IDs, team isolation and retry');
