package tools

import (
	"encoding/base64"
	"errors"
	"net/url"
	"strings"

	"github.com/omimibot/toolbench/internal/qrcode"
)

type QRRequest struct {
	Mode, Input, SSID, Password, Security, Name, Phone, Email, Subject, Body string
	Hidden                                                                   bool
}

func QR(r QRRequest) (M, error) {
	escape := strings.NewReplacer("\\", "\\\\", ";", "\\;", ",", "\\,", ":", "\\:", "\"", "\\\"").Replace
	p := r.Input
	switch r.Mode {
	case "text", "url":
	case "wifi":
		if r.SSID == "" {
			return nil, errors.New("SSID required")
		}
		if r.Security == "" {
			r.Security = "WPA"
		}
		if r.Security != "WPA" && r.Security != "WEP" && r.Security != "nopass" {
			return nil, errors.New("invalid Wi-Fi security")
		}
		p = "WIFI:T:" + r.Security + ";S:" + escape(r.SSID) + ";"
		if r.Security != "nopass" {
			p += "P:" + escape(r.Password) + ";"
		}
		if r.Hidden {
			p += "H:true;"
		}
		p += ";"
	case "mailto":
		if r.Email != "" {
			p = r.Email
		}
		if p != "" {
			p = "mailto:" + strings.ReplaceAll(url.PathEscape(p), "+", "%2B")
			q := url.Values{}
			if r.Subject != "" {
				q.Set("subject", r.Subject)
			}
			if r.Body != "" {
				q.Set("body", r.Body)
			}
			if len(q) > 0 {
				p += "?" + strings.ReplaceAll(q.Encode(), "+", "%20")
			}
		}
	case "tel":
		if r.Phone != "" {
			p = r.Phone
		}
		if p != "" {
			p = "tel:" + p
		}
	case "mecard":
		if r.Name == "" {
			return nil, errors.New("contact name required")
		}
		p = "MECARD:N:" + escape(r.Name) + ";"
		if r.Phone != "" {
			p += "TEL:" + escape(r.Phone) + ";"
		}
		if r.Email != "" {
			p += "EMAIL:" + escape(r.Email) + ";"
		}
		p += ";"
	default:
		return nil, errors.New("unknown QR mode")
	}
	if p == "" {
		return nil, errors.New("empty payload")
	}
	c, e := qrcode.Encode([]byte(p))
	if e != nil {
		return nil, e
	}
	b, e := c.PNG(8)
	if e != nil {
		return nil, e
	}
	return M{"payload": p, "version": c.Version, "png": "data:image/png;base64," + base64.StdEncoding.EncodeToString(b), "svg": c.SVG()}, nil
}
