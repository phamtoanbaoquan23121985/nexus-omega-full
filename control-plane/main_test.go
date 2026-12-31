package main

import (
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func replaceAll(s, old, new string) string { return strings.ReplaceAll(s, old, new) }

func TestHealthz(t *testing.T) {
	req := httptest.NewRequest(http.MethodGet, "/healthz", nil)
	rec := httptest.NewRecorder()
	healthz(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("healthz code=%d", rec.Code)
	}
}

func TestCapabilitiesRealBinary(t *testing.T) {
	// Real integration: requires the Rust binary built by `cargo build -p nexus-exec`.
	bin := os.Getenv("NEXUS_EXEC_BIN")
	if bin == "" {
		bin = filepath.Join("..", "target", "debug", "nexus-exec.exe")
	}
	if _, err := os.Stat(bin); err != nil {
		t.Skipf("nexus-exec binary not built (%v); run cargo build -p nexus-exec", err)
	}
	execBin = bin
	req := httptest.NewRequest(http.MethodGet, "/capabilities", nil)
	rec := httptest.NewRecorder()
	capabilities(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("capabilities code=%d body=%s", rec.Code, rec.Body.String())
	}
	body := rec.Body.String()
	for _, want := range []string{"backend_name", "pid_isolation", "identity_restriction"} {
		found := false
		for i := 0; i+len(want) <= len(body); i++ {
			if body[i:i+len(want)] == want {
				found = true
				break
			}
		}
		if !found {
			t.Fatalf("capabilities body missing %q: %s", want, body)
		}
	}
}

func TestHashAndRunRealExample(t *testing.T) {
	bin := os.Getenv("NEXUS_EXEC_BIN")
	if bin == "" {
		bin = filepath.Join("..", "target", "debug", "nexus-exec.exe")
	}
	if _, err := os.Stat(bin); err != nil {
		t.Skipf("nexus-exec binary not built (%v)", err)
	}
	execBin = bin
	example := filepath.Join("..", "examples", "minimal.ciu.json")

	rec := httptest.NewRecorder()
	hashHandler(rec, httptest.NewRequest(http.MethodGet, "/hash?file="+example, nil))
	if rec.Code != http.StatusOK || rec.Body.Len() == 0 {
		t.Fatalf("hash code=%d body=%s", rec.Code, rec.Body.String())
	}

	// Minimal example requests a memory limit the Windows backend does not
	// enforce: nexus-exec must fail closed (non-zero) and Go must not fake 200.
	rec2 := httptest.NewRecorder()
	runHandler(rec2, httptest.NewRequest(http.MethodGet, "/run?file="+example, nil))
	if rec2.Code == http.StatusOK {
		t.Fatalf("run on unsupported budget must not fake success: %s", rec2.Body.String())
	}

	// A CIU the Windows backend can actually run (no memory limit, cmd.exe):
	// spawn through the real backend must succeed end-to-end.
	raw, err := os.ReadFile(example)
	if err != nil {
		t.Fatal(err)
	}
	s := string(raw)
	s = replaceAll(s, "/bin/true", "cmd.exe")
	s = replaceAll(s, `"args": []`, `"args": ["/c", "exit /b 0"]`)
	s = replaceAll(s, `"limit": 67108864`, `"limit": null`)
	tmp := filepath.Join(t.TempDir(), "run.ciu.json")
	if err := os.WriteFile(tmp, []byte(s), 0o644); err != nil {
		t.Fatal(err)
	}
	rec3 := httptest.NewRecorder()
	runHandler(rec3, httptest.NewRequest(http.MethodGet, "/run?file="+tmp, nil))
	if rec3.Code != http.StatusOK {
		t.Fatalf("run real CIU code=%d body=%s", rec3.Code, rec3.Body.String())
	}
}

func TestValidateMissingFileParam(t *testing.T) {
	req := httptest.NewRequest(http.MethodGet, "/validate", nil)
	rec := httptest.NewRecorder()
	validate(rec, req)
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("validate missing param code=%d", rec.Code)
	}
}
