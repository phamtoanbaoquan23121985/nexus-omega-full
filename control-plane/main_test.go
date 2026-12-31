package main

import (
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"testing"
)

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

func TestValidateMissingFileParam(t *testing.T) {
	req := httptest.NewRequest(http.MethodGet, "/validate", nil)
	rec := httptest.NewRecorder()
	validate(rec, req)
	if rec.Code != http.StatusBadRequest {
		t.Fatalf("validate missing param code=%d", rec.Code)
	}
}
