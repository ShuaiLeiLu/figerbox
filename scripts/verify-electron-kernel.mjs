import { execFileSync } from 'node:child_process';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { verifyKernelTree } from './verified-kernel-tree.mjs';

const version = JSON.parse(await fs.readFile('package.json','utf8')).version;
const installer = path.resolve(process.argv[2] || `release/FingerBox-Setup-${version}-x64.exe`);
const entry = JSON.parse(await fs.readFile('config/kernel-catalog.json','utf8')).find(item=>item.major==='148');
const installed = path.join(process.env.ProgramFiles,'7-Zip','7z.exe');
const sevenZip = await fs.access(installed).then(()=>installed,()=>'7z');
const root = await fs.mkdtemp(path.join(os.tmpdir(),'fingerbox-electron-kernel-qa-'));
try {
  const flags = ['x','-y','-bso0','-bsp0','-o'+root];
  execFileSync(sevenZip,[...flags,installer,'$PLUGINSDIR/app-64.7z']);
  execFileSync(sevenZip,[...flags,path.join(root,'$PLUGINSDIR','app-64.7z'),'resources/runtime/chrome-bin/148/*']);
  await verifyKernelTree(path.join(root,'resources','runtime','chrome-bin','148'),entry);
  console.log('PASS: Electron installer contains the verified 148 runtime without local logs');
} finally {
  await fs.rm(root,{recursive:true,force:true,maxRetries:5,retryDelay:200});
}
