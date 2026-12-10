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
	relaunchBlock := fmt.Sprintf("[void][System.Diagnostics.Process]::Start(%s)", ps(exePath))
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
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $installer
    $psi.Arguments = "/S /D=$installDir"
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $p = [System.Diagnostics.Process]::Start($psi)
    if ($null -eq $p) {
        throw '无法启动更新安装程序'
    }
    $p.WaitForExit()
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
	// CREATE_NO_WINDOW (0x08000000) | CREATE_NEW_PROCESS_GROUP (0x00000200)
	cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true, CreationFlags: 0x08000200}
	var logFile *os.File
	if errLogPath != "" {
		logPath := filepath.Join(filepath.Dir(errLogPath), "updater-helper.log")
		if lf, lfErr := os.Create(logPath); lfErr == nil {
			logFile = lf
			cmd.Stdout = lf
			cmd.Stderr = lf
		}
	}
	if err := cmd.Start(); err != nil {
		if logFile != nil {
			_ = logFile.Close()
		}
		_ = os.Remove(scriptPath)
		return err
	}
	if logFile != nil {
		_ = logFile.Close()
	}
	return cmd.Process.Release()
}
