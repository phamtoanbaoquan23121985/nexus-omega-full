package notify

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestCloudflareEmailClientSend(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "Bearer cf_test_token" {
			w.WriteHeader(http.StatusUnauthorized)
			return
		}
		var req SendEmailRequest
		if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		if req.From.Address != "noreply@agibbk.dev" || len(req.To) == 0 {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		w.WriteHeader(http.StatusOK)
		_, _ = w.Write([]byte(`{"success":true}`))
	}))
	defer srv.Close()

	c, err := NewCloudflareEmailClient("acc_123", "cf_test_token")
	if err != nil {
		t.Fatalf("NewCloudflareEmailClient: %v", err)
	}
	c.baseURL = srv.URL

	err = c.Send(context.Background(), SendEmailRequest{
		From:    EmailAddress{Address: "noreply@agibbk.dev", Name: "NEXUS Omega"},
		To:      []string{"ops@agibbk.dev"},
		Subject: "NEXUS Execution Alert",
		Text:    "Execution completed.",
		HTML:    "<p>Execution completed.</p>",
	})
	if err != nil {
		t.Fatalf("Send failed: %v", err)
	}
}
