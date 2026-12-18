package tools

import (
	"encoding/binary"
	"encoding/hex"
	"errors"
	"fmt"
	"math"
	"math/bits"
	"regexp"
	"strconv"
	"strings"
)

type CalcRequest struct{ Mode, Input, Speed, Op, Other string }

func Calc(q CalcRequest) (M, error) {
	q.Input = strings.TrimSpace(q.Input)
	switch q.Mode {
	case "bytes":
		return byteCalc(q)
	case "bitwise":
		return bitCalc(q)
	case "float":
		f, e := strconv.ParseFloat(q.Input, 64)
		if e != nil {
			return nil, e
		}
		f32, _ := strconv.ParseFloat(q.Input, 32)
		return M{"float32": floatFields(uint64(math.Float32bits(float32(f32))), 8, 23), "float64": floatFields(math.Float64bits(f), 11, 52)}, nil
	}
	return nil, errors.New("invalid mode")
}

func floatFields(v uint64, exp, frac int) M {
	mask := 1<<exp - 1
	bias := mask >> 1
	b := int(v>>frac) & mask
	mant := v & (1<<frac - 1)
	var unbiased any = max(b, 1) - bias
	if b == mask {
		unbiased = nil
	}
	return M{
		"sign":              v >> (exp + frac),
		"biased_exponent":   b,
		"unbiased_exponent": unbiased,
		"mantissa":          fmt.Sprintf("%0*b", frac, mant),
		"hex":               fmt.Sprintf("0x%0*X", (1+exp+frac)/4, v),
		"nan":               b == mask && mant != 0,
		"inf":               b == mask && mant == 0,
		"subnormal":         b == 0 && mant != 0,
	}
}

func integer(s string) (uint64, error) {
	s = strings.TrimSpace(s)
	neg := strings.HasPrefix(s, "-")
	s = strings.TrimPrefix(s, "-")
	base := 10
	if len(s) > 2 {
		switch strings.ToLower(s[:2]) {
		case "0x":
			base = 16
		case "0o":
			base = 8
		case "0b":
			base = 2
		}
		if base != 10 {
			s = s[2:]
		}
	}
	n, e := strconv.ParseUint(s, base, 64)
	if neg {
		if n > 1<<63 {
			return 0, errors.New("signed integer overflow")
		}
		n = -n
	}
	return n, e
}

func bitCalc(q CalcRequest) (M, error) {
	n, e := integer(q.Input)
	if e != nil {
		return nil, e
	}
	if q.Op != "" {
		b, e := integer(q.Other)
		if e != nil {
			return nil, e
		}
		switch q.Op {
		case "and":
			n &= b
		case "or":
			n |= b
		case "xor":
			n ^= b
		case "shl":
			n <<= b
		case "shr":
			n >>= b
		default:
			return nil, errors.New("invalid operation")
		}
	}
	big := binary.BigEndian.AppendUint64(nil, n)
	little := binary.LittleEndian.AppendUint64(nil, n)
	var groups []string
	for _, v := range big {
		groups = append(groups, fmt.Sprintf("%08b", v))
	}
	return M{
		"unsigned": strconv.FormatUint(n, 10),
		"signed":   strconv.FormatInt(int64(n), 10),
		"binary": strings.Join(groups,
			" "),
		"hex":           fmt.Sprintf("0x%016X", n),
		"octal":         fmt.Sprintf("0o%o", n),
		"big_endian":    hex.EncodeToString(big),
		"little_endian": hex.EncodeToString(little),
		"popcount":      bits.OnesCount64(n),
	}, nil
}

var quantity = regexp.MustCompile(`(?i)^([0-9]+(?:\.[0-9]+)?)\s*([kmgtpe]?)(i?)(b|bps|b/s)?$`)

func amount(s string, speed bool) (float64, error) {
	m := quantity.FindStringSubmatch(strings.TrimSpace(s))
	if m == nil || !speed && len(m[4]) > 1 || m[3] != "" && m[2] == "" {
		return 0, errors.New("expected size in bytes or speed in Mbps")
	}
	v, e := strconv.ParseFloat(m[1], 64)
	base := 1000.
	if m[3] != "" {
		base = 1024
	}
	if m[2] != "" {
		v *= math.Pow(base, float64(strings.Index(" KMGTPE", strings.ToUpper(m[2]))))
	} else if speed && m[4] == "" {
		v *= 1e6
	}
	if e != nil || v > 1e24 || speed && v < 1 {
		return 0, errors.New("quantity out of range")
	}
	return v, nil
}

func byteCalc(q CalcRequest) (M, error) {
	n, e := amount(q.Input, false)
	if e != nil {
		return nil, e
	}
	si, iec := M{}, M{}
	for i, k := range "KMGTPE" {
		si[string(k)+"B"] = n / math.Pow(1000, float64(i+1))
		iec[string(k)+"iB"] = n / math.Pow(1024, float64(i+1))
	}
	speeds := []string{"10 Mbps", "100 Mbps", "1 Gbps", "10 Gbps"}
	if q.Speed != "" {
		speeds = append(speeds, q.Speed)
	}
	times := []M{}
	for _, s := range speeds {
		v, e := amount(s, true)
		if e != nil {
			return nil, e
		}
		times = append(times, M{"bps": v, "seconds": 8 * n / v})
	}
	return M{"bytes": n, "si": si, "iec": iec, "transfer": times}, nil
}
