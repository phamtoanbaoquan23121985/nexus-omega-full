package main

import (
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"testing"
)

func defaultNexusExecBin() string {
	name := "nexus-exec"
	if runtime.GOOS == "windows" {
		name += ".exe"
	}
	return filepath.Join("..", "target", "debug", name)
}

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
		bin = defaultNexusExecBin()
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
		bin = defaultNexusExecBin()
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
	if runtime.GOOS == "windows" {
		s = replaceAll(s, "/bin/true", "cmd.exe")
		s = replaceAll(s, `"args": []`, `"args": ["/c", "exit /b 0"]`)
	}
	s = replaceAll(s, `"limit": 67108864`, `"limit": null`)
	tmp := filepath.Join(t.TempDir(), "run.ciu.json")
	if err := os.WriteFile(tmp, []byte(s), 0o644); err != nil {
		t.Fatal(err)
	}
	rec3 := httptest.NewRecorder()
	runHandler(rec3, httptest.NewRequest(http.MethodGet, "/run?file="+tmp, nil))
	if rec3.Code != http.StatusOK {
		if runtime.GOOS != "windows" && strings.Contains(rec3.Body.String(), "unsupported capability: resource_controller") {
			t.Skipf("host lacks delegated resource_controller (fail-closed verified): %s", rec3.Body.String())
		}
		t.Fatalf("run real CIU code=%d body=%s", rec3.Code, rec3.Body.String())
	}
}

func TestOciValidateRealBundle(t *testing.T) {
	bin := os.Getenv("NEXUS_EXEC_BIN")
	if bin == "" {
		bin = defaultNexusExecBin()
	}
	if _, err := os.Stat(bin); err != nil {
		t.Skipf("nexus-exec binary not built (%v)", err)
	}
	execBin = bin

	dir := t.TempDir()
	if err := os.MkdirAll(filepath.Join(dir, "rootfs"), 0o755); err != nil {
		t.Fatal(err)
	}
	cfg := `{"ociVersion":"1.0.2","root":{"path":"rootfs"},"process":{"args":["/bin/sh"]}}`
	if err := os.WriteFile(filepath.Join(dir, "config.json"), []byte(cfg), 0o644); err != nil {
		t.Fatal(err)
	}
	body := strings.NewReader(`{"bundle":` + strconv.Quote(dir) + `}`)
	req := httptest.NewRequest(http.MethodPost, "/oci/validate", body)
	rec := httptest.NewRecorder()
	ociValidate(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("oci validate code=%d body=%s", rec.Code, rec.Body.String())
	}

	// Missing bundle must be rejected, not faked.
	body2 := strings.NewReader(`{"bundle":` + strconv.Quote(filepath.Join(dir, "nope")) + `}`)
	rec2 := httptest.NewRecorder()
	ociValidate(rec2, httptest.NewRequest(http.MethodPost, "/oci/validate", body2))
	if rec2.Code != http.StatusBadRequest {
		t.Fatalf("oci validate missing bundle code=%d body=%s", rec2.Code, rec2.Body.String())
	}

	// GET must be rejected.
	rec3 := httptest.NewRecorder()
	ociValidate(rec3, httptest.NewRequest(http.MethodGet, "/oci/validate", nil))
	if rec3.Code != http.StatusMethodNotAllowed {
		t.Fatalf("oci validate GET code=%d", rec3.Code)
	}
}

