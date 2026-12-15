//go:build !windows

package main

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"strings"
	"syscall"
)

func launchPlatformUpdater(stagedPath, kind, installDir, exePath string, pid int, errLogPath string) error {
	if installDir == "" || exePath == "" {
		return errors.New("无法定位当前客户端安装路径")
	}
	if runtime.GOOS == "darwin" {
		return launchDarwinUpdater(stagedPath, kind, exePath, pid, errLogPath)
	}
	return launchLinuxUpdater(stagedPath, kind, installDir, exePath, pid, errLogPath)
}

func launchLinuxUpdater(stagedPath, kind, installDir, exePath string, pid int, errLogPath string) error {
	if kind != "tar.gz" && kind != "deb" {
		return fmt.Errorf("Linux 暂不支持的更新包类型：%s", kind)
	}
	if kind == "deb" {
		if _, err := exec.LookPath("pkexec"); err != nil {
			return errors.New("安装 .deb 更新包需要管理员权限（pkexec），或请使用便携 tar.gz 更新通道")
		}
		relaunchCmd := fmt.Sprintf("nohup %s >/dev/null 2>&1 &", shQuote(exePath))
		if os.Getenv("FINGERBOX_UPDATE_NO_RELAUNCH") == "1" {
			relaunchCmd = ":"
		}
		script := fmt.Sprintf(`#!/usr/bin/env bash
set -euo pipefail
PID=%d
DEB=%s
ERRLOG=%s
for _ in $(seq 1 120); do
  kill -0 "$PID" 2>/dev/null || break
  sleep 0.25
done
if ! pkexec dpkg -i "$DEB"; then
  printf 'dpkg 安装更新失败，已保留原版本\n' > "$ERRLOG"
  exit 1
fi
%s
`, pid, shQuote(stagedPath), shQuote(errLogPath), relaunchCmd)
		return spawnDetachedBash(script)
	}

	// Verify write permission to installDir parent BEFORE quitting the running app!
	parentDir := filepath.Dir(installDir)
	probe, err := os.CreateTemp(parentDir, ".fingerbox-update-probe-*")
	if err != nil {
		return fmt.Errorf("当前安装目录不可写（%s），无法就地更新：%v", installDir, err)
	}
	probeName := probe.Name()
	_ = probe.Close()
	_ = os.Remove(probeName)

	// Pre-extract and verify archive contents before quitting so corrupt archives never touch installDir.
	stageExtract, err := os.MkdirTemp(parentDir, ".fingerbox-update-stage-*")
	if err != nil {
		return fmt.Errorf("无法准备更新解压目录：%v", err)
	}
	if out, err := exec.Command("tar", "-xzf", stagedPath, "-C", stageExtract).CombinedOutput(); err != nil {
		_ = os.RemoveAll(stageExtract)
		return fmt.Errorf("解压更新包失败：%v (%s)", err, strings.TrimSpace(string(out)))
	}
	// Support both flat archive and single top-level directory archive.
	sourceDir := stageExtract
	entries, err := os.ReadDir(stageExtract)
	if err != nil || len(entries) == 0 {
		_ = os.RemoveAll(stageExtract)
		return errors.New("更新包内容为空")
	}
	if len(entries) == 1 && entries[0].IsDir() {
		sourceDir = filepath.Join(stageExtract, entries[0].Name())
	}
	exeName := filepath.Base(exePath)
	newExe := filepath.Join(sourceDir, exeName)
	if info, err := os.Stat(newExe); err != nil || !info.Mode().IsRegular() || info.Mode()&0o111 == 0 {
		_ = os.RemoveAll(stageExtract)
		return fmt.Errorf("更新包中缺少可执行文件 %s", exeName)
	}

	backupDir := filepath.Join(parentDir, "."+filepath.Base(installDir)+".update-backup")
	relaunch := os.Getenv("FINGERBOX_UPDATE_NO_RELAUNCH") != "1"
	relaunchCmd := fmt.Sprintf("nohup %s >/dev/null 2>&1 &", shQuote(exePath))
	if !relaunch {
		relaunchCmd = ":"
	}
	script := fmt.Sprintf(`#!/usr/bin/env bash
set -euo pipefail
PID=%d
INSTALL=%s
SOURCE=%s
STAGE=%s
BACKUP=%s
ERRLOG=%s
cleanup() { rm -rf -- "$STAGE"; }
trap cleanup EXIT
for _ in $(seq 1 120); do
  kill -0 "$PID" 2>/dev/null || break
  sleep 0.25
done
rm -rf -- "$BACKUP"
if ! mv "$INSTALL" "$BACKUP"; then
  printf '无法备份旧版本目录，已保留原版本\n' > "$ERRLOG"
  exit 1
fi
if ! mv "$SOURCE" "$INSTALL"; then
  mv "$BACKUP" "$INSTALL" || true
  printf '无法替换为新版本目录，已自动恢复旧版本\n' > "$ERRLOG"
  exit 1
fi
rm -rf -- "$BACKUP"
%s
`, pid, shQuote(installDir), shQuote(sourceDir), shQuote(stageExtract), shQuote(backupDir), shQuote(errLogPath), relaunchCmd)
	if err := spawnDetachedBash(script); err != nil {
		_ = os.RemoveAll(stageExtract)
		return err
	}
	return nil
}

