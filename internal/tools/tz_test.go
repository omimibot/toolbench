package tools

import "testing"

func TestTimezones(t *testing.T) {
	d, e := Timezones(TimezoneRequest{"2024-03-08T14:00:00Z", "2024-03-11T14:30:00Z"})
	if e != nil {
		t.Fatal(e)
	}
	diff := d["diff"].(M)
	zones := d["zones"].([]M)
	if len(zones) != 10 || zones[6]["offset"] != "-05:00" || zones[6]["business_hours"] != true || zones[9]["day_delta"] != 1 || diff["business_days"] != 1 || diff["hours"] != 72.5 {
		t.Fatal(d)
	}
	d, e = Timezones(TimezoneRequest{"1719835200", "1719835200000"})
	if e != nil || d["zones"].([]M)[6]["offset"] != "-04:00" || d["diff"].(M)["seconds"] != 0.0 {
		t.Fatal(d, e)
	}
	if _, e := Timezones(TimezoneRequest{"now", "oops"}); e == nil {
		t.Fatal("invalid date")
	}
}
