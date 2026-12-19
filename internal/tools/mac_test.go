package tools

import "testing"

func TestMACAddress(t *testing.T) {
	for _, s := range []string{"B8:27:EB:12:34:56", "b8-27-eb-12-34-56", "b827.eb12.3456", "B827EB123456"} {
		d, e := MACAddress(MACAddressRequest{Input: s})
		if e != nil || d["vendor"] != "Raspberry Pi" || d["link_local"] != "fe80::ba27:ebff:fe12:3456" {
			t.Fatal(d, e)
		}
	}
	d, e := MACAddress(MACAddressRequest{Mode: "generate"})
	if e != nil || d["local"] != true || d["multicast"] != false {
		t.Fatal(d, e)
	}
	if _, e := MACAddress(MACAddressRequest{Input: "00:11:22"}); e == nil {
		t.Fatal("short address")
	}
}
