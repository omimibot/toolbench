package tools

import (
	"context"
	"errors"
	"math"
	"net"
	"net/http"
	"os"
	"sort"
	"strings"
	"time"
)

func check(ctx context.Context, t string) error {
	scheme, address, _ := strings.Cut(t, ":")
	address = strings.TrimPrefix(address, "//")
	switch scheme {
	case "file":
		_, e := os.Stat(address)
		return e
	case "tcp":
		c, e := new(net.Dialer).DialContext(ctx, "tcp", address)
		if e == nil {
			c.Close()
		}
		return e
	case "dns":
		_, e := net.DefaultResolver.LookupHost(ctx, address)
		return e
	case "http", "https":
		q, e := http.NewRequestWithContext(ctx, "GET", t, nil)
		if e != nil {
			return e
		}
		res, e := http.DefaultClient.Do(q)
		if e != nil {
			return e
		}
		res.Body.Close()
		if res.StatusCode >= 400 {
			return errors.New(res.Status)
		}
		return nil
	}
	return errors.New("use tcp://, http(s)://, dns:// or file:")
}

func ProbeContext(ctx context.Context, r Request) (M, error) {
	n := max(1, r.Samples)
	if n > 100 || r.Samples < 0 {
		return nil, errors.New("choose 1–100 samples")
	}
	var times []float64
	ok := 0
	m := M{}
	for i := 0; i < n; i++ {
		if ctx.Err() != nil {
			return nil, ctx.Err()
		}
		c, cancel := context.WithTimeout(ctx, 3*time.Second)
		start := time.Now()
		e := check(c, r.Target)
		times = append(times, float64(time.Since(start))/1e6)
		cancel()
		if e == nil {
			ok++
		} else {
			m["last_error"] = e.Error()
		}
	}
	m["success_rate"] = float64(ok) / float64(n)
	m["latencies_ms"] = append([]float64{}, times...)
	sort.Float64s(times)
	m["min_ms"] = times[0]
	m["max_ms"] = times[n-1]
	m["p50_ms"] = times[(n-1)/2]
	m["p95_ms"] = times[int(math.Ceil(.95*float64(n)))-1]
	return m, nil
}
