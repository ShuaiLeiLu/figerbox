#!/usr/bin/env node
/**
 * Generate clean, structured Chinese GitHub Release notes for FingerBox.
 *
 * Usage:
 *   node scripts/generate-release-notes.mjs \
 *     --tag v1.0.30 \
 *     --version 1.0.30 \
 *     --chromium 148.0.7778.215 \
 *     --assets-dir ./release-assets \
 *     --output ./release-notes.md
 */

import fs from 'node:fs';
import path from 'node:path';
import { execSync } from 'node:child_process';

function parseArgs(argv) {
  const out = {};
  for (let i = 2; i < argv.length; i++) {
    const k = argv[i];
    if (k.startsWith('--') && i + 1 < argv.length) {
      out[k.slice(2)] = argv[++i];
    }
  }
  return out;
}

function runGit(cmd) {
  try {
    return execSync(cmd, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  } catch {
    return '';
  }
}

function formatSize(bytes) {
  if (!Number.isFinite(bytes) || bytes <= 0) return '-';
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${bytes} B`;
}

function describeAsset(filename) {
  const f = filename.toLowerCase();
  if (f === 'update-manifest.json') return { platform: '客户端内更新', desc: 'Ed25519 签名更新清单（供客户端内一键更新自动拉取校验）' };
  if (f.startsWith('fingerbox-') && f.endsWith('.exe')) {
    const archLabel = f.includes('arm64') ? 'Windows (ARM64)' : 'Windows (x64)';
    return { platform: archLabel, desc: f.includes('offline') ? 'Windows 离线安装包（内置 Chromium 148 指纹内核）' : 'Windows 在线安装包（首次打开按需拉取 Chromium 指纹内核）' };
  }
  if (f.startsWith('fingerbox-') && f.endsWith('.dmg')) {
    const archLabel = f.includes('arm64') ? 'macOS (Apple Silicon)' : 'macOS (Intel x64)';
    return { platform: archLabel, desc: f.includes('offline') ? 'macOS 离线 DMG 安装镜像' : 'macOS 在线 DMG 安装镜像' };
  }
  if (f.startsWith('fingerbox-') && f.endsWith('.tar.gz') && !f.includes('docker')) {
    const archLabel = f.includes('arm64') ? 'Linux (ARM64)' : 'Linux (x64)';
    return { platform: archLabel, desc: 'Linux 便携归档（支持客户端内无感一键更新）' };
  }
  if ((f.startsWith('fingerbox-') || f.startsWith('fingerbox_')) && f.endsWith('.deb')) {
    const archLabel = f.includes('arm64') ? 'Linux (Debian / Ubuntu ARM64)' : 'Linux (Debian / Ubuntu x64)';
    return { platform: archLabel, desc: f.includes('offline') ? 'Linux 离线 DEB 系统安装包' : 'Linux 在线 DEB 系统安装包' };
  }
  if (f.endsWith('.exe')) return { platform: 'Windows (x64)', desc: 'NSIS 安装程序（内置 Chromium 148 指纹内核）' };
  if (f.includes('mac') && f.includes('arm64') && f.endsWith('.dmg')) {
    return { platform: 'macOS (Apple Silicon / M1-M4)', desc: 'DMG 安装镜像（内置 Chromium 148 指纹内核）' };
  }
  if (f.includes('mac') && f.includes('x64') && f.endsWith('.dmg')) {
    return { platform: 'macOS (Intel x64)', desc: 'DMG 安装镜像（内置 Chromium 148 指纹内核）' };
  }
  if (f.includes('mac') && f.endsWith('.dmg')) {
    return { platform: 'macOS', desc: 'DMG 安装镜像（内置 Chromium 148 指纹内核）' };
  }
  if (f.includes('mac') && f.includes('arm64') && f.endsWith('.zip')) {
    return { platform: 'macOS (Apple Silicon / M1-M4)', desc: 'ZIP 免安装压缩包' };
  }
  if (f.includes('mac') && f.includes('x64') && f.endsWith('.zip')) {
    return { platform: 'macOS (Intel x64)', desc: 'ZIP 免安装压缩包' };
  }
  if (f.includes('mac') && f.endsWith('.zip')) {
    return { platform: 'macOS', desc: 'ZIP 免安装压缩包' };
  }
  if (f.endsWith('.appimage')) return { platform: 'Linux (x86_64)', desc: 'AppImage 通用免安装版（内置 Chromium 148 指纹内核）' };
  if (f.endsWith('.deb')) return { platform: 'Linux (Debian / Ubuntu x64)', desc: 'DEB 系统安装包（内置 Chromium 148 指纹内核）' };
  if (f.includes('docker') && f.endsWith('.tar.gz')) return { platform: 'Linux Server (Docker amd64)', desc: '后端服务离线镜像归档' };
  if (f === 'sha256sums.txt') return { platform: '全平台校验', desc: '所有发布文件的 SHA-256 校验值' };
  return { platform: '通用', desc: '发布附件' };
}

function extractChangelogSection(changelogPath, version, includeHistory = false) {
  if (!fs.existsSync(changelogPath)) return '';
  const text = fs.readFileSync(changelogPath, 'utf8').replace(/\r\n/g, '\n');
  const sections = text.split(/\n(?=##\s+)/);
  const exact = sections.find((s) =>
    new RegExp(`^##\\s+\\[?v?${version.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}\\]?`, 'i').test(s.trim())
  );
  const unreleased = sections.find((s) => /^##\s+\[?Unreleased\]?/i.test(s.trim()));
  const picked = exact || unreleased || '';
  const parts = [];
  if (picked) {
    parts.push(picked.replace(/^##[^\n]*\n+/, '').replace(/\n+---\s*$/, '').trim());
  }
  if (includeHistory) {
    const history = sections.find((s) => /^##\s+历史核心能力演进汇总/.test(s.trim()));
    if (history) {
      parts.push(history.trim());
    }
  }
  return parts.filter(Boolean).join('\n\n---\n\n');
}

function collectCategorizedCommits(prevTag) {
  const range = prevTag ? `${prevTag}..HEAD` : '-n 30';
  const format = '%h%x09%s';
  const raw = prevTag
    ? runGit(`git log ${range} --no-merges --pretty=format:"${format}"`)
    : runGit(`git log -n 30 --no-merges --pretty=format:"${format}"`);
  if (!raw) return [];

  const buckets = {
    feat: { title: '✨ 新增功能', items: [] },
    fix: { title: '🐛 问题修复', items: [] },
    perf: { title: '⚡ 性能优化', items: [] },
    ui: { title: '🎨 界面与体验优化', items: [] },
    other: { title: '🔧 工程、构建与文档', items: [] },
  };

  for (const line of raw.split('\n')) {
    const trimmed = line.trim();
    if (!trimmed) continue;
    const [sha, ...rest] = trimmed.split('\t');
    const subject = rest.join('\t').trim();
    if (!subject) continue;

    const m = subject.match(/^([a-zA-Z]+)(?:\(([^)]+)\))?!?:\s*(.+)$/);
    if (m) {
      const type = m[1].toLowerCase();
      const scope = m[2] ? `**${m[2]}**: ` : '';
      const msg = `${scope}${m[3]} (\`${sha}\`)`;
      if (type === 'feat') buckets.feat.items.push(msg);
      else if (type === 'fix') buckets.fix.items.push(msg);
      else if (type === 'perf') buckets.perf.items.push(msg);
      else if (type === 'ui' || type === 'style') buckets.ui.items.push(msg);
      else buckets.other.items.push(msg);
    } else {
      buckets.other.items.push(`${subject} (\`${sha}\`)`);
    }
  }

  return Object.values(buckets).filter((b) => b.items.length > 0);
}

function main() {
  const args = parseArgs(process.argv);
  const tag = args.tag || 'v1.0.0';
  const version = args.version || tag.replace(/^v/i, '');
  const chromium = args.chromium || '148.0.7778.215';
  const assetsDir = args['assets-dir'] || '.';
  const outputPath = args.output || 'release-notes.md';
  const sha = runGit('git rev-parse --short HEAD') || process.env.GITHUB_SHA?.slice(0, 7) || 'unknown';
  const prevTag = runGit(`git describe --tags --abbrev=0 --exclude="${tag}" HEAD~1`);
  const releaseDate = new Date().toISOString().slice(0, 10);

  const changelogNotes = extractChangelogSection(path.resolve('CHANGELOG.md'), version, !prevTag);
  const commitGroups = collectCategorizedCommits(prevTag);

  const assetFiles = [];
  if (fs.existsSync(assetsDir)) {
    for (const name of fs.readdirSync(assetsDir)) {
      const full = path.join(assetsDir, name);
      try {
        const st = fs.statSync(full);
        if (st.isFile() && /\.(exe|dmg|zip|AppImage|deb|tar\.gz|txt)$/i.test(name)) {
          assetFiles.push({ name, size: st.size });
        }
      } catch {}
    }
  }
  assetFiles.sort((a, b) => a.name.localeCompare(b.name));

  const lines = [];
  lines.push(`# 智纹浏览器（FingerBox）${tag}`);
  lines.push('');
  lines.push(`> **发布日期**：${releaseDate} ｜ **内置指纹内核**：\`Chromium ${chromium}\` ｜ **提交版本**：\`${sha}\``);
  lines.push('');

  if (changelogNotes) {
    lines.push('## 📋 本版本核心优化与变更');
    lines.push('');
    lines.push(changelogNotes);
    lines.push('');
  }

  if (commitGroups.length > 0) {
    lines.push(prevTag ? `## 🔍 变更明细（对比 \`${prevTag}\`）` : '## 🔍 近期提交明细');
    lines.push('');
    for (const g of commitGroups) {
      lines.push(`### ${g.title}`);
      for (const item of g.items) {
        lines.push(`- ${item}`);
      }
      lines.push('');
    }
  }

  if (assetFiles.length > 0) {
    lines.push('## 📦 全平台安装包与产物说明');
    lines.push('');
    lines.push('| 平台 / 架构 | 文件名 | 大小 | 说明 |');
    lines.push('| :--- | :--- | ---: | :--- |');
    for (const f of assetFiles) {
      const info = describeAsset(f.name);
      lines.push(`| ${info.platform} | \`${f.name}\` | ${formatSize(f.size)} | ${info.desc} |`);
    }
    lines.push('');
  }

  lines.push('## 💡 安装与校验提示');
  lines.push('');
  lines.push('- **Windows**：下载对应架构安装包（x64 选 `*-amd64.exe`，ARM64 选 `*-arm64.exe`）直接安装；覆盖升级前请先完全退出正在运行的智纹浏览器。');
  lines.push('- **macOS**：下载对应架构 `.dmg`（Apple Silicon 选 `*-arm64.dmg`，Intel 选 `*-amd64.dmg`）拖入「应用程序」文件夹。因未使用商业 Apple 开发者证书签名，首次打开若提示「已损坏」或「无法验证开发者」，在终端执行以下命令即可正常启动：');
  lines.push('  ```bash');
  lines.push('  xattr -cr "/Applications/FingerBox.app"');
  lines.push('  ```');
  lines.push('- **Linux（x64 / ARM64）**：');
  lines.push('  - `DEB`（Ubuntu/Debian）：`sudo apt install ./fingerbox_*_amd64.deb`（ARM64 选 `*_arm64.deb`）');
  lines.push('  - `tar.gz`（便携版，支持客户端内一键更新）：解压后直接运行目录中的可执行文件');
  lines.push('  - 注：Linux ARM64 上游暂未提供预编译 C++ 指纹内核包，启动后请在「内核配置」中选择本机安装的 ARM64 Chromium / 自编译指纹内核路径。');
  lines.push('- **完整性校验**：下载后可对照 `SHA256SUMS.txt` 核验各安装包 SHA-256 哈希值。');
  lines.push('');

  fs.writeFileSync(outputPath, lines.join('\n'), 'utf8');
  console.log(`Generated release notes -> ${outputPath} (${lines.length} lines)`);
}

main();
