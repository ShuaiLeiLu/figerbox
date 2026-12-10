package main

import (
	"fmt"
	"os/exec"
	"syscall"
	"time"

	"github.com/egoist/mygo"
	"golang.org/x/sys/windows"
)

func configureChild(cmd *exec.Cmd) { cmd.SysProcAttr = &syscall.SysProcAttr{HideWindow: true} }

func bindTrayActivation(tray *mygo.Tray, show func()) {
	getDoubleClickTime := windows.NewLazySystemDLL("user32.dll").NewProc("GetDoubleClickTime")
	var first time.Time
	// MyGo delivers one activation per left-button release on Windows.
	tray.OnClick(func() {
		now := time.Now()
		ms, _, _ := getDoubleClickTime.Call()
		if !first.IsZero() && now.Sub(first) <= time.Duration(ms)*time.Millisecond {
			first = time.Time{}
			show()
			return
		}
		first = now
	})
	tray.OnRightClick(func() { first = time.Time{} })
}

func osRelease() string {
	version := windows.RtlGetVersion()
	return fmt.Sprintf("%d.%d.%d", version.MajorVersion, version.MinorVersion, version.BuildNumber)
}
