package compute

import (
	"context"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestKaggleClientListKernels(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "Bearer kg_test_token" {
			w.WriteHeader(http.StatusUnauthorized)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_, _ = w.Write([]byte(`[{"ref":"user/tpu-kernel","title":"TPU Kernel"}]`))
	}))
	defer srv.Close()

	c, err := NewKaggleClient("kg_test_token")
	if err != nil {
		t.Fatalf("NewKaggleClient: %v", err)
	}
	c.baseURL = srv.URL

	kernels, err := c.ListKernels(context.Background(), 5)
	if err != nil {
		t.Fatalf("ListKernels: %v", err)
	}
	if len(kernels) != 1 || kernels[0]["ref"] != "user/tpu-kernel" {
		t.Fatalf("unexpected kernels: %v", kernels)
	}
}
