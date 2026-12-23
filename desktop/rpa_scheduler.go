package main

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"log"
	"net/http"
	"strconv"
	"strings"
	"time"
)

// rpaScheduler polls the backend for scheduled RPA tasks and asks the local
// desktop host to run the ones whose cron expression matches the current
// local minute. It runs only while this desktop client is signed in.
type rpaScheduler struct {
	backend string
	token   func() string
	run     func(task map[string]any) error
	client  *http.Client
	fired   map[string]string
	lastErr string
}

type cronSpec struct {
	minute  [60]bool
	hour    [24]bool
	dom     [32]bool
	month   [13]bool
	dow     [7]bool
	domStar bool
	dowStar bool
}

// cronFieldLimits are the inclusive allowed ranges for minute, hour,
// day-of-month, month and day-of-week (0 and 7 both mean Sunday).
var cronFieldLimits = [5][2]int{{0, 59}, {0, 23}, {1, 31}, {1, 12}, {0, 7}}

func parseCronField(field string, min, max int) ([]int, bool) {
	if field == "" {
		return nil, false
	}
	var values []int
	for _, part := range strings.Split(field, ",") {
		if part == "" {
			return nil, false
		}
		pieces := strings.Split(part, "/")
		if len(pieces) > 2 {
			return nil, false
		}
		base := pieces[0]
		step := 1
		hasStep := len(pieces) == 2
		if hasStep {
			parsed, err := strconv.Atoi(pieces[1])
			if err != nil || parsed < 1 {
				return nil, false
			}
			step = parsed
		}
		var start, end int
		switch {
		case base == "*":
			start, end = min, max
		case strings.Contains(base, "-"):
			bounds := strings.Split(base, "-")
			if len(bounds) != 2 {
				return nil, false
			}
			a, errA := strconv.Atoi(bounds[0])
			b, errB := strconv.Atoi(bounds[1])
			if errA != nil || errB != nil || a < min || b > max || a > b {
				return nil, false
			}
			start, end = a, b
		default:
			value, err := strconv.Atoi(base)
			if err != nil || value < min || value > max {
				return nil, false
			}
			start, end = value, value
			if hasStep {
				end = max
			}
		}
		for value := start; value <= end; value += step {
			values = append(values, value)
		}
	}
	return values, len(values) > 0
}

func parseCron(expr string) (*cronSpec, bool) {
	fields := strings.Fields(expr)
	if len(fields) != 5 {
		return nil, false
	}
	parsed := make([][]int, 5)
	for index, field := range fields {
		limits := cronFieldLimits[index]
		values, ok := parseCronField(field, limits[0], limits[1])
		if !ok {
			return nil, false
		}
		parsed[index] = values
	}
	spec := &cronSpec{domStar: fields[2] == "*", dowStar: fields[4] == "*"}
	for _, value := range parsed[0] {
		spec.minute[value] = true
	}
	for _, value := range parsed[1] {
		spec.hour[value] = true
	}
	for _, value := range parsed[2] {
		spec.dom[value] = true
	}
	for _, value := range parsed[3] {
		spec.month[value] = true
	}
	for _, value := range parsed[4] {
		spec.dow[value%7] = true
	}
	return spec, true
}

func (c *cronSpec) matches(t time.Time) bool {
	if !c.month[int(t.Month())] || !c.hour[t.Hour()] || !c.minute[t.Minute()] {
		return false
	}
	domMatch := c.dom[t.Day()]
	dowMatch := c.dow[int(t.Weekday())]
	if c.domStar && c.dowStar {
		return true
	}
	if c.domStar {
		return dowMatch
	}
	if c.dowStar {
		return domMatch
	}
	return domMatch || dowMatch
}

func taskLastRunMinute(task map[string]any, location *time.Location) (time.Time, bool) {
	raw, _ := task["lastRunTime"].(string)
	raw = strings.TrimSpace(raw)
	if raw == "" {
		return time.Time{}, false
	}
	for _, layout := range []string{"2006-01-02 15:04:05", time.RFC3339} {
		if parsed, err := time.ParseInLocation(layout, raw, location); err == nil {
			return parsed.Truncate(time.Minute), true
		}
	}
	return time.Time{}, false
}

