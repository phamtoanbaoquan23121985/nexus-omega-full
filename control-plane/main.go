// NEXUS Ω Go control plane (minimal, Phase 6 slice).
//
// Real API-to-runtime integration: handlers execute the Rust `nexus-exec`
// binary and relay its actual output/exit codes. No mock data.
//
// Endpoints:
//   GET /healthz        -> {"status":"ok"}
//   GET /capabilities   -> JSON from `nexus-exec capabilities`
//   GET /validate?file= -> runs `nexus-exec validate <file>`; 200 ok, 400 invalid, 502 runtime missing
package main

import (
	"encoding/json"
	"fmt"
	"log"
	"net/http"
	"os"
	"os/exec"
	"strings"
	"time"
)

var execBin string

func runNexus(args ...string) (string, int, error) {
	cmd := exec.Command(execBin, args...)
	out, err := cmd.CombinedOutput()
	code := 0
	if err != nil {
		if ee, ok := err.(*exec.ExitError); ok {
			code = ee.ExitCode()
		} else {
			return "", -1, err
		}
	}
	return strings.TrimSpace(string(out)), code, nil
}

func writeJSON(w http.ResponseWriter, status int, v any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(v)
}

func healthz(w http.ResponseWriter, r *http.Request) {
	writeJSON(w, http.StatusOK, map[string]any{"status": "ok", "time": time.Now().UTC().Format(time.RFC3339)})
}

func capabilities(w http.ResponseWriter, r *http.Request) {
	out, code, err := runNexus("capabilities")
	if err != nil || code != 0 {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": fmt.Sprintf("nexus-exec capabilities failed code=%d err=%v", code, err), "output": out})
		return
	}
	var caps json.RawMessage = json.RawMessage(out)
	writeJSON(w, http.StatusOK, caps)
}

func validate(w http.ResponseWriter, r *http.Request) {
	file := r.URL.Query().Get("file")
	if file == "" {
		writeJSON(w, http.StatusBadRequest, map[string]any{"error": "missing file parameter"})
		return
	}
	out, code, err := runNexus("validate", file)
	if err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": err.Error()})
		return
	}
	if code != 0 {
		writeJSON(w, http.StatusBadRequest, map[string]any{"valid": false, "exit_code": code, "output": out})
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"valid": true, "output": out})
}

func main() {
	execBin = os.Getenv("NEXUS_EXEC_BIN")
	if execBin == "" {
		execBin = "../target/debug/nexus-exec.exe"
	}
	mux := http.NewServeMux()
	mux.HandleFunc("/healthz", healthz)
	mux.HandleFunc("/capabilities", capabilities)
	mux.HandleFunc("/validate", validate)
	addr := ":8080"
	if v := os.Getenv("PORT"); v != "" {
		addr = ":" + v
	}
	log.Printf("nexus control-plane listening on %s (nexus-exec=%s)", addr, execBin)
	log.Fatal(http.ListenAndServe(addr, mux))
}
