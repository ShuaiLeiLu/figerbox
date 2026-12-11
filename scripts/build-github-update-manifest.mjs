#!/usr/bin/env node
/**
 * Build an unsigned in-app update manifest from built MyGo installer.json manifests
 * pointing every platform/architecture artifact at a GitHub Release download URL.
 *
 * Usage:
 *   node scripts/build-github-update-manifest.mjs \
 *     --inputs-dir ./mygo-release-manifests \
 *     --repo ShuaiLeiLu/figerbox \
 *     --tag v1.0.38 \
 *     --version 1.0.38 \
 *     --channel stable \
 *     --notes "Release notes" \
 *     --out ./manifest.raw.json
 */

import fs from 'node:fs';
import path from 'node:path';

function parseArgs(argv) {
  const out = {};
  for (let i = 2; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const eq = a.indexOf('=');
      if (eq !== -1) out[a.slice(2, eq)] = a.slice(eq + 1);
      else if (i + 1 < argv.length && !argv[i + 1].startsWith('--')) out[a.slice(2)] = argv[++i];
      else out[a.slice(2)] = '1';
    }
  }
  return out;
}

function walkInstallerManifests(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) walkInstallerManifests(full, out);
    else if (entry.isFile() && entry.name === 'installer.json') out.push(full);
  }
  return out;
}

const args = parseArgs(process.argv);
const inputsDir = path.resolve(args['inputs-dir'] || '');
const repo = (args.repo || 'ShuaiLeiLu/figerbox').trim();
const tag = (args.tag || '').trim();
const version = (args.version || tag.replace(/^v/, '')).trim();
const channel = (args.channel || 'stable').trim();
const notes = args['notes-file']
  ? fs.readFileSync(path.resolve(args['notes-file']), 'utf8').trim()
  : (args.notes || `FingerBox Lite v${version}`).trim();
const outPath = path.resolve(args.out || 'manifest.raw.json');

if (!inputsDir || !tag || !/^\d+\.\d+\.\d+$/.test(version) || !/^[^/\s]+\/[^/\s]+$/.test(repo)) {
  throw new Error('Usage: --inputs-dir <dir> --repo <owner/repo> --tag <vX.Y.Z> [--version X.Y.Z] [--channel stable] [--notes ...] --out <path>');
}

const manifestFiles = walkInstallerManifests(inputsDir);
if (manifestFiles.length === 0) {
  throw new Error(`No installer.json files found under ${inputsDir}`);
}

const archMap = { x64: 'amd64', amd64: 'amd64', arm64: 'arm64' };
const kindByPlatform = { windows: 'nsis', darwin: 'dmg', linux: 'tar.gz' };
const seen = new Set();
const artifacts = [];

for (const mf of manifestFiles) {
  const data = JSON.parse(fs.readFileSync(mf, 'utf8'));
  const platform = String(data.platform || '').trim();
  const arch = archMap[String(data.architecture || '').trim()];
  const kind = kindByPlatform[platform];
  if (!platform || !arch || !kind) {
    throw new Error(`Unsupported platform/arch in ${mf}: ${data.platform}/${data.architecture}`);
  }
  if (data.version !== version) {
    throw new Error(`Manifest version mismatch in ${mf}: expected ${version}, got ${data.version}`);
  }
  const key = `${platform}/${arch}`;
  if (seen.has(key)) {
    throw new Error(`Duplicate artifact entry for ${key} (${mf})`);
  }
  seen.add(key);
  const file = String(data.file || '').trim();
  const bytes = Number(data.bytes);
  const sha256 = String(data.sha256 || '').trim().toLowerCase();
  if (!file || !Number.isSafeInteger(bytes) || bytes <= 0 || !/^[0-9a-f]{64}$/.test(sha256)) {
    throw new Error(`Invalid artifact metadata in ${mf}`);
  }
  artifacts.push({
    platform,
    arch,
    kind,
    file,
    url: `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${encodeURIComponent(file)}`,
    bytes,
    sha256,
  });
}

artifacts.sort((a, b) => `${a.platform}/${a.arch}`.localeCompare(`${b.platform}/${b.arch}`));

const manifest = {
  version,
  channel,
  publishedAt: new Date().toISOString(),
  notes,
  artifacts,
};

fs.mkdirSync(path.dirname(outPath), { recursive: true });
fs.writeFileSync(outPath, JSON.stringify(manifest, null, 2) + '\n');
console.log(`Generated GitHub update manifest v${version} with ${artifacts.length} artifacts -> ${outPath}`);