func launchDarwinUpdater(stagedPath, kind, exePath string, pid int, errLogPath string) error {
	if kind != "dmg" && kind != "tar.gz" {
		return fmt.Errorf("macOS 暂不支持的更新包类型：%s", kind)
	}
	// Locate enclosing .app bundle: .../FingerBox.app/Contents/MacOS/<bin>
	appBundle := exePath
	for i := 0; i < 4; i++ {
		if strings.HasSuffix(appBundle, ".app") {
			break
		}
		appBundle = filepath.Dir(appBundle)
	}
	if !strings.HasSuffix(appBundle, ".app") {
		// Fallback to portable directory replacement (e.g. non-bundle test layout)
		return launchLinuxUpdater(stagedPath, kind, filepath.Dir(exePath), exePath, pid, errLogPath)
	}
	parentDir := filepath.Dir(appBundle)
	probe, err := os.CreateTemp(parentDir, ".fingerbox-update-probe-*")
	if err != nil {
		return fmt.Errorf("应用所在目录不可写（%s），无法就地更新：%v", parentDir, err)
	}
	probeName := probe.Name()
	_ = probe.Close()
	_ = os.Remove(probeName)

	relaunchCmd := fmt.Sprintf("open -n %s", shQuote(appBundle))
	if os.Getenv("FINGERBOX_UPDATE_NO_RELAUNCH") == "1" {
		relaunchCmd = ":"
	}
	backupApp := filepath.Join(parentDir, "."+filepath.Base(appBundle)+".update-backup")
	script := fmt.Sprintf(`#!/usr/bin/env bash
set -euo pipefail
PID=%d
DMG=%s
APP=%s
BACKUP=%s
ERRLOG=%s
PARENT=%s
MNT=$(mktemp -d)
STAGE=$(mktemp -d "$PARENT/.fingerbox-update-stage.XXXXXX")
cleanup() {
  hdiutil detach "$MNT" >/dev/null 2>&1 || true
  rm -rf -- "$MNT" "$STAGE"
}
trap cleanup EXIT
if ! hdiutil attach -readonly -nobrowse -mountpoint "$MNT" "$DMG" >/dev/null; then
  printf '无法挂载更新镜像，已保留旧版本\n' > "$ERRLOG"
  exit 1
fi
SRC=$(find "$MNT" -maxdepth 1 -name '*.app' -type d | head -n 1)
if [[ -z "$SRC" ]]; then
  printf '更新镜像中未找到应用程序包\n' > "$ERRLOG"
  exit 1
fi
ditto "$SRC" "$STAGE/new.app"
for _ in $(seq 1 120); do
  kill -0 "$PID" 2>/dev/null || break
  sleep 0.25
done
rm -rf -- "$BACKUP"
if ! mv "$APP" "$BACKUP"; then
  printf '无法备份旧版本应用，已保留原版本\n' > "$ERRLOG"
  exit 1
fi
if ! mv "$STAGE/new.app" "$APP"; then
  mv "$BACKUP" "$APP" || true
  printf '替换为新版本失败，已恢复旧版本\n' > "$ERRLOG"
  exit 1
fi
rm -rf -- "$BACKUP"
%s
`, pid, shQuote(stagedPath), shQuote(appBundle), shQuote(backupApp), shQuote(errLogPath), shQuote(parentDir), relaunchCmd)
	return spawnDetachedBash(script)
}

func spawnDetachedBash(script string) error {
	f, err := os.CreateTemp("", "fingerbox-updater-*.sh")
	if err != nil {
		return err
	}
	scriptPath := f.Name()
	if _, err := f.WriteString(script + "\nrm -f -- " + shQuote(scriptPath) + "\n"); err != nil {
		_ = f.Close()
		_ = os.Remove(scriptPath)
		return err
	}
	if err := f.Chmod(0o700); err != nil {
		_ = f.Close()
		_ = os.Remove(scriptPath)
		return err
	}
	if err := f.Close(); err != nil {
		_ = os.Remove(scriptPath)
		return err
	}
	cmd := exec.Command("/bin/bash", scriptPath)
	cmd.Stdin = nil
	cmd.Stdout = nil
	cmd.Stderr = nil
	cmd.SysProcAttr = &syscall.SysProcAttr{Setsid: true}
	if err := cmd.Start(); err != nil {
		_ = os.Remove(scriptPath)
		return err
	}
	return cmd.Process.Release()
}

func shQuote(s string) string {
	return "'" + strings.ReplaceAll(s, "'", `'\''`) + "'"
}
