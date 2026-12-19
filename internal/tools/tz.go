package tools

import (
	"errors"
	"strconv"
	"strings"
	"time"
	_ "time/tzdata" // Supply DST rules on systems without zoneinfo.
)

type TimezoneRequest struct{ Input, Other string }

func timestamp(s string, now time.Time) (time.Time, error) {
	s = strings.TrimSpace(s)
	if s == "" || strings.EqualFold(s, "now") {
		return now, nil
	}
	if n, e := strconv.ParseInt(s, 10, 64); e == nil {
		if len(strings.TrimLeft(s, "+-")) > 10 {
			return time.UnixMilli(n).UTC(), nil
		}
		return time.Unix(n, 0).UTC(), nil
	}
	for _, layout := range []string{time.RFC3339Nano, "2006-01-02T15:04Z07:00", "2006-01-02T15:04:05", "2006-01-02T15:04", time.DateOnly} {
		if t, e := time.Parse(layout, s); e == nil {
			return t.UTC(), nil
		}
	}
	return time.Time{}, errors.New("expected ISO 8601, Unix seconds or milliseconds, or now")
}

func dateDifference(a, b time.Time) M {
	if b.Before(a) {
		a, b = b, a
	}
	whole := b.Unix() - a.Unix()
	fraction := b.Nanosecond() - a.Nanosecond()
	if fraction < 0 {
		whole--
		fraction += 1e9
	}
	seconds := float64(whole) + float64(fraction)/1e9
	days := int(whole / 86400)
	business := days / 7 * 5
	for i := 0; i < days%7; i++ {
		w := a.AddDate(0, 0, i).Weekday()
		if w != time.Saturday && w != time.Sunday {
			business++
		}
	}
	return M{
		"days":           days,
		"weeks":          days / 7,
		"remainder_days": days % 7,
		"business_days":  business,
		"hours":          seconds / 3600,
		"minutes":        seconds / 60,
		"seconds":        seconds,
	}
}

func Timezones(q TimezoneRequest) (M, error) {
	now := time.Now().UTC()
	t, e := timestamp(q.Input, now)
	if e != nil {
		return nil, e
	}
	var zones []M
	for _, z := range []struct {
		name  string
		hours int
	}{
		{"UTC", 0},
		{"Asia/Shanghai", 8},
		{"Asia/Tokyo", 9},
		{"Asia/Singapore", 8},
		{"Europe/London", 0},
		{"Europe/Berlin", 1},
		{"America/New_York", -5},
		{"America/Chicago", -6},
		{"America/Los_Angeles", -8},
		{"Australia/Sydney", 10},
	} {
		loc, err := time.LoadLocation(z.name)
		if err != nil {
			loc = time.FixedZone(z.name, z.hours*3600)
		}
		local := t.In(loc)
		midnight := time.Date(local.Year(), local.Month(), local.Day(), 0, 0, 0, 0, time.UTC)
		zones = append(zones, M{
			"zone":           z.name,
			"local":          local.Format(time.DateTime),
			"rfc3339":        local.Format(time.RFC3339Nano),
			"offset":         local.Format("-07:00"),
			"day_delta":      int(midnight.Sub(t.Truncate(24*time.Hour)) / (24 * time.Hour)),
			"business_hours": local.Hour() >= 9 && local.Hour() < 18 && local.Weekday() != time.Saturday && local.Weekday() != time.Sunday,
			"fallback":       err != nil,
		})
	}
	out := M{"zones": zones}
	if strings.TrimSpace(q.Other) != "" {
		other, e := timestamp(q.Other, now)
		if e != nil {
			return nil, e
		}
		out["diff"] = dateDifference(t, other)
	}
	return out, nil
}
