import { utilities } from "./utilities.js";
import { suite } from "./suite.js";
import { rename } from "./rename.js";
import {
  esc,
  icon,
  snack,
  fmt,
  table,
  chips,
  field,
  input,
  source,
  folder,
  select,
  chart,
} from "../core.js";
const recipes =
  "b64e b64d b32e b32d to_hex from_hex urle urld rot13 rot:5 atbash rev xor:0x41 md5 sha1 sha256 sha512 crc32";
const recipe =
  select("operation", "Operation", recipes) +
  '<div class="row"><input id="step" aria-label="Edit operation or key" value="b64e"><button type="button" class="outline" id="add">+ Add step</button></div><div class="row" id="steps"></div>';
const logSource = input("Paste logs", "Plain text, JSONL or logfmt") + source;
const forms = {
  data: [
    "convert/data",
    '<div class="field-grid">' +
      select("from", "From", "json csv markdown env yaml toml") +
      select("to", "To", "yaml csv markdown env toml json") +
      "</div>" +
      input("Source", "Paste structured data") +
      "<small>Use flat rows for tables and a flat map for .env. YAML and TOML support limited subsets.</small>",
    "Convert",
  ],
  cron: [
    "dev/cron",
    field("input", "Cron expression · UTC", "*/15 9-17 * * MON-FRI") +
      "<small>Minute · Hour · Day · Month · Weekday</small>",
    "Next 10 runs",
  ],
  cidr: [
    "dev/cidr",
    field("input", "IPv4 or IPv6 prefix", "192.168.1.0/24") +
      field("other", "Check address (optional)", "192.168.1.10"),
    "Calculate",
  ],
  color: [
    "dev/color",
    field("input", "Foreground", "HEX, rgb() or hsl()") +
      field("other", "Background", "#fff") +
      "<small>Alpha blends over the background. Transparent backgrounds blend over white.</small>",
    "Check contrast",
  ],
  secrets: [
    "dev/secrets",
    select(
      "mode",
      "Generate",
      "password passphrase uuidv4 uuidv7 ulid nanoid",
    ) +
      '<label id="length">Length in characters or words<input type="number" name="length" min="1" max="256" placeholder="21 characters or 10 words"></label><label>Batch size<input type="number" name="count" min="1" max="500" value="1"></label>',
    "Generate",
  ],

  network: [
    "probe",
    field("target", "Target", "tcp://localhost:8080") +
      '<p>tcp:// · http:// · https:// · dns:// · file:</p><label>Samples<input type="number" min="1" max="100" name="samples" value="1"></label>',
    "Run probe",
  ],
  recipe: ["ctf/chain", input() + recipe, "Run recipe"],
  "auto-decode": ["ctf/decode", input("Encoded text"), "Decode"],
  "xor-crib": [
    "ctf/decode",
    input("Ciphertext") +
      select("mode", "Ciphertext format", "hex brute") +
      field("crib", "Optional crib", "Leave empty to rank single-byte keys") +
      "<p>Use brute for raw text. With a crib, Key shows the byte offset.</p>",
    "Rank candidates",
  ],
  "binary-inspector": ["ctf/inspect", source, "Inspect"],
  "disk-usage": ["disk/analyze", folder, "Analyze directory"],
  duplicates: [
    "disk/duplicates",
    folder + "<p>Read-only preview. No files will be removed.</p>",
    "Find duplicates",
  ],
  "log-analysis": ["logs/analyze", logSource, "Analyze logs"],
  "ctf-forensics": ["logs/ctf", logSource, "Hunt indicators"],
  "regex-redos": [
    "security/regex",
    input("Pattern", "(a+)+$") +
      "<p>Uses reproof when available. Static checks can miss risky patterns.</p>",
    "Check pattern",
  ],
  "archive-audit": [
    "security/archive",
    source + "<p>ZIP, TAR, TAR.GZ or TAR.BZ2</p>",
    "Audit archive",
  ],
  "ignore-drift": [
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
  jwt: [
    "dev/jwt",
    input("Token") + "<p>Decodes claims without verifying the signature.</p>",
    "Decode token",
  ],
  json: [
    "dev/json",
    input("JSON") + select("mode", "Action", "format minify validate"),
    "Run",
  ],
  "text-diff": [
    "dev/diff",
    input("Original") + field("other", "Modified", "", true),
    "Compare",
  ],
  timestamp: [
    "dev/time",
    field(
      "input",
      "Unix seconds, milliseconds or ISO 8601",
      "Leave blank for current time",
    ),
    "Convert",
  ],
  "hash-verify": [
    "dev/hash",
    input("Text") + source + field("expected", "Expected checksum (optional)"),
    "Calculate hashes",
  ],
};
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
  if (data.palette) {
    const swatch = (c) =>
      `<svg width="36" height="36" viewBox="0 0 36 36"><title>${c}</title><rect width="36" height="36" rx="10" fill="${c}"/></svg>`;
    html +=
      `<div class="row">${swatch(data.hex)}${swatch(data.background)}<h2>${data.ratio.toFixed(2)}:1</h2> WCAG 2.1</div>` +
      table(
        ["Level", "Result"],
        ["AA normal", "AA large", "AAA normal", "AAA large"].map((k) => [
          k,
          data[k]
            ? ' <span class="tag good">Pass</span>'
            : '<span class="tag off">Fail</span>',
        ]),
      ) +
      tags({
        HEX: data.hex,
        RGB: data.rgb,
        HSL: data.hsl,
        HSV: data.hsv,
        Luminance: data.luminance.toFixed(4),
      }) +
      '<div class="row">' +
      data.palette.map(swatch).join("") +
      "</div>";
  }
  if (data.runs)
    html +=
      "<p>" +
      esc(data.summary) +
      "</p>" +
      table(
        ["UTC", "Local"],
        data.runs.map((r) => [r.utc, r.local]),
      );
  if (data.network)
    html += table(
      ["Subnet", "Value"],
      Object.entries(data).map(([k, v]) => [esc(k), esc(v)]),
    );
  if (data.values) {
    raw = data.values.join("\n");
    html += tags({
      "Entropy per item": data.entropy_bits.toFixed(1) + " bits",
    });
  }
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
    (html && !data.values && !data.sha256 && !data.explain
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
export function mount(el, ctx) {
  const { api, tool, workspace } = ctx;
  if (utilities(el, ctx)) return;
  if (suite(el, ctx)) return;
  const $ = (s) => el.querySelector(s);
  if (tool.id === "rename") return rename(el, api);
  const [path, fields, action] = forms[tool.id];
  el.innerHTML = `<div class="grid"><article><form class="stack"><h2>${icon(workspace.icon)}${tool.label}</h2>${fields}<div><button class="primary" type="submit">${icon("play")}${action}</button></div></form></article><article class="stack" id="result"><h2>Result</h2><p>Run the tool to see results here.</p></article></div>`;
  const form = $("form"),
    result = $("#result"),
    submit = $("[type=submit]"),
    file = $("[type=file]"),
    steps = [];
  form.autocomplete = "off";
  if ($("#length"))
    form.mode.onchange = () => {
      $("#length").hidden = /^(uuid|ulid)/.test(form.mode.value);
    };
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
      if (path === "dev/secrets") {
        q.count = Number(q.count);
        q.length = Number(q.length);
      }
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
