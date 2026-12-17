const $ = (s) => document.querySelector(s),
  root = document.documentElement;
const esc = (s) =>
  String(s ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
const paths = {
  Overview: "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  Network: "M2 12h5l3-8 4 16 3-8h5",
  CTF: "M8 5l-6 7 6 7m8-14 6 7-6 7M14 3l-4 18",
  Disk: "M3 14l3-10h12l3 10v6H3zm0 0h18M7 17h.1m3 0h.1",
  Logs: "M5 2h10l4 4v16H5zM9 9h6M9 13h6M9 17h4",
  Security: "M12 2l8 3v6q0 7-8 11-8-4-8-11V5zM8 11l3 3 5-5",
  Dev: "M2 4h20v16H2zM6 9l3 3-3 3m6 0h5",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 1 1 14 0M15 15l6 6",
  moon: "M21 14A9 9 0 0 1 10 3a9 9 0 1 0 11 11z",
  sun: "M17 12a5 5 0 1 0-10 0 5 5 0 1 0 10 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1 1m12 12 1 1M5 19l1-1M18 6l1-1",
  refresh: "M20 11a8 8 0 1 0-2 7M20 4v7h-7",
  host: "M2 4h20v13H2zM8 21h8m-4-4v4",
  memory:
    "M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3",
  ports: "M9 2h6v6H9zM2 16h6v6H2zM16 16h6v6h-6zM12 8v4M5 16v-4h14v4",
  copy: "M8 8h12v14H8zM4 16V3h11",
  upload: "M12 16V3m-5 5 5-5 5 5M3 15v6h18v-6",
  play: "M7 4l12 8-12 8z",
  plus: "M12 4v16M4 12h16",
};
const icon = (k) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[k]}"/></svg>`;
const badge = (k) => `<span class="badge">${icon(k)}</span>`;
const pages = ["Overview", "Network", "CTF", "Disk", "Logs", "Security", "Dev"];
const titles = [
  "Overview",
  "Net & Probes",
  "CTF & Crypto",
  "Disk & Dupes",
  "Logs & Forensics",
  "Security Suite",
  "Dev Studio",
];
const groups = [
  [],
  ["Latency probe"],
  ["Recipe", "Auto decode", "XOR & crib", "Binary inspector"],
  ["Disk usage", "Duplicates"],
  ["Log analysis", "CTF forensics"],
  ["Regex ReDoS", "Archive audit", "Ignore drift"],
  ["JWT", "JSON", "Text diff", "Timestamp", "Hash verify"],
];
const api = async (path, data) => {
  const res = await fetch(
    "/api/" + path,
    data
      ? {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "X-Toolbench-Token": $("meta[name=toolbench-token]").content,
          },
          body: JSON.stringify(data),
        }
      : {},
  );
  const result = await res.json();
  if (!res.ok) throw Error(result.error);
  return result;
};
let timer;
function snack(msg) {
  const a = $("aside");
  a.textContent = msg;
  a.hidden = false;
  clearTimeout(timer);
  timer = setTimeout(() => (a.hidden = true), 2600);
}
function theme() {
  root.classList.toggle("dark", localStorage.dark === "true");
  root.dataset.seed = localStorage.seed || "Blue";
  $("#theme").innerHTML = icon(
    root.classList.contains("dark") ? "sun" : "moon",
  );
}
theme();
$("#theme").onclick = () => {
  localStorage.dark = localStorage.dark !== "true";
  theme();
};
$("#seed").innerHTML = "<span></span>";
const colors = $("#colors"),
  palette = $("#palette");
$("#seed").onclick = () => {
  colors.innerHTML = "<h2>Theme color</h2>";
  for (const [key, name, color] of [
    ["Blue", "Google Blue", "#0b57d0"],
    ["Teal", "Teal", "#006b61"],
    ["Green", "Forest Green", "#326b36"],
    ["Violet", "Violet", "#6842bb"],
  ]) {
    const b = document.createElement("button");
    b.innerHTML = `<svg viewBox="0 0 20 20"><circle cx="10" cy="10" r="9" fill="${color}"/></svg>${name} ${root.dataset.seed === key ? "✓" : ""}`;
    b.onclick = () => {
      localStorage.seed = key;
      theme();
      colors.close();
    };
    colors.append(b);
  }
  colors.showModal();
};
for (const d of [colors, palette])
  d.onclick = (e) => {
    if (e.target === d) d.close();
  };
