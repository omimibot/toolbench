package tools

import (
	"fmt"
	"regexp"
	"sort"
	"strings"
)

var serviceName = regexp.MustCompile(`^[a-zA-Z0-9][a-zA-Z0-9_.-]*$`)

// Quote names that YAML readers could interpret as booleans, null or numbers.
func composeName(name string) string {
	switch strings.ToLower(name) {
	case "true", "false", "on", "off", "yes", "no", "y", "n", "null":
		return literal(name)
	}
	if name[0] >= '0' && name[0] <= '9' {
		return literal(name)
	}
	return name
}

func DockerCompose(q Source) (M, error) {
	args, e := shellWords(strings.ReplaceAll(q.Input, "\r\n", "\n"))
	if e != nil {
		return nil, e
	}
	if len(args) < 3 || args[0] != "docker" || args[1] != "run" {
		return nil, fmt.Errorf("expected docker run IMAGE")
	}
	fields := map[string]string{
		"--name": "container_name",
		"-p":     "ports", "--publish": "ports",
		"-e": "environment", "--env": "environment",
		"-v": "volumes", "--volume": "volumes",
		"--restart": "restart", "--network": "network_mode",
		"-w": "working_dir", "--workdir": "working_dir",
		"-u": "user", "--user": "user",
		"--entrypoint": "entrypoint",
		"--label":      "labels", "-l": "labels",
		"--cap-add": "cap_add",
		"-m":        "mem_limit", "--memory": "mem_limit", "--cpus": "cpus",
	}
	values := map[string][]string{}
	warnings := []string{}
	volumes := map[string]bool{}
	args = args[2:]
	for len(args) > 0 && strings.HasPrefix(args[0], "-") {
		arg := args[0]
		flag, value, set := strings.Cut(arg, "=")
		args = args[1:]
		if flag == "--" {
			break
		}
		if flag == "-d" || flag == "--detach" {
			continue
		}
		if flag == "--read-only" {
			if !set {
				value = "true"
			}
			if value != "true" && value != "false" {
				return nil, fmt.Errorf("expected boolean for --read-only")
			}
			values["read_only"] = []string{value}
			continue
		}
		if len(flag) > 2 && fields[flag[:2]] != "" {
			value, flag, set = arg[2:], flag[:2], true
		}
		field := fields[flag]
		if field == "" {
			warnings = append(warnings, "Unmapped flag "+flag)
			switch flag {
			case "--hostname", "-h", "--platform", "--dns", "--add-host", "--env-file", "--mount", "--device", "--security-opt", "--pull", "--log-driver", "--cap-drop", "--pid", "--shm-size":
				if !set && len(args) > 0 {
					args = args[1:]
				}
			}
			continue
		}
		if !set {
			if len(args) == 0 {
				return nil, fmt.Errorf("missing value for %s", flag)
			}
			value, args = args[0], args[1:]
		}
		if field == "volumes" {
			if name, _, ok := strings.Cut(value, ":"); ok && serviceName.MatchString(name) && !(len(name) == 1 && strings.Contains(value, "\\")) {
				volumes[name] = true
			}
		}
		values[field] = append(values[field], value)
	}
	if len(args) == 0 || args[0] == "" {
		return nil, fmt.Errorf("missing image")
	}
	name := "app"
	if names := values["container_name"]; len(names) > 0 {
		name = names[len(names)-1]
		if !serviceName.MatchString(name) {
			return nil, fmt.Errorf("invalid container name")
		}
	}
	quote := func(s string) string { return literal(strings.ReplaceAll(s, "$", "$$")) }
	var out strings.Builder
	fmt.Fprintf(&out, "services:\n  %s:\n    image: %s\n", composeName(name), quote(args[0]))
	values["command"] = args[1:]
	for _, k := range strings.Fields("container_name restart network_mode working_dir user mem_limit cpus read_only ports environment volumes labels cap_add entrypoint command") {
		v := values[k]
		if len(v) == 0 {
			continue
		}
		fmt.Fprintf(&out, "    %s:", k)
		switch k {
		case "ports", "environment", "volumes", "labels", "cap_add", "command", "entrypoint":
			for _, s := range v {
				fmt.Fprintf(&out, "\n      - %s", quote(s))
			}
		case "read_only":
			out.WriteString(" " + v[0])
		default:
			out.WriteString(" " + quote(v[len(v)-1]))
		}
		out.WriteByte('\n')
	}
	if len(volumes) > 0 {
		keys := []string{}
		for k := range volumes {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		out.WriteString("volumes:\n")
		for _, k := range keys {
			fmt.Fprintf(&out, "  %s: {}\n", composeName(k))
		}
	}
	return M{"output": out.String(), "warnings": warnings}, nil
}
