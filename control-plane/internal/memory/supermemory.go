package memory

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"
)

const DefaultBaseURL = "https://api.supermemory.ai"

var (
	ErrMissingAPIKey   = errors.New("memory: missing api key")
	ErrEmptyNamespace  = errors.New("memory: namespace is required")
	ErrUnauthorized    = errors.New("memory: unauthorized")
	ErrRateLimited     = errors.New("memory: rate limited")
	ErrUpstreamFailure = errors.New("memory: upstream failure")
)

// Client is a Supermemory v5 API client with retry, backoff, and credential protection.
type Client struct {
	baseURL    string
	apiKey     string
	httpClient *http.Client
	maxRetries int
	baseDelay  time.Duration
}

// Option configures a Client.
type Option func(*Client)

// WithBaseURL overrides the default Supermemory API base URL.
func WithBaseURL(u string) Option {
	return func(c *Client) {
		c.baseURL = strings.TrimRight(u, "/")
	}
}

// WithHTTPClient overrides the underlying http.Client.
func WithHTTPClient(hc *http.Client) Option {
	return func(c *Client) {
		c.httpClient = hc
	}
}

// WithRetry configures retry attempts and initial backoff delay.
func WithRetry(maxRetries int, baseDelay time.Duration) Option {
	return func(c *Client) {
		if maxRetries >= 0 {
			c.maxRetries = maxRetries
		}
		if baseDelay > 0 {
			c.baseDelay = baseDelay
		}
	}
}

// NewClient creates a new Supermemory v5 client.
func NewClient(apiKey string, opts ...Option) (*Client, error) {
	if strings.TrimSpace(apiKey) == "" {
		return nil, ErrMissingAPIKey
	}
	c := &Client{
		baseURL: DefaultBaseURL,
		apiKey:  apiKey,
		httpClient: &http.Client{
			Timeout: 15 * time.Second,
		},
		maxRetries: 2,
		baseDelay:  200 * time.Millisecond,
	}
	for _, opt := range opts {
		opt(c)
	}
	return c, nil
}

// AddDocumentRequest is the payload for POST /ns/{namespace}/document.
type AddDocumentRequest struct {
	Content  string         `json:"content"`
	ID       string         `json:"id,omitempty"`
	Metadata map[string]any `json:"metadata,omitempty"`
	Dreaming string         `json:"dreaming,omitempty"`
}

// AddDocumentResponse is the response from POST /ns/{namespace}/document.
type AddDocumentResponse struct {
	ID     string `json:"id"`
	Status string `json:"status"`
}

// SearchRequest is the payload for POST /ns/{namespace}/search.
type SearchRequest struct {
	Query      string         `json:"query"`
	SearchMode string         `json:"searchMode,omitempty"`
	Limit      int            `json:"limit,omitempty"`
	Include    map[string]any `json:"include,omitempty"`
}

// Add writes a document into the given namespace.
func (c *Client) Add(ctx context.Context, namespace string, req AddDocumentRequest) (*AddDocumentResponse, error) {
	if strings.TrimSpace(namespace) == "" {
		return nil, ErrEmptyNamespace
	}
	var out AddDocumentResponse
	path := fmt.Sprintf("/ns/%s/document", url.PathEscape(namespace))
	if err := c.doJSON(ctx, http.MethodPost, path, req, &out); err != nil {
		return nil, err
	}
	return &out, nil
}

// Search queries memories/chunks in the given namespace.
func (c *Client) Search(ctx context.Context, namespace string, req SearchRequest) (map[string]any, error) {
	if strings.TrimSpace(namespace) == "" {
		return nil, ErrEmptyNamespace
	}
	var out map[string]any
	path := fmt.Sprintf("/ns/%s/search", url.PathEscape(namespace))
	if err := c.doJSON(ctx, http.MethodPost, path, req, &out); err != nil {
		return nil, err
	}
	return out, nil
}

// Profile retrieves the profile for the given namespace.
func (c *Client) Profile(ctx context.Context, namespace string) (map[string]any, error) {
	if strings.TrimSpace(namespace) == "" {
		return nil, ErrEmptyNamespace
	}
	var out map[string]any
	path := fmt.Sprintf("/ns/%s/profile", url.PathEscape(namespace))
	if err := c.doJSON(ctx, http.MethodPost, path, map[string]any{}, &out); err != nil {
		return nil, err
	}
	return out, nil
}

func (c *Client) doJSON(ctx context.Context, method, path string, body any, out any) error {
	payload, err := json.Marshal(body)
	if err != nil {
		return err
	}
	endpoint := c.baseURL + path

	var lastErr error
	for attempt := 0; attempt <= c.maxRetries; attempt++ {
		if attempt > 0 {
			delay := c.baseDelay << (attempt - 1)
			select {
			case <-ctx.Done():
				return ctx.Err()
			case <-time.After(delay):
			}
		}

		req, err := http.NewRequestWithContext(ctx, method, endpoint, bytes.NewReader(payload))
		if err != nil {
			return err
		}
		req.Header.Set("Authorization", "Bearer "+c.apiKey)
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("Accept", "application/json")

		resp, err := c.httpClient.Do(req)
		if err != nil {
			lastErr = fmt.Errorf("%w: %v", ErrUpstreamFailure, err)
			continue
		}

		respBytes, readErr := io.ReadAll(io.LimitReader(resp.Body, 4<<20))
		resp.Body.Close()
		if readErr != nil {
			lastErr = fmt.Errorf("%w: %v", ErrUpstreamFailure, readErr)
			continue
		}

		if resp.StatusCode >= 200 && resp.StatusCode < 300 {
			if out != nil && len(respBytes) > 0 {
				if err := json.Unmarshal(respBytes, out); err != nil {
					return fmt.Errorf("memory: decode response: %w", err)
				}
			}
			return nil
		}

		switch resp.StatusCode {
		case http.StatusUnauthorized, http.StatusForbidden:
			return fmt.Errorf("%w (status %d)", ErrUnauthorized, resp.StatusCode)
		case http.StatusTooManyRequests:
			lastErr = fmt.Errorf("%w (status 429)", ErrRateLimited)
			continue
		default:
			if resp.StatusCode >= 500 {
				lastErr = fmt.Errorf("%w (status %d)", ErrUpstreamFailure, resp.StatusCode)
				continue
			}
			return fmt.Errorf("%w (status %d): %s", ErrUpstreamFailure, resp.StatusCode, string(respBytes))
		}
	}
	return lastErr
}
