package compute

import (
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
	ErrMissingKaggleToken = errors.New("compute: missing KAGGLE_API_TOKEN")
	ErrKaggleAPI          = errors.New("compute: kaggle api error")
)

// KaggleClient connects NEXUS Ω to Kaggle's official REST API for GPU/TPU kernel compute.
type KaggleClient struct {
	baseURL    string
	apiToken   string
	httpClient *http.Client
}

// NewKaggleClient creates a new Kaggle Compute Backend client.
func NewKaggleClient(apiToken string) (*KaggleClient, error) {
	if strings.TrimSpace(apiToken) == "" {
		return nil, ErrMissingKaggleToken
	}
	return &KaggleClient{
		baseURL:  "https://www.kaggle.com/api/v1",
		apiToken: apiToken,
		httpClient: &http.Client{
			Timeout: 15 * time.Second,
		},
	}, nil
}

// ListKernels lists accessible Kaggle kernels (GPU/TPU workloads).
func (c *KaggleClient) ListKernels(ctx context.Context, pageSize int) ([]map[string]any, error) {
	if pageSize <= 0 {
		pageSize = 10
	}
	url := fmt.Sprintf("%s/kernels/list?pageSize=%d", strings.TrimRight(c.baseURL, "/"), pageSize)
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return nil, err
	}
	req.Header.Set("Authorization", "Bearer "+c.apiToken)
	req.Header.Set("Accept", "application/json")

	resp, err := c.httpClient.Do(req)
	if err != nil {
		return nil, fmt.Errorf("%w: %v", ErrKaggleAPI, err)
	}
	defer resp.Body.Close()

	body, _ := io.ReadAll(io.LimitReader(resp.Body, 2<<20))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return nil, fmt.Errorf("%w (status %d): %s", ErrKaggleAPI, resp.StatusCode, string(body))
	}

	var kernels []map[string]any
	if err := json.Unmarshal(body, &kernels); err != nil {
		return nil, fmt.Errorf("compute: decode kaggle response: %w", err)
	}
	return kernels, nil
}
