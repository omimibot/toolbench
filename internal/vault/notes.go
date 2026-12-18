package vault

import (
	"encoding/hex"
	"encoding/json"
	"errors"
	"slices"
	"strings"
	"time"

	"github.com/omimibot/toolbench/internal/auth2fa"
)

type Note struct {
	ID        string    `json:"id"`
	Title     string    `json:"title"`
	Tags      []string  `json:"tags"`
	Body      string    `json:"body"`
	UpdatedAt time.Time `json:"updated_at"`
}

type payload struct {
	Accounts []auth2fa.Account `json:"accounts"`
	Notes    []Note            `json:"notes"`
}

// Preserve the original encrypted account array until notes are added.
func (p payload) encode() ([]byte, error) {
	if len(p.Notes) == 0 {
		return json.Marshal(p.Accounts)
	}
	return json.Marshal(p)
}

func (p *payload) decode(b []byte) error {
	if len(b) > 0 && b[0] == '[' {
		return json.Unmarshal(b, &p.Accounts)
	}
	if json.Unmarshal(b, p) != nil || p.Accounts == nil {
		return invalid
	}
	seen := map[string]bool{}
	for _, n := range p.Notes {
		if n.ID == "" || seen[n.ID] || strings.TrimSpace(n.Title) == "" {
			return invalid
		}
		seen[n.ID] = true
	}
	return nil
}

func (m *Manager) Notes(token string) ([]Note, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if err := m.check(token, true); err != nil {
		return nil, err
	}
	list := append([]Note{}, m.notes...)
	for i := range list {
		list[i].Tags = slices.Clone(list[i].Tags)
	}
	return list, nil
}

func (m *Manager) EditNote(token string, n Note, remove bool) (Note, error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if err := m.check(token, true); err != nil {
		return Note{}, err
	}
	n.Title = strings.TrimSpace(n.Title)
	if !remove && n.Title == "" {
		return Note{}, errors.New("enter a note title")
	}
	n.Tags = append([]string{}, n.Tags...)
	n.UpdatedAt = m.now().UTC()
	next := slices.Clone(m.notes)
	if n.ID == "" && !remove {
		n.ID = hex.EncodeToString(random(16))
		next = append(next, n)
	} else {
		i := slices.IndexFunc(next, func(v Note) bool { return v.ID == n.ID })
		if i < 0 {
			return Note{}, errors.New("note not found")
		}
		if remove {
			next = slices.Delete(next, i, i+1)
		} else {
			next[i] = n
		}
	}
	if err := m.savePayload(m.env, m.key, payload{m.accounts, next}); err != nil {
		return Note{}, err
	}
	return n, nil
}
