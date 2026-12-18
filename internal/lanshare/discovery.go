package lanshare

import (
	"context"
	"encoding/json"
	"net"
	"net/url"
	"os"
	"strconv"
	"time"
)

const beaconPort = 47853

type Peer struct {
	Name, URL, ID string
	seen          time.Time
}

type network struct {
	ip, broadcast net.IP
	subnet        *net.IPNet
	raw           string
}

// Direct each beacon to the selected interface's own IPv4 subnet.
func networks(urls []string) []network {
	var result []network
	addrs, _ := net.InterfaceAddrs()
	for _, raw := range urls {
		u, _ := url.Parse(raw)
		ip := net.ParseIP(u.Hostname()).To4()
		if ip == nil || ip.IsLoopback() {
			continue
		}
		for _, a := range addrs {
			local, subnet, err := net.ParseCIDR(a.String())
			if err != nil || !ip.Equal(local) || len(subnet.Mask) != 4 {
				continue
			}
			ones, _ := subnet.Mask.Size()
			if ones < 1 || ones > 30 {
				continue
			}
			broadcast := make(net.IP, 4)
			for i := range broadcast {
				broadcast[i] = ip[i] | ^subnet.Mask[i]
			}
			result = append(result, network{ip, broadcast, subnet, raw})
		}
	}
	return result
}

func (s *session) discover() {
	addresses := networks(s.state.URLs)
	if len(addresses) == 0 {
		return
	}
	conn, e := net.ListenUDP("udp4", &net.UDPAddr{Port: beaconPort})
	if e != nil {
		return
	}
	defer conn.Close()
	stop := context.AfterFunc(s.ctx, func() { conn.Close() })
	defer stop()
	name, _ := os.Hostname()
	var next time.Time
	var buf [1024]byte
	for s.ctx.Err() == nil {
		if time.Now().After(next) {
			for _, lan := range addresses {
				out, e := net.DialUDP("udp4", &net.UDPAddr{IP: lan.ip}, &net.UDPAddr{IP: lan.broadcast, Port: beaconPort})
				if e == nil {
					b, _ := json.Marshal(Peer{Name: name, URL: lan.raw, ID: s.id})
					out.Write(b)
					out.Close()
				}
			}
			next = time.Now().Add(4 * time.Second)
			conn.SetReadDeadline(next)
		}
		n, from, err := conn.ReadFromUDP(buf[:])
		if err != nil {
			if ne, ok := err.(net.Error); ok && ne.Timeout() {
				continue
			}
			return
		}
		s.acceptBeacon(addresses, from.IP, buf[:n])
	}
}

func (s *session) acceptBeacon(addresses []network, ip net.IP, data []byte) {
	local := false
	for _, lan := range addresses {
		if lan.subnet.Contains(ip) {
			local = true
			break
		}
	}
	if !local {
		return
	}
	var p Peer
	if json.Unmarshal(data, &p) != nil || p.ID == s.id || len(p.ID) != 32 || len(p.Name) > 255 {
		return
	}
	u, e := url.Parse(p.URL)
	if e != nil {
		return
	}
	port, e := strconv.ParseUint(u.Port(), 10, 16)
	if e != nil || port == 0 || p.URL != "http://"+net.JoinHostPort(ip.String(), u.Port()) {
		return
	}
	p.seen = time.Now()
	s.mu.Lock()
	for id, v := range s.peers {
		if time.Since(v.seen) > 12*time.Second {
			delete(s.peers, id)
		}
	}
	if len(s.peers) < 64 {
		s.peers[p.ID] = p
	}
	s.mu.Unlock()
}