func TestOciRunRealBundle(t *testing.T) {
	bin := os.Getenv("NEXUS_EXEC_BIN")
	if bin == "" {
		bin = defaultNexusExecBin()
	}
	if _, err := os.Stat(bin); err != nil {
		t.Skipf("nexus-exec binary not built (%v)", err)
	}
	execBin = bin
	dir := t.TempDir()
	if err := os.MkdirAll(filepath.Join(dir, "rootfs"), 0o755); err != nil {
		t.Fatal(err)
	}
	exit3Args := `["/bin/sh","-c","exit 3"]`
	exit0Args := `["/bin/sh","-c","exit 0"]`
	envCheckArgs := `["/bin/sh","-c","[ -n \"$NEXUS_OCI_ENV_TEST\" ]"]`
	if runtime.GOOS == "windows" {
		exit3Args = `["cmd.exe","/c","exit /b 3"]`
		exit0Args = `["cmd.exe","/c","exit /b 0"]`
		envCheckArgs = `["cmd.exe","/c","if defined NEXUS_OCI_ENV_TEST (exit /b 0) else (exit /b 9)"]`
	}
	// Exit code 3 must propagate as 422, not 200.
	cfg := `{"ociVersion":"1.0.2","root":{"path":"rootfs"},"process":{"args":` + exit3Args + `}}`
	if err := os.WriteFile(filepath.Join(dir, "config.json"), []byte(cfg), 0o644); err != nil {
		t.Fatal(err)
	}
	body := strings.NewReader(`{"bundle":` + strconv.Quote(dir) + `}`)
	rec := httptest.NewRecorder()
	ociRun(rec, httptest.NewRequest(http.MethodPost, "/oci/run", body))
	if rec.Code != http.StatusUnprocessableEntity {
		t.Fatalf("oci run exit3 code=%d body=%s", rec.Code, rec.Body.String())
	}
	// Success case: exit 0 -> 200.
	cfg0 := `{"ociVersion":"1.0.2","root":{"path":"rootfs"},"process":{"args":` + exit0Args + `}}`
	if err := os.WriteFile(filepath.Join(dir, "config.json"), []byte(cfg0), 0o644); err != nil {
		t.Fatal(err)
	}
	rec2 := httptest.NewRecorder()
	ociRun(rec2, httptest.NewRequest(http.MethodPost, "/oci/run", strings.NewReader(`{"bundle":`+strconv.Quote(dir)+`}`)))
	if rec2.Code != http.StatusOK {
		t.Fatalf("oci run exit0 code=%d body=%s", rec2.Code, rec2.Body.String())
	}

	// cwd inside rootfs is applied; escaping cwd is rejected by validation.
	cfgCwd := `{"ociVersion":"1.0.2","root":{"path":"rootfs"},"process":{"args":` + exit0Args + `,"cwd":"/"}}`
	if err := os.WriteFile(filepath.Join(dir, "config.json"), []byte(cfgCwd), 0o644); err != nil {
		t.Fatal(err)
	}
	rec3 := httptest.NewRecorder()
	ociRun(rec3, httptest.NewRequest(http.MethodPost, "/oci/run", strings.NewReader(`{"bundle":`+strconv.Quote(dir)+`}`)))
	if rec3.Code != http.StatusOK {
		t.Fatalf("oci run cwd code=%d body=%s", rec3.Code, rec3.Body.String())
	}
	// env entry from the bundle must reach the workload process.
	cfgEnv := `{"ociVersion":"1.0.2","root":{"path":"rootfs"},"process":{"args":` + envCheckArgs + `,"cwd":"/","env":["NEXUS_OCI_ENV_TEST=hello"]}}`
	if err := os.WriteFile(filepath.Join(dir, "config.json"), []byte(cfgEnv), 0o644); err != nil {
		t.Fatal(err)
	}
	rec5 := httptest.NewRecorder()
	ociRun(rec5, httptest.NewRequest(http.MethodPost, "/oci/run", strings.NewReader(`{"bundle":`+strconv.Quote(dir)+`}`)))
	if rec5.Code != http.StatusOK {
		t.Fatalf("oci run env code=%d body=%s", rec5.Code, rec5.Body.String())
	}
	// linux.namespaces mapping: mount ns is not yet applied anywhere (must fail
	// closed). network ns is rejected on Windows, and may succeed on Linux hosts
	// with network namespace support.
	failClosedNS := []string{"mount"}
	if runtime.GOOS == "windows" {
		failClosedNS = []string{"network", "mount"}
	}
	for _, ns := range failClosedNS {
		cfgNs := `{"ociVersion":"1.0.2","root":{"path":"rootfs"},"process":{"args":` + exit0Args + `},"linux":{"namespaces":[{"type":"` + ns + `"}]}}`
		if err := os.WriteFile(filepath.Join(dir, "config.json"), []byte(cfgNs), 0o644); err != nil {
			t.Fatal(err)
		}
		recN := httptest.NewRecorder()
		ociRun(recN, httptest.NewRequest(http.MethodPost, "/oci/run", strings.NewReader(`{"bundle":`+strconv.Quote(dir)+`}`)))
		if recN.Code == http.StatusOK {
			t.Fatalf("oci run ns=%s must fail closed on this host: %s", ns, recN.Body.String())
		}
	}
	cfgEsc := `{"ociVersion":"1.0.2","root":{"path":"rootfs"},"process":{"args":["cmd.exe","/c","exit /b 0"],"cwd":"/../../etc"}}`
	if err := os.WriteFile(filepath.Join(dir, "config.json"), []byte(cfgEsc), 0o644); err != nil {
		t.Fatal(err)
	}
	rec4 := httptest.NewRecorder()
	ociRun(rec4, httptest.NewRequest(http.MethodPost, "/oci/run", strings.NewReader(`{"bundle":`+strconv.Quote(dir)+`}`)))
	if rec4.Code == http.StatusOK {
		t.Fatalf("oci run escaping cwd must not succeed: %s", rec4.Body.String())
	}
}

func TestInspectRealExample(t *testing.T) {
	bin := os.Getenv("NEXUS_EXEC_BIN")
	if bin == "" {
		bin = defaultNexusExecBin()
	}
	if _, err := os.Stat(bin); err != nil {
		t.Skipf("nexus-exec binary not built (%v)", err)
	}
	execBin = bin
	example := filepath.Join("..", "examples", "minimal.ciu.json")
	rec := httptest.NewRecorder()
	inspectHandler(rec, httptest.NewRequest(http.MethodGet, "/inspect?file="+example, nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("inspect code=%d body=%s", rec.Code, rec.Body.String())
	}
	body := rec.Body.String()
	if !strings.Contains(body, "sha256:876eb8311029cbeadf731ed6841c77f8388dd35385104ebad0a4929051504d9e") {
		t.Fatalf("inspect identity mismatch: %s", body)
	}
	if !strings.Contains(body, `"executable":"/bin/true"`) {
		t.Fatalf("inspect executable mismatch: %s", body)
	}
}

func TestStateDesiredVsActual(t *testing.T) {
	bin := os.Getenv("NEXUS_EXEC_BIN")
	if bin == "" {
		bin = defaultNexusExecBin()
	}
	if _, err := os.Stat(bin); err != nil {
		t.Skipf("nexus-exec binary not built (%v)", err)
	}
	execBin = bin
	example := filepath.Join("..", "examples", "minimal.ciu.json")
	rec := httptest.NewRecorder()
	stateHandler(rec, httptest.NewRequest(http.MethodGet, "/state?file="+example, nil))
	if rec.Code != http.StatusOK {
		t.Fatalf("state code=%d body=%s", rec.Code, rec.Body.String())
	}
	body := rec.Body.String()
	for _, want := range []string{`"desired_state"`, `"actual_state"`, "sha256:876eb8311029cbeadf731ed6841c77f8388dd35385104ebad0a4929051504d9e", `"backend_name"`, `"instances_tracked":0`} {
		if !strings.Contains(body, want) {
			t.Fatalf("state body missing %q: %s", want, body)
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
