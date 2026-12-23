package main

import (
	"strings"
	"testing"
)

func TestRuntimeImports(t *testing.T) {
	const file = "fingerbox-host.exe"
	system := []string{"ExitProcess:KERNEL32.dll", "malloc:api-ms-win-crt-heap-l1-1-0.dll", "free:ucrtbase.dll"}
	if err := checkSymbols(file, system); err != nil {
		t.Fatal(err)
	}
	for _, dll := range []string{"VCRUNTIME140.dll", "vcruntime140_1.DLL", "MSVCP140_ATOMIC_WAIT.dll", "concrt140.dll", "MSVCR120D.dll"} {
		err := checkSymbols(file, append(system, "fn:"+dll))
		if err == nil || !strings.Contains(err.Error(), dll) {
			t.Errorf("expected error naming %s, got %v", dll, err)
		}
	}
	for _, imports := range [][]string{nil, {"fn:"}} {
		if err := checkSymbols(file, imports); err == nil {
			t.Errorf("accepted unreadable imports %q", imports)
		}
	}
}
