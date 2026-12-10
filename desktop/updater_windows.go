//go:build windows

package main

import (
	"errors"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
)

func launchPlatformUpdater(stagedPath, kind, installDir, exePath string, pid int, errLogPath string) error {
	if kind != "nsis" {
		return fmt.Errorf("Windows 暂不支持的更新包类型：%s", kind)
	}
	if installDir == "" || exePath == "" {
		return errors.New("无法定位当前客户端安装路径")
	}
	// Verify write access to installDir before quitting so permission errors leave app running.
	probe, err := os.CreateTemp(installDir, ".fingerbox-update-probe-*")
	if err != nil {
		return fmt.Errorf("当前安装目录不可写（%s），无法静默更新：%v", installDir, err)
	}
	probeName := probe.Name()
	_ = probe.Close()
	_ = os.Remove(probeName)

	relaunch := os.Getenv("FINGERBOX_UPDATE_NO_RELAUNCH") != "1"
	ps := func(s string) string { return "'" + strings.ReplaceAll(s, "'", "''") + "'" }
	relaunchBlock := fmt.Sprintf("Start-Process -FilePath %s", ps(exePath))
	if !relaunch {
		relaunchBlock = "# relaunch suppressed by FINGERBOX_UPDATE_NO_RELAUNCH"
	}

	script := fmt.Sprintf(`$ErrorActionPreference = 'Stop'
$targetPid = %d
$installer = %s
$installDir = %s
$errLog = %s
$deadline = (Get-Date).AddSeconds(30)
while ((Get-Date) -lt $deadline) {
    if (!(Get-Process -Id $targetPid -ErrorAction SilentlyContinue)) { break }
    Start-Sleep -Milliseconds 250
}
try {
    # NSIS requires /D as the last argument without quotes even when paths contain spaces.
    $p = Start-Process -FilePath $installer -ArgumentList "/S /D=$installDir" -WindowStyle Hidden -Wait -PassThru
    if ($p.ExitCode -ne 0) {
        [IO.File]::WriteAllText($errLog, "安装程序返回错误码 $($p.ExitCode)", [Text.UTF8Encoding]::new($false))
        exit $p.ExitCode
    }
    %s
} catch {
    [IO.File]::WriteAllText($errLog, $_.Exception.Message, [Text.UTF8Encoding]::new($false))
    exit 1
} finally {
    Remove-Item -LiteralPath $MyInvocation.MyCommand.Path -Force -ErrorAction SilentlyContinue
}
`, pid, ps(stagedPath), ps(installDir), ps(errLogPath), relaunchBlock)

	f, err := os.CreateTemp("", "fingerbox-updater-*.ps1")
	if err != nil {
		return err
	}
	scriptPath := f.Name()
	// Windows PowerShell 5.1 requires a UTF-8 BOM to parse UTF-8 paths and Chinese text safely.
	if _, err := f.WriteString("\xef\xbb\xbf" + script); err != nil {
		_ = f.Close()
		_ = os.Remove(scriptPath)
		return err
	}
	if err := f.Close(); err != nil {
		_ = os.Remove(scriptPath)
		return err
	}

	powershell := filepath.Join(os.Getenv("SystemRoot"), "System32", "WindowsPowerShell", "v1.0", "powershell.exe")
	if _, err := os.Stat(powershell); err != nil {
		powershell = "powershell.exe"
	}
	cmd := exec.Command(powershell, "-NoLogo", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", scriptPath)
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true, CreationFlags: 0x00000008 /* DETACHED_PROCESS */}
	if err := cmd.Start(); err != nil {
		_ = os.Remove(scriptPath)
		return err
	}
	return cmd.Process.Release()
}
