package main

import (
	"context"
	"errors"
	"log/slog"
	"net/http"
	"os"
	"os/signal"
	"syscall"
	"time"

	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/api"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/auth"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/memory"
	"github.com/phamtoanbaoquan23121985/nexus-omega-full/control-plane/internal/store"
)

func main() {
	logger := slog.New(slog.NewJSONHandler(os.Stdout, &slog.HandlerOptions{Level: slog.LevelInfo}))
	slog.SetDefault(logger)

	listenAddr := envOrDefault("NEXUS_LISTEN_ADDR", "127.0.0.1:8080")
	stateDir := envOrDefault("NEXUS_STATE_DIR", "./data/nexusd")
	apiToken := os.Getenv("NEXUS_API_TOKEN")

	var memClient *memory.Client
	if smKey := os.Getenv("SUPERMEMORY_API_KEY"); smKey != "" {
		var err error
		memClient, err = memory.NewClient(smKey)
		if err != nil {
			logger.Warn("failed to initialize supermemory client", slog.Any("error", err))
		}
	}

	st, err := store.Open(stateDir)
	if err != nil {
		logger.Error("failed to open durable store", slog.String("state_dir", stateDir), slog.Any("error", err))
		os.Exit(1)
	}
	if orphans := st.ReconciledOrphans(); orphans > 0 {
		logger.Warn("reconciled previously active executions as orphaned on startup", slog.Int("orphaned_count", orphans))
	}

	srv := api.NewServer(api.Config{
		Store:       st,
		Memory:      memClient,
		APIToken:    apiToken,
		RateLimiter: auth.NewRateLimiter(100, 200),
		Logger:      logger,
	})

	httpSrv := &http.Server{
		Addr:              listenAddr,
		Handler:           srv.Handler(),
		ReadHeaderTimeout: 5 * time.Second,
		ReadTimeout:       15 * time.Second,
		WriteTimeout:      15 * time.Second,
		IdleTimeout:       60 * time.Second,
	}

	ctx, stop := signal.NotifyContext(context.Background(), syscall.SIGINT, syscall.SIGTERM)
	defer stop()

	go func() {
		logger.Info("nexusd listening",
			slog.String("addr", listenAddr),
			slog.String("state_dir", stateDir),
			slog.Bool("auth_enabled", apiToken != ""),
		)
		if err := httpSrv.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
			logger.Error("http server error", slog.Any("error", err))
			os.Exit(1)
		}
	}()

	<-ctx.Done()
	logger.Info("shutdown signal received, draining connections")

	shutdownCtx, cancel := context.WithTimeout(context.Background(), 10*time.Second)
	defer cancel()
	if err := httpSrv.Shutdown(shutdownCtx); err != nil {
		logger.Error("graceful shutdown failed", slog.Any("error", err))
		os.Exit(1)
	}
	logger.Info("nexusd stopped cleanly")
}

func envOrDefault(key, fallback string) string {
	if v := os.Getenv(key); v != "" {
		return v
	}
	return fallback
}
