package tools

import (
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"math"
	"strconv"
	"strings"
	"unicode"
	"unicode/utf8"
)

type ProtoRequest struct{ Input, Encoding string }

func Protobuf(q ProtoRequest) (M, error) {
	s := strings.Map(func(r rune) rune {
		if unicode.IsSpace(r) {
			return -1
		}
		return r
	}, q.Input)
	var data []byte
	var err error
	switch q.Encoding {
	case "", "hex":
		data, err = hex.DecodeString(strings.TrimPrefix(s, "0x"))
	case "base64":
		data, err = base64.StdEncoding.DecodeString(s)
		if err != nil {
			data, err = base64.RawStdEncoding.DecodeString(s)
		}
	default:
		return nil, errors.New("choose hex or base64")
	}
	if err != nil || len(data) == 0 || len(data) > 1<<20 {
		return nil, errors.New("expected encoded protobuf bytes up to 1 MiB")
	}
	budget := 1000
	fields, err := wireFields(data, 1, &budget)
	if err != nil {
		return nil, err
	}
	return M{"bytes": len(data), "fields": fields}, nil
}

func wireFloat(f float64, bits int) any {
	if math.IsInf(f, 0) || math.IsNaN(f) {
		return strconv.FormatFloat(f, 'g', -1, bits)
	}
	if bits == 32 {
		return float32(f)
	}
	return f
}

var malformedWire = errors.New("invalid or truncated protobuf field")
var wireLimit = errors.New("protobuf exceeds 1000 fields")

func wireFields(data []byte, depth int, budget *int) ([]M, error) {
	var fields []M
	for len(data) > 0 {
		tag, n := binary.Uvarint(data)
		if n <= 0 || tag>>3 == 0 || tag>>3 >= 1<<29 {
			return nil, malformedWire
		}
		data = data[n:]
		if *budget == 0 {
			return nil, wireLimit
		}
		*budget--
		f := M{"number": tag >> 3, "wire": tag & 7}
		switch tag & 7 {
		case 0:
			v, n := binary.Uvarint(data)
			if n <= 0 {
				return nil, malformedWire
			}
			data = data[n:]
			// Decimal strings preserve all 64 bits in JavaScript.
			f["uint64"] = strconv.FormatUint(v, 10)
			f["int64"] = strconv.FormatInt(int64(v), 10)
			f["sint64"] = strconv.FormatInt(int64(v>>1)^-int64(v&1), 10)
		case 1:
			if len(data) < 8 {
				return nil, malformedWire
			}
			v := binary.LittleEndian.Uint64(data)
			data = data[8:]
			f["uint64"] = strconv.FormatUint(v, 10)
			f["float64"] = wireFloat(math.Float64frombits(v), 64)
		case 2:
			size, n := binary.Uvarint(data)
			if n <= 0 || size > uint64(len(data)-n) {
				return nil, malformedWire
			}
			end := n + int(size)
			payload := data[n:end]
			data = data[end:]
			preview := payload[:min(len(payload), 64)]
			f["length"] = size
			f["hex"] = hex.EncodeToString(preview)
			if utf8.Valid(payload) {
				for !utf8.Valid(preview) {
					preview = preview[:len(preview)-1]
				}
				f["utf8"] = string(preview)
			}
			if len(payload) > 0 && depth < 16 {
				// Commit speculative fields only for a complete nested message.
				remaining := *budget
				nested, e := wireFields(payload, depth+1, &remaining)
				if e == wireLimit {
					return nil, e
				}
				if e == nil {
					f["nested"] = nested
					*budget = remaining
				}
			}
		case 5:
			if len(data) < 4 {
				return nil, malformedWire
			}
			v := binary.LittleEndian.Uint32(data)
			data = data[4:]
			f["uint32"] = v
			f["float32"] = wireFloat(float64(math.Float32frombits(v)), 32)
		default:
			return nil, errors.New("unsupported wire type (expected 0, 1, 2 or 5)")
		}
		fields = append(fields, f)
	}
	return fields, nil
}
