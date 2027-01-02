package memory

import (
	"context"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"sync/atomic"
	"testing"
	"time"
)

func TestClientRequiresAPIKeyAndNamespace(t *testing.T) {
	if _, err := NewClient(""); !errors.Is(err, ErrMissingAPIKey) {
		t.Fatalf("expected ErrMissingAPIKey, got %v", err)
	}
	c, err := NewClient("sm_test_key")
	if err != nil {
		t.Fatalf("unexpected err: %v", err)
	}
	if _, err := c.Add(context.Background(), "", AddDocumentRequest{Content: "hi"}); !errors.Is(err, ErrEmptyNamespace) {
		t.Fatalf("expected ErrEmptyNamespace, got %v", err)
	}
}

func TestClientAddSearchProfileAndRetry(t *testing.T) {
	var attempts atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "Bearer sm_test_key" {
			w.WriteHeader(http.StatusUnauthorized)
			return
		}
		if r.URL.Path == "/ns/tenant-a/document" {
			if attempts.Add(1) == 1 {
				w.WriteHeader(http.StatusTooManyRequests)
				return
			}
			w.Header().Set("Content-Type", "application/json")
			_ = json.NewEncoder(w).Encode(AddDocumentResponse{ID: "doc-1", Status: "queued"})
			return
		}
		if r.URL.Path == "/ns/tenant-a/search" {
			w.Header().Set("Content-Type", "application/json")
			_, _ = w.Write([]byte(`{"results":[{"id":"doc-1"}]}`))
			return
		}
		if r.URL.Path == "/ns/tenant-a/profile" {
			w.Header().Set("Content-Type", "application/json")
			_, _ = w.Write([]byte(`{"profile":{"static":[]}}`))
			return
		}
		w.WriteHeader(http.StatusNotFound)
	}))
	defer srv.Close()

	c, err := NewClient("sm_test_key", WithBaseURL(srv.URL), WithRetry(2, 10*time.Millisecond))
	if err != nil {
		t.Fatalf("NewClient: %v", err)
	}

	addResp, err := c.Add(context.Background(), "tenant-a", AddDocumentRequest{Content: "hello", ID: "doc-1"})
	if err != nil {
		t.Fatalf("Add: %v", err)
	}
	if addResp.ID != "doc-1" || addResp.Status != "queued" {
		t.Fatalf("unexpected addResp: %+v", addResp)
	}
	if attempts.Load() != 2 {
		t.Fatalf("expected 2 attempts (1 retry on 429), got %d", attempts.Load())
	}

	searchResp, err := c.Search(context.Background(), "tenant-a", SearchRequest{Query: "hello"})
	if err != nil {
		t.Fatalf("Search: %v", err)
	}
	if searchResp["results"] == nil {
		t.Fatalf("expected results in searchResp")
	}

	profResp, err := c.Profile(context.Background(), "tenant-a")
	if err != nil {
		t.Fatalf("Profile: %v", err)
	}
	if profResp["profile"] == nil {
		t.Fatalf("expected profile in profResp")
	}
}
