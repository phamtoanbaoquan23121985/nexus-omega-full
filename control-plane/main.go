// NEXUS Ω Go control plane (minimal, Phase 6 slice).
//
// Real API-to-runtime integration: handlers execute the Rust `nexus-exec`
// binary and relay its actual output/exit codes. No mock data.
//
// Endpoints:
//   GET /healthz        -> {"status":"ok"}
//   GET /capabilities   -> JSON from `nexus-exec capabilities`
//   GET /validate?file= -> runs `nexus-exec validate <file>`; 200 ok, 400 invalid, 502 runtime missing
//   GET /hash?file=     -> runs `nexus-exec hash <file>`; returns canonical CIU identity
//   GET /run?file=      -> runs `nexus-exec run <file>`; relays fail-closed exit 2 as 422 until spawn path wired
//   POST /oci/validate  -> {"bundle":"<path>"}; runs `nexus-exec oci-validate <bundle>` (validation only, no execution)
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

func hashHandler(w http.ResponseWriter, r *http.Request) {
	file := r.URL.Query().Get("file")
	if file == "" {
		writeJSON(w, http.StatusBadRequest, map[string]any{"error": "missing file parameter"})
		return
	}
	out, code, err := runNexus("hash", file)
	if err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": err.Error()})
		return
	}
	if code != 0 {
		writeJSON(w, http.StatusBadRequest, map[string]any{"exit_code": code, "output": out})
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"identity": out})
}

func runHandler(w http.ResponseWriter, r *http.Request) {
	file := r.URL.Query().Get("file")
	if file == "" {
		writeJSON(w, http.StatusBadRequest, map[string]any{"error": "missing file parameter"})
		return
	}
	out, code, err := runNexus("run", file)
	if err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": err.Error()})
		return
	}
	if code == 2 {
		// nexus-exec run is intentionally fail-closed (spawn path via control
		// plane not wired yet); relay honestly instead of faking success.
		writeJSON(w, http.StatusUnprocessableEntity, map[string]any{"status": "fail_closed", "exit_code": code, "output": out})
		return
	}
	if code != 0 {
		writeJSON(w, http.StatusBadRequest, map[string]any{"exit_code": code, "output": out})
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"status": "ran", "output": out})
}

func ociValidate(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		writeJSON(w, http.StatusMethodNotAllowed, map[string]any{"error": "POST required"})
		return
	}
	var body struct {
		Bundle string `json:"bundle"`
	}
	if err := json.NewDecoder(r.Body).Decode(&body); err != nil || body.Bundle == "" {
		writeJSON(w, http.StatusBadRequest, map[string]any{"error": "missing bundle path"})
		return
	}
	out, code, err := runNexus("oci-validate", body.Bundle)
	if err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": err.Error()})
		return
	}
	if code != 0 {
		writeJSON(w, http.StatusBadRequest, map[string]any{"valid": false, "exit_code": code, "output": out})
		return
	}
	var v json.RawMessage = json.RawMessage(out)
	writeJSON(w, http.StatusOK, v)
}

func ociRun(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		writeJSON(w, http.StatusMethodNotAllowed, map[string]any{"error": "POST required"})
		return
	}
	var body struct {
		Bundle string `json:"bundle"`
	}
	if err := json.NewDecoder(r.Body).Decode(&body); err != nil || body.Bundle == "" {
		writeJSON(w, http.StatusBadRequest, map[string]any{"error": "missing bundle path"})
		return
	}
	out, code, err := runNexus("oci-run", body.Bundle)
	if err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": err.Error()})
		return
	}
	if code != 0 {
		// Workload exit code or fail-closed spawn error: relay, never fake success.
		writeJSON(w, http.StatusUnprocessableEntity, map[string]any{"status": "exited_nonzero", "exit_code": code, "output": out})
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{"status": "ran", "output": out})
}

func inspectHandler(w http.ResponseWriter, r *http.Request) {
	file := r.URL.Query().Get("file")
	if file == "" {
		writeJSON(w, http.StatusBadRequest, map[string]any{"error": "missing file parameter"})
		return
	}
	out, code, err := runNexus("inspect", "--json", file)
	if err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": err.Error()})
		return
	}
	if code != 0 {
		writeJSON(w, http.StatusBadRequest, map[string]any{"exit_code": code, "output": out})
		return
	}
	var v json.RawMessage = json.RawMessage(out)
	writeJSON(w, http.StatusOK, v)
}

// stateHandler distinguishes desired state (from the CIU spec) from actual
// state (live backend capabilities). No instance tracking exists yet, so
// actual_state reports backend capability only — never fabricated instances.
func stateHandler(w http.ResponseWriter, r *http.Request) {
	file := r.URL.Query().Get("file")
	if file == "" {
		writeJSON(w, http.StatusBadRequest, map[string]any{"error": "missing file parameter"})
		return
	}
	inspectOut, code, err := runNexus("inspect", "--json", file)
	if err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": err.Error()})
		return
	}
	if code != 0 {
		writeJSON(w, http.StatusBadRequest, map[string]any{"exit_code": code, "output": inspectOut})
		return
	}
	capsOut, code2, err := runNexus("capabilities")
	if err != nil || code2 != 0 {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": "capabilities unavailable", "output": capsOut})
		return
	}
	var desired, actual json.RawMessage
	if err := json.Unmarshal([]byte(inspectOut), &desired); err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": "bad inspect json"})
		return
	}
	if err := json.Unmarshal([]byte(capsOut), &actual); err != nil {
		writeJSON(w, http.StatusBadGateway, map[string]any{"error": "bad capabilities json"})
		return
	}
	writeJSON(w, http.StatusOK, map[string]any{
		"desired_state": desired,
		"actual_state":  actual,
		"instances_tracked": 0,
		"note":            "stateless relay: desired=CIU spec, actual=live backend capabilities; no instance registry yet",
	})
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
	mux.HandleFunc("/hash", hashHandler)
	mux.HandleFunc("/run", runHandler)
	mux.HandleFunc("/oci/validate", ociValidate)
	mux.HandleFunc("/oci/run", ociRun)
	mux.HandleFunc("/inspect", inspectHandler)
	mux.HandleFunc("/state", stateHandler)
	addr := ":8080"
	if v := os.Getenv("PORT"); v != "" {
		addr = ":" + v
	}
	log.Printf("nexus control-plane listening on %s (nexus-exec=%s)", addr, execBin)
	log.Fatal(http.ListenAndServe(addr, mux))
}
