package tools

import (
	"errors"
	"math"
	"slices"
	"strconv"
	"strings"
)

var factors = map[string]map[string]float64{
	"length":      {"mm": .001, "cm": .01, "m": 1, "km": 1000, "in": .0254, "ft": .3048, "yd": .9144, "mi": 1609.344, "nmi": 1852},
	"mass":        {"mg": 1e-6, "g": .001, "kg": 1, "t": 1000, "oz": .028349523125, "lb": .45359237, "st": 6.35029318},
	"temperature": {"C": 1, "F": 5.0 / 9, "K": 1},
	"area":        {"mm²": 1e-6, "cm²": .0001, "m²": 1, "km²": 1e6, "ha": 1e4, "acre": 4046.8564224, "ft²": .09290304, "in²": .00064516, "mi²": 2589988.110336},
	"volume":      {"mL": .001, "L": 1, "m³": 1000, "cm³": .001, "gal (US)": 3.785411784, "qt (US)": .946352946, "fl oz (US)": .0295735295625, "ft³": 28.316846592},
	"speed":       {"m/s": 1, "km/h": 1 / 3.6, "mph": .44704, "kn": 1852.0 / 3600, "ft/s": .3048},
	"time":        {"ms": .001, "s": 1, "min": 60, "h": 3600, "day": 86400, "week": 604800},
	"angle":       {"rad": 1, "deg": math.Pi / 180, "grad": math.Pi / 200, "turn": 2 * math.Pi},
	"pressure":    {"Pa": 1, "kPa": 1e3, "MPa": 1e6, "bar": 1e5, "atm": 101325, "psi": 6894.757293168, "torr": 101325.0 / 760},
	"energy":      {"J": 1, "kJ": 1000, "cal": 4.184, "kcal": 4184, "Wh": 3600, "kWh": 36e5, "eV": 1.602176634e-19, "BTU": 1055.05585262},
}

func UnitNames() map[string][]string {
	out := map[string][]string{}
	for category, units := range factors {
		for u := range units {
			out[category] = append(out[category], u)
		}
		slices.Sort(out[category])
	}
	return out
}

type UnitRequest struct {
	Category, From, To string
	Value              float64
}

func Units(q UnitRequest) (M, error) {
	units := factors[q.Category]
	if units[q.From] == 0 || units[q.To] == 0 {
		return nil, errors.New("select valid units")
	}
	offsets := map[string]float64{"F": 32, "K": 273.15}
	values := map[string]float64{}
	for u, f := range units {
		v := (q.Value-offsets[q.From])*units[q.From]/f + offsets[u]
		if u == q.From {
			v = q.Value
		}
		if !finiteNumber(v) {
			return nil, errors.New("conversion overflow")
		}
		values[u] = v
	}
	return M{"values": values, "result": values[q.To]}, nil
}

type MathRequest struct {
	Mode, Input     string
	X, Y, Principal float64
	Rate            float64 `json:"annual_rate"`
	Months          int
}

func finiteNumber(v float64) bool { return !math.IsInf(v, 0) && !math.IsNaN(v) }
func Math(q MathRequest) (M, error) {
	out := M{}
	switch q.Mode {
	case "expr":
		if len(q.Input) > 4096 {
			return nil, errors.New("expression exceeds 4096 bytes")
		}
		p := expression{s: q.Input}
		v := p.parse(0, 0)
		if p.bad || p.next() != 0 || p.s != "" {
			return nil, errors.New("invalid expression, domain or nesting")
		}
		out["result"] = v
	case "percent":
		out["percent_of"] = q.X * q.Y / 100
		out["change_percent"], out["ratio_percent"] = nil, nil
		if q.X != 0 {
			out["change_percent"] = (q.Y - q.X) / q.X * 100
		}
		if q.Y != 0 {
			out["ratio_percent"] = q.X / q.Y * 100
		}
	case "loan":
		if q.Principal <= 0 || q.Rate < 0 || q.Months < 1 || q.Months > 1200 {
			return nil, errors.New("use positive principal, nonnegative rate and 1–1200 months")
		}
		n, r := float64(q.Months), q.Rate/1200
		payment, total := q.Principal/n, q.Principal
		if r > 0 {
			payment = q.Principal * (r / -math.Expm1(-n*math.Log1p(r)))
			total = payment * n
		}
		out = M{"monthly_payment": payment, "total_payment": total, "total_interest": total - q.Principal}
	default:
		return nil, errors.New("invalid calculation mode")
	}
	for _, v := range out {
		if f, ok := v.(float64); ok && !finiteNumber(f) {
			return nil, errors.New("undefined or out of range")
		}
	}
	return out, nil
}

