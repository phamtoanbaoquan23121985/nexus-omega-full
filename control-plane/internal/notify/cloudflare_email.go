package notify

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"
)

var (
	ErrMissingConfig = errors.New("notify: missing cloudflare account_id or api_token")
	ErrSendFailed    = errors.New("notify: cloudflare email send failed")
)

// EmailAddress represents a sender or recipient in Cloudflare Email Sending REST API.
type EmailAddress struct {
	Address string `json:"address"`
	Name    string `json:"name,omitempty"`
}

// SendEmailRequest is the payload for Cloudflare Email Sending REST API.
type SendEmailRequest struct {
	From    EmailAddress `json:"from"`
	To      []string     `json:"to"`
	Subject string       `json:"subject"`
	HTML    string       `json:"html,omitempty"`
	Text    string       `json:"text"`
	ReplyTo string       `json:"reply_to,omitempty"`
}

// CloudflareEmailClient sends transactional emails via Cloudflare Email Sending REST API.
type CloudflareEmailClient struct {
	baseURL    string
	accountID  string
	apiToken   string
	httpClient *http.Client
}

// NewCloudflareEmailClient creates a new Cloudflare Email Sending client.
func NewCloudflareEmailClient(accountID, apiToken string) (*CloudflareEmailClient, error) {
	if strings.TrimSpace(accountID) == "" || strings.TrimSpace(apiToken) == "" {
		return nil, ErrMissingConfig
	}
	return &CloudflareEmailClient{
		baseURL:   "https://api.cloudflare.com/client/v4",
		accountID: accountID,
		apiToken:  apiToken,
		httpClient: &http.Client{
			Timeout: 10 * time.Second,
		},
	}, nil
}

// Send dispatches a transactional email via Cloudflare Email Sending.
func (c *CloudflareEmailClient) Send(ctx context.Context, req SendEmailRequest) error {
	payload, err := json.Marshal(req)
	if err != nil {
		return err
	}
	url := fmt.Sprintf("%s/accounts/%s/email/sending/send", strings.TrimRight(c.baseURL, "/"), c.accountID)
	httpReq, err := http.NewRequestWithContext(ctx, http.MethodPost, url, bytes.NewReader(payload))
	if err != nil {
		return err
	}
	httpReq.Header.Set("Authorization", "Bearer "+c.apiToken)
	httpReq.Header.Set("Content-Type", "application/json")

	resp, err := c.httpClient.Do(httpReq)
	if err != nil {
		return fmt.Errorf("%w: %v", ErrSendFailed, err)
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("%w (status %d): %s", ErrSendFailed, resp.StatusCode, string(body))
	}
	return nil
}
