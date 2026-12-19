package tools

import (
	"crypto/rand"
	"encoding/hex"
	"errors"
	"net"
	"strings"
)

type MACAddressRequest struct{ Input, Mode string }

// Selected prefixes only. Local addresses can be reassigned freely.
var ouiVendors = map[string]string{
	"001CB3": "Apple",
	"A4C361": "Apple",
	"F0D1A9": "Apple",
	"001122": "CIMSYS",
	"000C41": "Cisco",
	"00000C": "Cisco",
	"001422": "Dell",
	"F8BC12": "Dell",
	"001EC9": "Dell",
	"0242AC": "Docker",
	"24A160": "Espressif",
	"24D7EB": "Espressif",
	"30AEA4": "Espressif",
	"B4E62D": "Espressif",
	"18FE34": "Espressif",
	"F4F5D8": "Google",
	"001A4B": "Hewlett Packard",
	"00155D": "Hyper-V",
	"001B21": "Intel",
	"001B77": "Intel",
	"10C595": "Lenovo",
	"A41194": "Lenovo",
	"525400": "QEMU",
	"B827EB": "Raspberry Pi",
	"DCA632": "Raspberry Pi",
	"E45F01": "Raspberry Pi",
	"D83ADD": "Raspberry Pi",
	"00E04C": "Realtek",
	"3C5A37": "Samsung",
	"50C7BF": "TP-Link",
	"C46E1F": "TP-Link",
	"24A43C": "Ubiquiti",
	"F09FC2": "Ubiquiti",
	"000569": "VMware",
	"000C29": "VMware",
	"001C14": "VMware",
	"005056": "VMware",
	"080027": "VirtualBox",
	"00163E": "Xen",
}

func MACAddress(q MACAddressRequest) (M, error) {
	b := make(net.HardwareAddr, 6)
	switch q.Mode {
	case "generate":
		if _, e := rand.Read(b); e != nil {
			return nil, e
		}
		b[0] = b[0]&0xfc | 2
	case "",
		"analyze":
		s := strings.TrimSpace(q.Input)
		var err error
		if len(s) == 12 {
			_, err = hex.Decode(b, []byte(s))
		} else {
			b, err = net.ParseMAC(s)
		}
		if err != nil || len(b) != 6 {
			return nil, errors.New("expected six hexadecimal bytes in colon, hyphen, Cisco dotted or bare format")
		}
	default:
		return nil, errors.New("invalid MAC mode")
	}
	bare := strings.ToUpper(hex.EncodeToString(b))
	colon := strings.ToUpper(b.String())
	vendor := ouiVendors[bare[:6]]
	if vendor == "" {
		vendor = "Unknown"
	}
	eui := net.HardwareAddr{b[0] ^ 2, b[1], b[2], 255, 254, b[3], b[4], b[5]}
	ip := net.IP{0xfe, 0x80, 0, 0, 0, 0, 0, 0}
	return M{
		"colon":      colon,
		"hyphen":     strings.ReplaceAll(colon, ":", "-"),
		"dot":        bare[:4] + "." + bare[4:8] + "." + bare[8:],
		"bare":       bare,
		"oui":        colon[:8],
		"vendor":     vendor,
		"multicast":  b[0]&1 != 0,
		"local":      b[0]&2 != 0,
		"eui64":      strings.ToUpper(eui.String()),
		"link_local": append(ip, eui...).String(),
	}, nil
}