type expression struct {
	s   string
	bad bool
}

func (p *expression) next() byte {
	p.s = strings.TrimLeft(p.s, " \t\r\n")
	if len(p.s) == 0 {
		return 0
	}
	return p.s[0]
}
func (p *expression) take(c byte) bool {
	if p.next() != c {
		return false
	}
	p.s = p.s[1:]
	return true
}

var scientific = map[string]func(float64) float64{"sqrt": math.Sqrt, "sin": math.Sin, "cos": math.Cos, "tan": math.Tan, "log10": math.Log10, "ln": math.Log, "abs": math.Abs, "floor": math.Floor, "ceil": math.Ceil, "round": math.Round}

func (p *expression) atom(depth int) float64 {
	if p.take('-') {
		return -p.parse(3, depth)
	}
	if p.take('+') {
		return p.parse(3, depth)
	}
	if p.take('(') {
		v := p.parse(0, depth)
		if !p.take(')') {
			p.bad = true
		}
		return v
	}
	i := 0
	if c := p.next(); c >= 'a' && c <= 'z' {
		for i < len(p.s) && (p.s[i] >= 'a' && p.s[i] <= 'z' || p.s[i] >= '0' && p.s[i] <= '9') {
			i++
		}
		name := p.s[:i]
		p.s = p.s[i:]
		switch name {
		case "pi":
			return math.Pi
		case "e":
			return math.E
		}
		if !p.take('(') {
			p.bad = true
			return 0
		}
		v := p.parse(0, depth)
		if name == "min" || name == "max" {
			for !p.bad && p.take(',') {
				b := p.parse(0, depth)
				if name == "min" {
					v = math.Min(v, b)
				} else {
					v = math.Max(v, b)
				}
			}
		} else if fn := scientific[name]; fn != nil {
			v = fn(v)
		} else {
			p.bad = true
		}
		if !p.take(')') {
			p.bad = true
		}
		return v
	}
	for i < len(p.s) && strings.ContainsRune("0123456789.", rune(p.s[i])) {
		i++
	}
	if i < len(p.s) && (p.s[i] == 'e' || p.s[i] == 'E') {
		i++
		if i < len(p.s) && (p.s[i] == '+' || p.s[i] == '-') {
			i++
		}
		for i < len(p.s) && p.s[i] >= '0' && p.s[i] <= '9' {
			i++
		}
	}
	v, err := strconv.ParseFloat(p.s[:i], 64)
	if err != nil {
		p.bad = true
	}
	p.s = p.s[i:]
	return v
}

// Exponentiation associates right and binds more tightly than unary minus.
func (p *expression) parse(minPrec, depth int) float64 {
	if depth >= 64 || p.bad {
		p.bad = true
		return 0
	}
	a := p.atom(depth + 1)
	for !p.bad && finiteNumber(a) {
		op := p.next()
		prec := 0
		switch op {
		case '+', '-':
			prec = 1
		case '*', '/', '%':
			prec = 2
		case '^':
			prec = 4
		default:
			return a
		}
		if prec < minPrec {
			return a
		}
		p.s = p.s[1:]
		if op != '^' {
			prec++
		}
		b := p.parse(prec, depth+1)
		switch op {
		case '+':
			a += b
		case '-':
			a -= b
		case '*':
			a *= b
		case '/':
			a /= b
		case '%':
			a = math.Mod(a, b)
		case '^':
			a = math.Pow(a, b)
		}
	}
	p.bad = true
	return 0
}
