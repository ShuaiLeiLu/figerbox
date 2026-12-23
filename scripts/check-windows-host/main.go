// Check the exact sidecar staged for the Windows installer. A launch alone
// would miss a dynamic CRT dependency on a build machine with Visual Studio.
package main

import (
	"context"
	"debug/pe"
	"encoding/json"
	"fmt"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strings"
	"time"
)

var redistributable = regexp.MustCompile(`(?i)^(vcruntime|msvcp|msvcr|concrt|vcomp)[0-9].*\.dll$`)

func checkImports(file, arch string) error {
	f, err := pe.Open(file)
	if err != nil {
		return err
	}
	defer f.Close()
	want := map[string]uint16{"amd64": pe.IMAGE_FILE_MACHINE_AMD64, "arm64": pe.IMAGE_FILE_MACHINE_ARM64}[arch]
	if want == 0 || f.Machine != want {
		return fmt.Errorf("expected Windows %s, got PE machine %#x", arch, f.Machine)
	}
	symbols, err := f.ImportedSymbols()
	if err != nil {
		return err
	}
	return checkSymbols(file, symbols)
}

func checkSymbols(file string, symbols []string) error {
	if len(symbols) == 0 {
		return fmt.Errorf("no PE imports found in %s", file)
	}
	for _, symbol := range symbols {
		_, dll, _ := strings.Cut(symbol, ":")
		if dll == "" {
			return fmt.Errorf("unresolved DLL for %q", symbol)
		}
		if redistributable.MatchString(dll) {
			return fmt.Errorf("%s imports %s, rebuild with +crt-static", file, dll)
		}
	}
	return nil
}

func probe(file, resources string) error {
	data, err := os.MkdirTemp("", "fingerbox-host-check-")
	if err != nil {
		return err
	}
	defer os.RemoveAll(data)
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, file)
	cmd.Dir = data
	cmd.Env = append(os.Environ(), "FINGERBOX_DATA_DIR="+data, "FINGERBOX_RESOURCES_DIR="+resources,
		"FINGERBOX_BACKEND_URL=", "FINGERBOX_LOCAL_API_PORT=0")
	cmd.Stdin = strings.NewReader(`{"id":"probe","method":"getLocalApiStatus"}` + "\n")
	cmd.Stderr = os.Stderr
	out, err := cmd.Output()
	if err != nil {
		return fmt.Errorf("startup probe: %w", err)
	}
	var reply struct {
		ID     string
		Result struct{ Error string }
	}
	if err := json.Unmarshal(out, &reply); err != nil || reply.ID != "probe" || reply.Result.Error != "DISABLED" {
		return fmt.Errorf("unexpected getLocalApiStatus response: %q", out)
	}
	return nil
}

func main() {
	if len(os.Args) != 3 {
		log.Fatal("usage: check-windows-host <amd64|arm64> <resources>")
	}
	arch, resources := os.Args[1], os.Args[2]
	file := filepath.Join(resources, "bin", "fingerbox-host.exe")
	if err := checkImports(file, arch); err != nil {
		log.Fatal(err)
	}
	if err := probe(file, resources); err != nil {
		log.Fatal(err)
	}
	fmt.Printf("fingerbox-host.exe (%s): no VC++ runtime imports, startup probe passed\n", arch)
}
