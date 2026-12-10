const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const os = require('node:os');
const { execFileSync } = require('node:child_process');

async function checkFileLoader(root) {
  const { app, BrowserWindow, session } = require('electron');
  app.setPath('userData', path.join(root, 'user'));
  await app.whenReady();
  session.defaultSession.webRequest.onBeforeRequest({ urls: ['http://*/*', 'https://*/*'] }, (_request, done) => done({ cancel: true }));
  const window = new BrowserWindow({ show: false, webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false } });
  try {
    const dir = path.join(root, 'renderer.asar');
    await window.loadFile(path.join(dir, 'index.html'));
    const evaluate = code => window.webContents.executeJavaScript(code);
    const until = Date.now() + 5000;
    while (!(await evaluate("Boolean(document.getElementById('login-password'))"))) {
      assert.ok(Date.now()<until, 'Electron login form did not render');
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    const manifest = JSON.parse(fs.readFileSync(path.join(dir, '.vite','manifest.json')));
    const startup = new Set();
    function includeStatic(key) {
      if (startup.has(key)) return;
      startup.add(key);
      for (const dep of manifest[key].imports || []) includeStatic(dep);
    }
    includeStatic('index.html');
    const scripts = Object.keys(manifest).filter(k=>manifest[k].file.endsWith('.js'));
    const bytes = keys => keys.reduce((n,k)=>n+fs.statSync(path.join(dir,manifest[k].file)).size,0);
    console.log('Renderer JavaScript bytes:',{login:bytes([...startup]),total:bytes(scripts)});
    const pages = Object.entries(manifest).filter(([key]) => key.startsWith('src/pages/'));
    assert.equal(pages.length, 11);
    const initial = await evaluate("performance.getEntriesByType('resource').map(e=>new URL(e.name).pathname.split('/').pop())");
    for (const [key, chunk] of pages) {
      assert.ok(!initial.includes(path.basename(chunk.file)), 'login requested '+key);
      const pageName = path.basename(key,'.tsx');
      const actual = await evaluate(`import(new URL(${JSON.stringify(chunk.file)}, location.href).href).then(m=>typeof m[${JSON.stringify(pageName)}])`);
      assert.equal(actual, 'function', key);
    }
    console.log('PASS: Electron loaded the login form and all 11 page chunks from a local ASAR');
  } finally {
    window.destroy();
  }
}

async function run() {
  if (process.versions.electron) {
    const { app } = require('electron');
    try { await checkFileLoader(process.env.FINGERBOX_QA_RENDERER_ROOT); app.exit(0); }
    catch (error) { console.error(error); app.exit(1); }
    return;
  }
  const root = fs.mkdtempSync(path.join(os.tmpdir(),'fingerbox-renderer-qa-'));
  try {
    const dist = path.join(root,'dist');
    execFileSync(process.execPath,['node_modules/vite/bin/vite.js','build','--mode','release','--manifest','--outDir',dist],{stdio:'inherit'});
    await require('@electron/asar').createPackage(dist,path.join(root,'renderer.asar'));
    execFileSync(require('electron'),[__filename,'--user-data-dir='+path.join(root,'user')],{
      env:{...process.env,FINGERBOX_QA_RENDERER_ROOT:root},stdio:'inherit',windowsHide:true,timeout:30000,
    });
  } finally {
    fs.rmSync(root,{recursive:true,force:true,maxRetries:5,retryDelay:200});
  }
}

run().catch(error=>{console.error(error);process.exitCode=1;});