func (s *rpaScheduler) listTasks(ctx context.Context, token string) ([]map[string]any, error) {
	if s.backend == "" {
		return nil, fmt.Errorf("缺少服务地址")
	}
	body := strings.NewReader("{}")
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, strings.TrimRight(s.backend, "/")+"/rpa/list", body)
	if err != nil {
		return nil, err
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Authorization", "Bearer "+token)
	client := s.client
	if client == nil {
		client = &http.Client{Timeout: 8 * time.Second}
	}
	resp, err := client.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()
	payload, err := io.ReadAll(io.LimitReader(resp.Body, 16<<20))
	if err != nil {
		return nil, err
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return nil, fmt.Errorf("读取定时任务失败（HTTP %d）", resp.StatusCode)
	}
	var reply struct {
		Success bool            `json:"success"`
		Msg     string          `json:"msg"`
		Data    json.RawMessage `json:"data"`
	}
	if err := json.Unmarshal(payload, &reply); err != nil {
		return nil, err
	}
	if !reply.Success {
		if reply.Msg == "" {
			reply.Msg = "服务端拒绝读取定时任务"
		}
		return nil, fmt.Errorf("%s", reply.Msg)
	}
	var tasks []map[string]any
	if len(reply.Data) > 0 && string(reply.Data) != "null" {
		if err := json.Unmarshal(reply.Data, &tasks); err != nil {
			return nil, err
		}
	}
	return tasks, nil
}

func (s *rpaScheduler) tick(ctx context.Context, now time.Time) {
	token := ""
	if s.token != nil {
		token = strings.TrimSpace(s.token())
	}
	if token == "" {
		return
	}
	tasks, err := s.listTasks(ctx, token)
	if err != nil {
		message := err.Error()
		if message != s.lastErr {
			log.Printf("定时任务轮询失败：%s", message)
			s.lastErr = message
		}
		return
	}
	s.lastErr = ""

	minuteKey := now.In(time.Local).Format("2006-01-02T15:04")
	if s.fired == nil {
		s.fired = make(map[string]string)
	}
	// Only the current minute matters for de-duplication.
	for id, key := range s.fired {
		if key != minuteKey {
			delete(s.fired, id)
		}
	}
	minuteStart := now.In(time.Local).Truncate(time.Minute)

	for _, task := range tasks {
		id, _ := task["id"].(string)
		if strings.TrimSpace(id) == "" {
			continue
		}
		frequency, _ := task["frequency"].(string)
		if frequency != "daily" && frequency != "weekly" && frequency != "cron" {
			continue
		}
		status, _ := task["status"].(string)
		if status == "running" || status == "paused" {
			continue
		}
		expr, _ := task["cronExpr"].(string)
		spec, ok := parseCron(strings.TrimSpace(expr))
		if !ok || !spec.matches(now.In(time.Local)) {
			continue
		}
		if lastRun, ok := taskLastRunMinute(task, time.Local); ok && lastRun.Equal(minuteStart) {
			continue
		}
		if s.fired[id] == minuteKey {
			continue
		}
		s.fired[id] = minuteKey
		if err := s.run(task); err != nil {
			name, _ := task["name"].(string)
			if strings.TrimSpace(name) == "" {
				name = id
			}
			log.Printf("定时任务「%s」触发失败：%v", name, err)
		}
	}
}

func (s *rpaScheduler) runLoop(ctx context.Context, interval time.Duration) {
	if interval <= 0 {
		interval = 10 * time.Second
	}
	ticker := time.NewTicker(interval)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case now := <-ticker.C:
			s.tick(ctx, now)
		}
	}
}

func (s *Shell) rpaSchedulerToken() string {
	token, _ := s.host.token.Load().(string)
	return token
}

func (s *Shell) rpaSchedulerRunTask(task map[string]any) error {
	_, err := s.Invoke("runRpaTask", map[string]any{"task": task})
	return err
}

func (s *Shell) startRpaScheduler() {
	s.rpaSchedMu.Lock()
	defer s.rpaSchedMu.Unlock()
	if s.rpaSchedCancel != nil {
		return
	}
	ctx, cancel := context.WithCancel(context.Background())
	s.rpaSchedCancel = cancel
	scheduler := &rpaScheduler{
		backend: strings.TrimRight(s.host.backend, "/"),
		token:   s.rpaSchedulerToken,
		run:     s.rpaSchedulerRunTask,
		client:  &http.Client{Timeout: 8 * time.Second},
		fired:   make(map[string]string),
	}
	go scheduler.runLoop(ctx, 10*time.Second)
}

func (s *Shell) stopRpaScheduler() {
	s.rpaSchedMu.Lock()
	cancel := s.rpaSchedCancel
	s.rpaSchedCancel = nil
	s.rpaSchedMu.Unlock()
	if cancel != nil {
		cancel()
	}
}
