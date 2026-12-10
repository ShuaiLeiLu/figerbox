//go:build !windows

package main

import (
	"os/exec"
	"strings"

	"github.com/egoist/mygo"
)

func configureChild(cmd *exec.Cmd) {}

func bindTrayActivation(tray *mygo.Tray, show func()) { tray.OnClick(show) }

func osRelease() string {
	release, err := exec.Command("uname", "-r").Output()
	if err != nil {
		return ""
	}
	return strings.TrimSpace(string(release))
}