function commands() {
  const list = $("#palette section");
  list.replaceChildren();
  groups.forEach((g, i) =>
    (g.length ? g : ["Overview & ports"]).forEach((label, j) => {
      if (
        !(titles[i] + " " + label)
          .toLowerCase()
          .includes($("#palette input").value.toLowerCase())
      )
        return;
      const b = document.createElement("button");
      b.innerHTML = icon(pages[i]) + label;
      b.onclick = () => {
        palette.close();
        go(i, j);
      };
      list.append(b);
    }),
  );
}
$("#search").insertAdjacentHTML("afterbegin", icon("search"));
$("#search").onclick = () => {
  $("#palette input").value = "";
  commands();
  palette.showModal();
};
$("#palette input").oninput = commands;
document.addEventListener("keydown", (e) => {
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "k") {
    e.preventDefault();
    colors.close();
    $("#search").click();
  }
  if (palette.open && e.key === "Enter" && e.target.tagName === "INPUT")
    $("#palette button")?.click();
});
const fmt = (n) => {
  let i = 0;
  while (n >= 1024 && i < 4) {
    n /= 1024;
    i++;
  }
  return Number(n.toFixed(1)) + " " + ["B", "KB", "MB", "GB", "TB"][i];
};
const table = (headers, rows) =>
  `<div class="scroll"><table><thead><tr>${headers.map((h) => "<th>" + h + "</th>").join("")}</tr></thead><tbody>${rows.map((row) => "<tr>" + row.map((c) => "<td>" + c + "</td>").join("") + "</tr>").join("")}</tbody></table>${rows.length ? "" : "<p>No matching entries</p>"}</div>`;
const art = `<svg class="art" viewBox="0 0 180 164" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
<path opacity=".48" d="M0 140l47-24m-33 48 71-36m45 0 50 25M122 53l48-24v-9m-21 78 31-16M28 85l-13-7V58" stroke-dasharray="4 4"/>
<path d="M12 110l78 40 79-40-79-40z" fill="currentColor" opacity=".14"/>
${[74, 50, 26].map((y) => `<g transform="translate(36 ${y})"><path d="M0 24 53 0l53 24v18L53 68 0 42z" fill="var(--primary-container)"/><path d="M53 50l53-26v18L53 68z" fill="currentColor" opacity=".48"/><path d="M0 24l53 26 53-26M53 50v18M8 37l20 10"/><circle cx="44" cy="55" r="2" fill="currentColor"/></g>`).join("")}
<path d="M26 32h12m-6-6v12M150 123h12m-6-6v12"/><circle cx="15" cy="55" r="3"/><circle cx="170" cy="17" r="3"/></svg>`;
async function overview(el) {
  const [s, { ports }] = await Promise.all([api("system"), api("ports")]);
  const d = s.disks?.[0],
    used = d ? 100 * (1 - d.available / d.total) : 0;
  if (!el.isConnected) return;
  $("#updated").innerHTML =
    '<i class="dot"></i>Updated ' + new Date().toLocaleTimeString();
  el.innerHTML = `<div class="stats"><article class="host"><h2>${badge("host")}Local host</h2><b>${esc(s.hostname)}</b><p class="spec">${s.os === "linux" ? "Linux" : "Windows"} · ${s.arch} · ${s.cpus} CPUs<br>${s.go}</p>${art}</article>
<article><h2>${badge("memory")}Process memory</h2><div class="metric">${fmt(s.rss).replace(" ", " <small>")}</small></div><p>Go heap · ${fmt(s.heap)}</p></article>
<article><h2>${badge("Disk")}Disk usage</h2><div class="metric">${Math.round(used)}<small>% used</small></div><progress max="100" value="${used}"></progress><p>${d ? fmt(d.available) + " free of " + fmt(d.total) : "Unavailable"}</p></article></div>
<div class="bottom"><article class="stack"><div class="between"><h2>${icon("ports")}Listening ports <span class="tag">${ports.length}</span></h2><div id="filters" class="row"></div></div><div id="ports"></div></article>
<article class="stack"><h2>${icon("Dev")}Companion tools</h2><div class="tools">${Object.entries(
    s.tools,
  )
    .map(
      ([k, v], i) =>
        `<div class="between"><div class="row">${badge(["CTF", "Disk", "Logs", "Security", "Dev", "Security", "Network"][i])}<code>${k}</code></div><span class="tag ${v ? "good" : "off"}">${v ? "Installed" : "Not found"}</span></div>`,
    )
    .join("")}</div></article></div>
<details><summary>System details</summary><pre>${esc(s.cwd)}\n${esc(s.disks?.map((v) => v.path + " · " + fmt(v.available) + " free of " + fmt(v.total)).join("\n"))}</pre></details>`;
  function filter(key) {
    chips($("#filters"), ["All", "TCP", "UDP"], key, filter);
    $("#ports").innerHTML = table(
      ["Port", "Protocol", "Address", "Process", "PID"],
      ports
        .filter((p) => !key || p.Protocol === ["", "TCP", "UDP"][key])
        .map((p) => [
          `<code>${p.Port}</code>`,
          `<span class="tag ${p.Protocol === "UDP" ? "udp" : ""}">${p.Protocol}</span>`,
          esc(p.Address),
          esc(p.Process) || "—",
          p.PID || "—",
        ]),
    );
  }
  filter(0);
}
function chips(el, labels, active, fn) {
  el.replaceChildren();
  labels.forEach((v, n) => {
    const b = document.createElement("button");
    b.textContent = v;
    b.className = "chip" + (active === n ? " active" : "");
    b.onclick = () => fn(n);
    el.append(b);
  });
}

