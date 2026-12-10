import { createHash } from 'node:crypto';
import { createReadStream } from 'node:fs';
import { cp, lstat, readdir } from 'node:fs/promises';
import path from 'node:path';

// Hash sorted [archive-relative path, SHA-256] pairs. Empty directories do
// not affect the digest; a link or special file is never a runtime resource.
export async function kernelTreeDigest(root) {
  const files = [];
  async function visit(directory, prefix) {
    for (const entry of await readdir(directory,{withFileTypes:true})) {
      const name = prefix + entry.name;
      const file = path.join(directory,entry.name);
      if (entry.isDirectory()) {
        await visit(file,name+'/');
      } else if (entry.isFile()) {
        const hash = createHash('sha256');
        for await (const bytes of createReadStream(file)) hash.update(bytes);
        files.push([name,hash.digest('hex')]);
      } else {
        throw new Error('内核目录包含链接或特殊文件：'+name);
      }
    }
  }
  if (!(await lstat(root)).isDirectory()) throw new Error('内核根目录无效');
  await visit(root,'');
  files.sort(([a],[b]) => a < b ? -1 : a > b ? 1 : 0);
  return createHash('sha256').update(JSON.stringify(files)).digest('hex');
}

async function payloadRoot(source, entry) {
  const wrapper = path.basename(new URL(entry.url).pathname,'.zip');
  if (!(await lstat(source)).isDirectory()) throw new Error('内核根目录无效');
  const entries = await readdir(source,{withFileTypes:true});
  const wrapped = entries.length === 1 && entries[0].name === wrapper && entries[0].isDirectory();
  return wrapped ? path.join(source,wrapper) : source;
}

export async function verifyKernelTree(directory, entry) {
  const expected = entry.treeSha256?.win32;
  if (!/^[a-f0-9]{64}$/.test(expected ?? '')) throw new Error('缺少已解压内核的可信摘要');
  const digest = await kernelTreeDigest(await payloadRoot(directory,entry));
  if (digest !== expected) throw new Error('离线内核文件清单或内容与已验证的发行归档不一致');
}

export async function copyVerifiedKernel(source, destination, entry) {
  const runtimeLog = path.join(await payloadRoot(source,entry),'debug.log');
  await cp(source,destination,{recursive:true,force:false,errorOnExist:true,filter:async file => {
    const meta = await lstat(file);
    if (!meta.isDirectory() && !meta.isFile()) throw new Error('内核目录包含链接或特殊文件：'+path.basename(file));
    return !(meta.isFile() && file === runtimeLog);
  }});
  // Check the private staging copy, which is what MyGo will actually embed.
  await verifyKernelTree(destination,entry);
}
