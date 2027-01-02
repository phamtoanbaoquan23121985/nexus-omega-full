package evidence

import (
	"crypto/ed25519"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
)

var ErrInvalidSignature = errors.New("evidence: invalid signature or tampered payload")

// SignedEvidence wraps an execution evidence payload with its SHA-256 digest and Ed25519 signature.
type SignedEvidence struct {
	PayloadSHA256 string          `json:"payload_sha256"`
	SignatureHex  string          `json:"signature_hex"`
	PublicKeyHex  string          `json:"public_key_hex"`
	Payload       json.RawMessage `json:"payload"`
}

// Signer signs and verifies OBSIDIAN execution evidence using Ed25519.
type Signer struct {
	priv ed25519.PrivateKey
	pub  ed25519.PublicKey
}

// NewEphemeralSigner generates a fresh Ed25519 keypair for signing evidence.
func NewEphemeralSigner() (*Signer, error) {
	pub, priv, err := ed25519.GenerateKey(rand.Reader)
	if err != nil {
		return nil, fmt.Errorf("evidence: generate key: %w", err)
	}
	return &Signer{priv: priv, pub: pub}, nil
}

// Sign computes the SHA-256 digest of payload and signs it with Ed25519.
func (s *Signer) Sign(payload any) (*SignedEvidence, error) {
	raw, err := json.Marshal(payload)
	if err != nil {
		return nil, fmt.Errorf("evidence: marshal payload: %w", err)
	}
	sum := sha256.Sum256(raw)
	sig := ed25519.Sign(s.priv, sum[:])
	return &SignedEvidence{
		PayloadSHA256: hex.EncodeToString(sum[:]),
		SignatureHex:  hex.EncodeToString(sig),
		PublicKeyHex:  hex.EncodeToString(s.pub),
		Payload:       raw,
	}, nil
}

// Verify checks the SHA-256 digest and Ed25519 signature of a SignedEvidence record.
func Verify(ev *SignedEvidence) error {
	if ev == nil {
		return ErrInvalidSignature
	}
	pub, err := hex.DecodeString(ev.PublicKeyHex)
	if err != nil || len(pub) != ed25519.PublicKeySize {
		return ErrInvalidSignature
	}
	sig, err := hex.DecodeString(ev.SignatureHex)
	if err != nil || len(sig) != ed25519.SignatureSize {
		return ErrInvalidSignature
	}
	sum := sha256.Sum256(ev.Payload)
	if hex.EncodeToString(sum[:]) != ev.PayloadSHA256 {
		return ErrInvalidSignature
	}
	if !ed25519.Verify(ed25519.PublicKey(pub), sum[:], sig) {
		return ErrInvalidSignature
	}
	return nil
}
