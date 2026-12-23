package main

import (
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"sync"
	"testing"
	"time"
)

func TestParseCron(t *testing.T) {
	spec, ok := parseCron("0 9 * * *")
	if !ok {
		t.Fatal("valid daily cron rejected")
	}
	at := func(hour, minute int) time.Time {
		return time.Date(2026, 12, 16, hour, minute, 5, 0, time.Local)
	}
	if !spec.matches(at(9, 0)) {
		t.Fatal("daily cron did not match 09:00")
	}
	if spec.matches(at(9, 1)) || spec.matches(at(8, 0)) {
		t.Fatal("daily cron matched wrong time")
	}

	weekday, ok := parseCron("30 8 * * 1")
	if !ok {
		t.Fatal("valid weekly cron rejected")
	}
	monday := time.Date(2026, 12, 14, 8, 30, 0, 0, time.Local)
	if monday.Weekday() != time.Monday || !weekday.matches(monday) {
		t.Fatal("weekly cron did not match Monday 08:30")
	}
	if weekday.matches(monday.AddDate(0, 0, 1)) {
		t.Fatal("weekly cron matched Tuesday")
	}

	sunday, ok := parseCron("15 10 * * 0")
	if !ok || !sunday.matches(time.Date(2026, 12, 13, 10, 15, 0, 0, time.Local)) {
		t.Fatal("Sunday cron did not match")
	}
	sundaySeven, ok := parseCron("15 10 * * 7")
	if !ok || !sundaySeven.matches(time.Date(2026, 12, 13, 10, 15, 0, 0, time.Local)) {
		t.Fatal("dow=7 should match Sunday")
	}

	everyFive, ok := parseCron("*/5 * * * *")
	if !ok {
		t.Fatal("step cron rejected")
	}
	if !everyFive.matches(at(13, 5)) || everyFive.matches(at(13, 6)) {
		t.Fatal("step cron matched wrong minutes")
	}

	for _, invalid := range []string{"", "0 9 * *", "60 9 * * *", "0 24 * * *", "0 9 32 * *", "0 9 * 13 *", "0 9 * * 8", "a 9 * * *", "*/0 * * * *"} {
		if _, ok := parseCron(invalid); ok {
			t.Fatalf("invalid cron accepted: %q", invalid)
		}
	}
}

func TestSchedulerTickDeduplicatesAndRespectsGuards(t *testing.T) {
	tasks := []map[string]any{
		{"id": "due", "name": "due task", "frequency": "daily", "cronExpr": "0 9 * * *", "status": "idle", "lastRunTime": ""},
		{"id": "running", "name": "running task", "frequency": "daily", "cronExpr": "0 9 * * *", "status": "running", "lastRunTime": ""},
		{"id": "recent", "name": "recent task", "frequency": "daily", "cronExpr": "0 9 * * *", "status": "idle", "lastRunTime": "2026-12-16 09:00:01"},
		{"id": "invalid", "name": "invalid task", "frequency": "cron", "cronExpr": "bad", "status": "idle", "lastRunTime": ""},
		{"id": "once", "name": "once task", "frequency": "once", "cronExpr": "0 9 * * *", "status": "idle", "lastRunTime": ""},
	}

	var mu sync.Mutex
	seen := map[string]int{}
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/rpa/list" || r.Method != http.MethodPost {
			http.NotFound(w, r)
			return
		}
		if r.Header.Get("Authorization") != "Bearer test-token" {
			http.Error(w, "unauthorized", http.StatusUnauthorized)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{"success": true, "data": tasks})
	}))
	defer server.Close()

	scheduler := &rpaScheduler{
		backend: server.URL,
		token:   func() string { return "test-token" },
		client:  server.Client(),
		fired:   map[string]string{},
		run: func(task map[string]any) error {
			mu.Lock()
			seen[task["id"].(string)]++
			mu.Unlock()
			return nil
		},
	}

	first := time.Date(2026, 12, 16, 9, 0, 5, 0, time.Local)
	scheduler.tick(context.Background(), first)
	scheduler.tick(context.Background(), first.Add(20*time.Second))
	if seen["due"] != 1 {
		t.Fatalf("expected due task to run once in the minute, got %d", seen["due"])
	}
	if seen["running"] != 0 || seen["recent"] != 0 || seen["invalid"] != 0 || seen["once"] != 0 {
		t.Fatalf("guarded task ran: %v", seen)
	}

	nextDay := first.AddDate(0, 0, 1)
	scheduler.tick(context.Background(), nextDay)
	if seen["due"] != 2 {
		t.Fatalf("expected daily task to run again next day, got %d", seen["due"])
	}

	scheduler.tick(context.Background(), first.Add(24*time.Hour-time.Minute))
	if seen["due"] != 2 {
		t.Fatalf("task ran outside its scheduled minute, got %d", seen["due"])
	}

	empty := &rpaScheduler{
		backend: server.URL,
		token:   func() string { return "" },
		client:  server.Client(),
		fired:   map[string]string{},
		run: func(task map[string]any) error {
			t.Fatal("ran without a session")
			return nil
		},
	}
	empty.tick(context.Background(), first)
}