const field = (name, label, placeholder = "", multi = false) =>
  `<label>${label}<${multi ? "textarea" : "input"} name="${name}" placeholder="${esc(placeholder)}">${multi ? "</textarea>" : ""}</label>`;
const input = (s = "Input", p = "") => field("input", s, p, true);
const local = field(
  "path",
  "Local file path",
  "Absolute path on this computer",
);
const upload = `<div class="row"><label class="file">${icon("upload")}Choose or drop file<input type="file"></label><small id="filename">Up to 4 MB</small></div>`;
const source = local + upload;
const folder = field(
  "path",
  "Directory path",
  "Absolute or relative to the working directory",
);
const select = (name, label, opts) =>
  `<label>${label}<select name="${name}">${opts
    .split(" ")
    .map((v) => "<option>" + v + "</option>")
    .join("")}</select></label>`;
const recipes =
  "b64e b64d b32e b32d to_hex from_hex urle urld rot13 rot:5 atbash rev xor:0x41 md5 sha1 sha256 sha512 crc32";
const recipe =
  select("operation", "Operation", recipes) +
  '<div class="row"><input id="step" aria-label="Edit operation or key" value="b64e"><button type="button" class="outline" id="add">+ Add step</button></div><div class="row" id="steps"></div>';
const logSource = input("Paste logs", "Plain text, JSONL or logfmt") + source;
const forms = {
  "Latency probe": [
    "probe",
    field("target", "Target", "tcp://localhost:8080") +
      '<p>tcp:// · http:// · https:// · dns:// · file:</p><label>Samples<input type="number" min="1" max="100" name="samples" value="1"></label>',
    "Run probe",
  ],
  Recipe: ["ctf/chain", input() + recipe, "Run recipe"],
  "Auto decode": ["ctf/decode", input("Encoded text"), "Decode"],
  "XOR & crib": [
    "ctf/decode",
    input("Ciphertext") +
      select("mode", "Ciphertext format", "hex brute") +
      field("crib", "Optional crib", "Leave empty to rank single-byte keys") +
      "<p>Use brute for raw text. With a crib, Key shows the byte offset.</p>",
    "Rank candidates",
  ],
  "Binary inspector": ["ctf/inspect", source, "Inspect"],
  "Disk usage": ["disk/analyze", folder, "Analyze directory"],
  Duplicates: [
    "disk/duplicates",
    folder + "<p>Read-only preview. No files will be removed.</p>",
    "Find duplicates",
  ],
  "Log analysis": ["logs/analyze", logSource, "Analyze logs"],
  "CTF forensics": ["logs/ctf", logSource, "Hunt indicators"],
  "Regex ReDoS": [
    "security/regex",
    input("Pattern", "(a+)+$") +
      "<p>Uses reproof when available. Static checks can miss risky patterns.</p>",
    "Check pattern",
  ],
  "Archive audit": [
    "security/archive",
    source + "<p>ZIP, TAR, TAR.GZ or TAR.BZ2</p>",
    "Audit archive",
  ],
  "Ignore drift": [
    "security/ignore",
    folder +
      input("Or paste .gitignore") +
      field(
        "other",
        "Comparison rules (.dockerignore or .npmignore)",
        "",
        true,
      ) +
      field("target", "Explain path", "build/report.txt"),
    "Compare rules",
  ],
  JWT: [
    "dev/jwt",
    input("Token") + "<p>Decodes claims without verifying the signature.</p>",
    "Decode token",
  ],
  JSON: [
    "dev/json",
    input("JSON") + select("mode", "Action", "format minify validate"),
    "Run",
  ],
  "Text diff": [
    "dev/diff",
    input("Original") + field("other", "Modified", "", true),
    "Compare",
  ],
  Timestamp: [
    "dev/time",
    field(
      "input",
      "Unix seconds, milliseconds or ISO 8601",
      "Leave blank for current time",
    ),
    "Convert",
  ],
  "Hash verify": [
    "dev/hash",
    input("Text") + source + field("expected", "Expected checksum (optional)"),
    "Calculate hashes",
  ],
};
function chart(values, title) {
  if (!values?.length) return "";
  if (values.length === 1) values = [values[0], values[0]];
  const peak = Math.max(...values, 0.00001);
  return `<h2>${title}</h2><svg class="chart" viewBox="0 0 500 140" preserveAspectRatio="none"><polyline fill="none" stroke="currentColor" stroke-width="2.5" points="${values.map((v, i) => [10 + (i * 480) / Math.max(1, values.length - 1), 130 - (120 * v) / peak].join(",")).join(" ")}"/></svg>`;
}
function output(el, data) {
  let html = "",
    raw = data.output ?? JSON.stringify(data, null, 2);
  const tags = (obj) =>
    '<div class="row">' +
    Object.entries(obj)
      .map(
        ([k, v]) =>
          '<span class="tag">' +
          esc(k).replaceAll("_", " ") +
          " · " +
          esc(v) +
          "</span>",
      )
      .join("") +
    "</div>";
  if (data.flags)
    html +=
      "<h2>Flags</h2>" +
      (data.flags.map((v) => "<code>" + esc(v) + "</code>").join("") ||
        "<p>No flags found</p>");
  if (data.magic)
    html += tags({
      format: data.magic,
      size: fmt(data.bytes),
      trailing: fmt(data.trailing),
    });
  if (data.levels) html += tags(data.levels) + tags(data.status);
  if (data.indicators)
    html +=
      tags(data.indicators) +
      table(
        ["Suspicious IP", "Hits"],
        data.suspicious_ips.map((v) => [esc(v.Name), v.Count]),
      );
  if (data.entries)
    html +=
      tags({
        format: data.format,
        trailing: fmt(data.trailing),
        entries: data.entries.length,
      }) +
      table(
        ["Entry", "Findings"],
        data.entries
          .slice(0, 250)
          .map((v) => [esc(v.name), esc(v.warnings.join(", ")) || "—"]),
      );
  if (data.candidates)
    html += Array.isArray(data.candidates)
      ? table(
          ["Key / offset", "Text", "Score"],
          data.candidates.map((v) => [esc(v.Key), esc(v.Text), v.Score]),
        )
      : table(
          ["Operation", "Text"],
          Object.entries(data.candidates).map(([k, v]) => [esc(k), esc(v)]),
        );
  if (data.dead_negations?.length)
    html +=
      '<div class="error">Dead negations · ' +
      esc(data.dead_negations.join(", ")) +
      "</div>";
  if (data.explain)
    html += table(
      ["Source", "Ignored", "Last rule"],
      Object.entries(data.explain).map(([k, v]) => [
        esc(k),
        v.ignored ? "Yes" : "No",
        esc(v.rule) || "—",
      ]),
    );
  if (data.warnings)
    html +=
      data.warnings
        .map((w) => '<div class="error">' + esc(w) + "</div>")
        .join("") ||
      "<p>No obvious nested or overlapping repetitions found.</p>";
  if (data.match !== undefined)
    html += data.match
      ? '<span class="tag good">Checksum matches</span>'
      : '<div class="error">Checksum mismatch</div>';
  if (data.latencies_ms)
    html +=
      `<h2>${Math.round(100 * data.success_rate)}% successful</h2>` +
      chart(data.latencies_ms, "Latency (ms)") +
      tags(
        Object.fromEntries(
          ["min", "p50", "p95", "max"].map((k) => [
            k,
            data[k + "_ms"].toFixed(3) + " ms",
          ]),
        ),
      ) +
      (data.last_error
        ? '<div class="error">' + esc(data.last_error) + "</div>"
        : "");
  if (data.entropy) html += chart(data.entropy, "Entropy by block");
  if (data.timeline)
    html += chart(
      data.timeline.map((v) => v.Rate),
      "Error rate",
    );
  if (data.files) {
    for (const key of ["directories", "files", "extensions"]) {
      html += "<h2>Largest " + key + "</h2>";
      for (const v of data[key])
        html += `<div><div class="between"><code>${esc(v.Path)}</code>${fmt(v.Bytes)}</div><progress value="${v.Bytes}" max="${data.bytes || 1}"></progress></div>`;
    }
  }
  if (data.groups)
    html +=
      `<p>${fmt(data.potential_bytes)} potential savings</p>` +
      table(
        ["Keep", "Duplicates", "Savings"],
        data.groups.map((g) => [
          esc(g.keep),
          g.duplicates.map(esc).join("<br>"),
          fmt(g.bytes),
        ]),
      );
  if (data.templates)
    html += table(
      ["Error template", "Count"],
      data.templates.map((t) => [esc(t.Name), t.Count]),
    );
  el.innerHTML =
    `<div class="between"><h2>Result</h2><button class="icon" title="Copy result">${icon("copy")}</button></div>` +
    html +
    (html && !data.sha256 && !data.explain
      ? "<details><summary>Full result</summary><pre></pre></details>"
      : "<pre></pre>");
  el.querySelector("pre").textContent = raw;
  el.querySelector("button").onclick = async () => {
    try {
      await navigator.clipboard.writeText(raw);
      snack("Copied to clipboard");
    } catch {
      snack("Clipboard unavailable");
    }
  };
}
function tool(el, i, j) {
  const label = groups[i][j],
    [path, fields, action] = forms[label];
  el.innerHTML = `<div class="grid"><article><form class="stack"><h2>${icon(pages[i])}${label}</h2>${fields}<div><button class="primary" type="submit">${icon("play")}${action}</button></div></form></article><article class="stack" id="result"><h2>Result</h2><p>Run the tool to see results here.</p></article></div>`;
  const form = $("form"),
    result = $("#result"),
    submit = $("[type=submit]"),
    file = $("[type=file]"),
    steps = [];
  if ($("#add")) {
    form.operation.onchange = () => ($("#step").value = form.operation.value);
    function render() {
      chips(
        $("#steps"),
        steps.map((v, k) => k + 1 + " · " + v + " ×"),
        -1,
        (k) => {
          steps.splice(k, 1);
          render();
        },
      );
    }
    $("#add").onclick = () => {
      if ($("#step").value) steps.push($("#step").value);
      render();
    };
  }
  if (file) {
    file.onchange = () => {
      $("#filename").textContent = file.files[0]?.name || "Up to 4 MB";
      form.path.value = "";
    };
    form.ondragover = (e) => e.preventDefault();
    form.ondrop = (e) => {
      e.preventDefault();
      file.files = e.dataTransfer.files;
      file.onchange();
    };
  }
  form.onsubmit = async (e) => {
    e.preventDefault();
    submit.disabled = true;
    result.innerHTML = "<progress></progress>";
    try {
      const q = Object.fromEntries(new FormData(form));
      delete q.operation;
      if (q.samples) q.samples = Number(q.samples);
      if (path === "ctf/chain")
        q.steps = steps.length ? steps : [$("#step").value];
      if (file?.files.length && !q.path) {
        const f = file.files[0];
        if (f.size > 4194304)
          throw Error(
            "Upload limit is 4 MB. Use a local path for larger files.",
          );
        q.input = "";
        q.data = await new Promise((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(reader.result.split(",")[1]);
          reader.onerror = () => reject(reader.error);
          reader.readAsDataURL(f);
        });
      }
      output(result, await api(path, q));
    } catch (err) {
      result.innerHTML = '<div class="error"></div>';
      result.firstChild.textContent = err.message;
    } finally {
      submit.disabled = false;
    }
  };
}
function go(i = 0, j = 0) {
  const nav = $("nav");
  chips(
    nav,
    ["Overview", "Network", "CTF", "Disk", "Logs", "Security", "Dev"],
    i,
    (k) => go(k),
  );
  Array.from(nav.children).forEach((b, k) => {
    b.classList.remove("chip");
    b.innerHTML = "<span>" + icon(pages[k]) + "</span>" + b.textContent;
    b.title = titles[k];
  });
  $("main").innerHTML =
    `<div class="wrap"><div class="between title"><h1>${titles[i]}</h1>${i ? "" : `<div class="row"><small id="updated"></small><button class="primary" id="refresh">${icon("refresh")}Refresh</button></div>`}</div><div class="row tabs"></div><div id="view"></div></div>`;
  const view = $("#view");
  if (!i) {
    $(".tabs").remove();
    $("#refresh").onclick = () => go();
    view.innerHTML = "<progress></progress>";
    overview(view).catch((e) => (view.textContent = e.message));
  } else {
    if (groups[i].length > 1) chips($(".tabs"), groups[i], j, (k) => go(i, k));
    tool(view, i, j);
  }
  window.scrollTo(0, 0);
}
go();
