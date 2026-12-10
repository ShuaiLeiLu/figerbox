package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"
)

func TestWindowSettingsSurvivePartialUpdatesAndRestart(t *testing.T) {
	dir := t.TempDir()
	initial, err := loadWindowBehavior(dir)
	if err != nil || initial != (windowBehavior{}) {
		t.Fatal("unexpected first launch settings", initial, err)
	}
	tray, err := initial.updated(Settings{SoftwareLaunch: "tray", CloseAction: "tray"})
	if err != nil {
		t.Fatal(err)
	}
	if err := tray.save(dir); err != nil {
		t.Fatal(err)
	}
	loaded, err := loadWindowBehavior(dir)
	if err != nil || loaded != tray {
		t.Fatal("saved tray settings lost", err)
	}
	next, err := loaded.updated(Settings{SoftwareLaunch: "maximized"})
	if err != nil || next.CloseAction != "tray" {
		t.Fatal("partial update lost close action", err)
	}
	if err := next.save(dir); err != nil {
		t.Fatal(err)
	}
	if _, err := next.updated(Settings{CloseAction: "unsupported"}); err == nil {
		t.Fatal("invalid close action accepted")
	}
	restarted, err := loadWindowBehavior(dir)
	if err != nil || restarted != next {
		t.Fatal("unexpected restart settings", err)
	}
	if err := os.WriteFile(filepath.Join(dir, "window-behavior.json"), []byte(`{"softwareLaunch":"tray",`), 0600); err != nil {
		t.Fatal(err)
	}
	restarted, err = loadWindowBehavior(dir)
	if err == nil || restarted != (windowBehavior{}) {
		t.Fatal("invalid file hid the window")
	}
}

func TestCacheDirectoryBelongsToTheCurrentSession(t *testing.T) {
	// Keep the test independent of any diagnostic listener on the developer PC.
	t.Setenv(localAPIPortEnv, "0")
	s := &Shell{}
	change := func(token string) {
		t.Helper()
		if ok, err := s.SetAuthToken(token); !ok || err != nil {
			t.Fatalf("setting session failed: %v", err)
		}
	}
	change("first")
	s.chosenCacheDir = "selected directory"
	generation := s.authGeneration
	change("first")
	if s.chosenCacheDir == "" || s.authGeneration != generation {
		t.Fatal("refreshing the same session lost the chosen directory")
	}
	change("second")
	if s.chosenCacheDir != "" || s.authGeneration == generation {
		t.Fatal("a different session inherited the chosen directory")
	}
	s.chosenCacheDir = "second directory"
	change("")
	if s.chosenCacheDir != "" {
		t.Fatal("logging out retained the chosen directory")
	}
}

func TestCloseDuringRequest(t *testing.T) {
	const helper = "FINGERBOX_TEST_STALLED_HOST"
	if os.Getenv(helper) == "1" {
		if _, err := bufio.NewReader(os.Stdin).ReadBytes('\n'); err != nil {
			os.Exit(2)
		}
		fmt.Fprintln(os.Stderr, "received")
		time.Sleep(time.Minute)
		os.Exit(1)
	}

	cmd := exec.Command(os.Args[0], "-test.run=^TestCloseDuringRequest$")
	cmd.Env = append(os.Environ(), helper+"=1")
	input, err := cmd.StdinPipe()
	if err != nil {
		t.Fatal(err)
	}
	output, err := cmd.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	ready, err := cmd.StderrPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := cmd.Start(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = cmd.Process.Kill() })
	h := hostClient{cmd: cmd, input: input, replies: json.NewDecoder(output)}
	results := make(chan error, 2)
	invoke := func() {
		_, err := h.invoke("fetchStoreExtension", nil)
		results <- err
	}
	go invoke()
	line, err := bufio.NewReader(ready).ReadString('\n')
	if err != nil || line != "received\n" {
		t.Fatalf("helper readiness %q, %v", line, err)
	}
	go invoke()
	done := make(chan struct{})
	go func() {
		h.close()
		close(done)
	}()
	select {
	case <-done:
	case <-time.After(hostShutdownGrace + 5*time.Second):
		t.Fatal("shutdown blocked on active request")
	}
	for range 2 {
		if err := <-results; err == nil {
			t.Fatal("request succeeded during shutdown")
		}
	}
	if h.serial != 1 || h.cmd != nil || cmd.ProcessState == nil {
		t.Fatal("expected one request and a reaped child")
	}
}
