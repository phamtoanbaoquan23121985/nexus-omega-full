package evidence

import (
	"errors"
	"testing"
)

func TestSignAndVerifyTamperDetection(t *testing.T) {
	signer, err := NewEphemeralSigner()
	if err != nil {
		t.Fatalf("NewEphemeralSigner: %v", err)
	}

	ev, err := signer.Sign(map[string]any{
		"execution_id": "ciu-123",
		"tenant_id":    "tenant-a",
		"exit_code":    0,
	})
	if err != nil {
		t.Fatalf("Sign: %v", err)
	}
	if err := Verify(ev); err != nil {
		t.Fatalf("Verify valid evidence failed: %v", err)
	}

	// Tamper with payload
	ev.Payload = []byte(`{"execution_id":"ciu-123","tenant_id":"tenant-b","exit_code":0}`)
	if err := Verify(ev); !errors.Is(err, ErrInvalidSignature) {
		t.Fatalf("expected ErrInvalidSignature on tampered payload, got %v", err)
	}
}
