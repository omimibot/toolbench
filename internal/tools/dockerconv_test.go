package tools

import (
	"strings"
	"testing"
)

func TestDockerCompose(t *testing.T) {
	m, e := DockerCompose(Source{`docker run --rm -d --name web -p8080:80 --publish=9000:90 -e 'MSG=a b' --env=SECRET -v cache:/data --restart always --network host -w /app -u 123 --entrypoint sh --label foo=bar --cap-add NET_ADMIN --read-only -m512m --cpus=1.5 alpine -c 'echo "$MSG"'`})
	if e != nil || len(m["warnings"].([]string)) != 1 {
		t.Fatal(m, e)
	}
	for _, s := range []string{"web:", `image: "alpine"`, "ports:", "8080:80", "9000:90", "MSG=a b", "SECRET", "cache: {}", "restart:", "network_mode:", "working_dir:", "user:", "entrypoint:", "labels:", "cap_add:", "read_only: true", "mem_limit:", "cpus:", "command:", "$$MSG"} {
		if !strings.Contains(m["output"].(string), s) {
			t.Fatal(s, m)
		}
	}
	for _, s := range []string{"docker run -p", "run image", "docker run 'bad", "docker run --name '../' image"} {
		if _, e := DockerCompose(Source{s}); e == nil {
			t.Fatal(s)
		}
	}
}
