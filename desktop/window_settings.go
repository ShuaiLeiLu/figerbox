package main

import (
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
)

// These two native window choices must be available before the WebView starts.
type windowBehavior struct {
	CloseAction    string `json:"closeAction"`
	SoftwareLaunch string `json:"softwareLaunch"`
}

func (b windowBehavior) updated(cfg Settings) (windowBehavior, error) {
	switch cfg.CloseAction {
	case "":
	case "exit", "tray":
		b.CloseAction = cfg.CloseAction
	default:
		return windowBehavior{}, errors.New("无效的窗口关闭方式")
	}
	switch cfg.SoftwareLaunch {
	case "":
	case "normal", "maximized", "tray":
		b.SoftwareLaunch = cfg.SoftwareLaunch
	default:
		return windowBehavior{}, errors.New("无效的窗口启动样式")
	}
	return b, nil
}

func loadWindowBehavior(dir string) (windowBehavior, error) {
	data, err := os.ReadFile(filepath.Join(dir, "window-behavior.json"))
	if errors.Is(err, os.ErrNotExist) {
		return windowBehavior{}, nil
	}
	if err != nil {
		return windowBehavior{}, err
	}
	var saved windowBehavior
	if err := json.Unmarshal(data, &saved); err != nil {
		return windowBehavior{}, err
	}
	return (windowBehavior{}).updated(Settings{CloseAction: saved.CloseAction, SoftwareLaunch: saved.SoftwareLaunch})
}

func (b windowBehavior) save(dir string) error {
	f, err := os.CreateTemp(dir, ".window-behavior-*")
	if err != nil {
		return err
	}
	defer os.Remove(f.Name())
	if err := json.NewEncoder(f).Encode(b); err != nil {
		f.Close()
		return err
	}
	if err := f.Close(); err != nil {
		return err
	}
	return os.Rename(f.Name(), filepath.Join(dir, "window-behavior.json"))
}
