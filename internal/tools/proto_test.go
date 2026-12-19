package tools

import (
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"strings"
	"testing"
)

func TestProtobuf(t *testing.T) {
	d, e := Protobuf(ProtoRequest{Input: "089601 11000000000000f03f 1a020803 250000803f 2a026869"})
	if e != nil {
		t.Fatal(e)
	}
	f := d["fields"].([]M)
	if f[0]["sint64"] != "75" || f[1]["float64"] != 1.0 || f[2]["nested"].([]M)[0]["sint64"] != "-2" || f[3]["float32"] != float32(1) || f[4]["utf8"] != "hi" {
		t.Fatal(f)
	}
	if _, e := Protobuf(ProtoRequest{"CJYB", "base64"}); e != nil {
		t.Fatal(e)
	}
	for _, s := range []string{"00", "08ff", "0a05ab", "0b", "09", "0d", "xz", strings.Repeat("0801", 1001), strings.Repeat("00", 1<<20+1)} {
		if _, e := Protobuf(ProtoRequest{Input: s}); e == nil {
			t.Fatal(len(s))
		}
	}
	b := []byte{8, 1}
	for i := 0; i < 20; i++ {
		b = append(binary.AppendUvarint([]byte{10}, uint64(len(b))), b...)
	}
	d, e = Protobuf(ProtoRequest{Input: hex.EncodeToString(b)})
	encoded, _ := json.Marshal(d)
	if e != nil || strings.Count(string(encoded), "\"nested\"") != 15 {
		t.Fatal(e)
	}
}
