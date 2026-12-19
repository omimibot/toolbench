package tools

import (
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
)

func TestHexView(t *testing.T) {
	path := filepath.Join(t.TempDir(), "input")
	if err := os.WriteFile(path, []byte("zaaa\x00"), 0600); err != nil {
		t.Fatal(err)
	}
	m, e := HexView(HexRequest{Path: path, Offset: 1, Length: 4, OtherData: "emFhYg==", Search: "61 61", SearchMode: "hex"})
	if e != nil || !strings.HasPrefix(m["output"].(string), "00000001: 61 61 61 00") || !strings.HasSuffix(m["output"].(string), "aaa.\n") || !reflect.DeepEqual(m["matches"], []int{1, 2}) || !reflect.DeepEqual(m["differences"], []int{3, 4}) {
		t.Fatal(m, e)
	}
	if e := os.Truncate(path, 64<<20+1); e != nil {
		t.Fatal(e)
	}
	for _, q := range []HexRequest{{Path: path}, {Offset: -1}, {Length: 16385}, {Data: "!"}, {Search: "a", SearchMode: "hex"}, {Search: strings.Repeat("ab ", 30000), SearchMode: "hex"}} {
		if _, e := HexView(q); e == nil {
			t.Fatal(q)
		}
	}
}
