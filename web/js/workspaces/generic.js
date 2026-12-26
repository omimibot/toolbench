import { read } from "./studio.js";
import { explorers } from "./explorers.js";
import { utilities } from "./utilities.js";
import { suite } from "./suite.js";
import { rename } from "./rename.js";
import {
  esc,
  t,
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
  "b64e b64d b64url_e b64url_d b32e b32d b58e b58d b85e b85d base85_d morse_e morse_d nato_e nato_d gzip_e gzip_d zlib_e zlib_d html_d binary octal decimal to_hex from_hex urle urld rot13 rot:5 atbash rev xor:0x41 md5 sha1 sha256 sha512 crc32";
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
      "<small>Use equal-width rows for CSV. Quote multiline fields and double embedded quotes. Use a flat map for .env. YAML and TOML support limited subsets.</small>",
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
      field("other", "Check address or subnet (optional)", "192.168.1.10"),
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
  dns: [
    "system/dns",
    field("host", "Hostname", "example.com") +
      "<small>Queries your DNS resolver for A, AAAA, CNAME, MX, TXT and NS records.</small>",
    "Look up records",
  ],
  tls: [
    "security/tls-inspect",
    field("host", "Public hostname", "example.com") +
      select("port", "TLS port", "443 8443"),
    "Inspect TLS",
  ],
  "pdf-inspect": [
    "convert/pdf-inspect",
    source.replace("4 MB", "32 MiB") +
      "<small>Counts visible page objects. Compressed objects and encrypted metadata may be unavailable.</small>",
    "Inspect PDF",
  ],
  svg: [
    "convert/svg",
    input("SVG markup") +
      '<label>Decimal places for geometry (optional)<input name="precision" type="number" min="0" max="8"></label><small>Review output before use. Scanning cannot rule out all active content.</small>',
    "Optimize SVG",
  ],
  ascii: [
    "dev/ascii",
    field("input", "Banner text", "Printable ASCII") +
      select("style", "Style", "block compact boxed double"),
    "Generate banner",
  ],
  escape: [
    "dev/ascii",
    input("String") +
      select("mode", "Action", "escape unescape") +
      select("format", "Format", "json go url html regex shell base64url"),
    "Transform",
  ],
  jwt: [
    "dev/jwt",
    select("mode", "Action", "decode sign") +
      input("Token or JSON payload") +
      select("algorithm", "Signing algorithm", "HS256 HS384 HS512") +
      '<label>Secret<input name="secret" type="password" autocomplete="off"></label><small>Leave blank to decode only. Verification checks the signature separately from expiry.</small>',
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
    raw = data.token ?? data.output ?? JSON.stringify(data, null, 2);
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
  if (data.findings) {
    html += tags({
      Original: fmt(data.original_bytes),
      Optimized: fmt(data.optimized_bytes),
      Saved: data.saved_percent.toFixed(1) + "%",
    });
    for (const warning of data.findings)
      html += '<div class="error">' + esc(warning) + "</div>";
  }
  if (data.signature)
    html += tags({
      Signature: data.signature,
      Algorithm: data.algorithm ?? data.header.alg ?? "unknown",
      Expiry: data.expiry,
      nbf: data.time_status?.nbf ?? "unspecified",
      iat: data.time_status?.iat ?? "unspecified",
    });
  if (data.A !== undefined) {
    const rows = ["A", "AAAA", "CNAME", "MX", "TXT", "NS"].map((k) => {
      const list = [data[k] ?? []].flat();
      return [
        k,
        list
          .map((v) =>
            esc(typeof v === "string" ? v : [v.Pref, v.Host].join(" ").trim()),
          )
          .join("<br>") || esc(data.errors?.[k] || "—"),
      ];
    });
    html += table(["Record", "Answer"], rows);
  }
  if (data.chain) {
    html += tags({
      TLS: data.version,
      Verified: data.verified,
      ALPN: data.alpn || "none",
    });
    html += tags({ Cipher: data.cipher_suite });
    if (data.verification_error)
      html += '<div class="error">' + esc(data.verification_error) + "</div>";
    for (const [i, c] of data.chain.entries()) {
      html +=
        "<h2>Certificate " +
        (i + 1) +
        "</h2>" +
        table(
          ["Field", "Value"],
          [
            ["Subject", esc(c.subject)],
            ["Issuer", esc(c.issuer)],
            ["SANs", c.sans.map(esc).join("<br>")],
            [
              "Expires",
              esc(c.expiry) + " · " + esc(c.days_remaining) + " days remaining",
            ],
            ["SHA-256", esc(c.sha256)],
          ],
        );
    }
  }
  if (data.info) {
    html += tags({
      PDF: data.version,
      "Approx. pages": data.pages,
      Encrypted: data.encrypted,
      Size: fmt(data.bytes),
    });
    html += Object.keys(data.info).length
      ? table(
          ["Field", "Metadata"],
          Object.entries(data.info).map(([k, v]) => [esc(k), esc(v)]),
        )
      : "<p>No readable metadata.</p>";
  }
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
  if (data.trace) {
    html += "<h2>Output</h2><pre>" + esc(data.output.slice(0, 4096)) + "</pre>";
    if (data.output.length > 4096)
      html +=
        "<small>Showing the first 4,096 characters. Copy for the complete output.</small>";
    if (data.trace.length)
      html += table(
        ["Step", "Bytes in → out", "Preview"],
        data.trace.map((step, i) => [
          i + 1 + " · " + esc(step.operation),
          step.input_bytes + " → " + step.output_bytes,
          esc(step.preview),
        ]),
      );
    if (data.stop_reason) html += tags({ "Stopped at": data.stop_reason });
  }
  if (data.skipped !== undefined)
    html += tags({
      Skipped: data.skipped,
      "Directories skipped": data.skipped_dirs,
      Scan: data.truncated ? "Partial results" : "Complete",
    });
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
  if (data.entropy_overall !== undefined) {
    html += tags({
      "Shannon entropy": data.entropy_overall.toFixed(3) + " bits/byte",
      "Block size": fmt(data.block),
    });
    if (data.high_entropy.length)
      html +=
        "<h2>High entropy</h2><p>Compressed, packed or encrypted data can produce these peaks.</p>" +
        table(
          ["Byte offset", "Length", "Peak bits/byte"],
          data.high_entropy.map((v) => [
            v.offset,
            fmt(v.length),
            v.peak.toFixed(3),
          ]),
        );
    for (const [label, lines] of [
      ["ASCII", data.ascii],
      ["UTF-16LE", data.utf16le],
    ])
      if (lines?.length)
        html +=
          "<details><summary>" +
          label +
          " strings · " +
          lines.length +
          "</summary><pre>" +
          esc(lines.join("\n")) +
          "</pre></details>";
  }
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
    (html &&
    !data.findings &&
    !data.signature &&
    !data.values &&
    !data.sha256 &&
    !data.explain
      ? "<details><summary>Full result</summary><pre data-raw></pre></details>"
      : "<pre data-raw></pre>");
  el.querySelector("[data-raw]").textContent = raw;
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
  const { api, tool, workspace, signal } = ctx;
  if (explorers(el, ctx)) return;
  if (utilities(el, ctx)) return;
  if (suite(el, ctx)) return;
  const $ = (s) => el.querySelector(s);
  if (tool.id === "rename") return rename(el, api, signal);
  const [path, fields, action] = forms[tool.id];
  el.innerHTML = `<div class="grid"><article><form class="stack"><h2>${icon(workspace.icon)}${tool.label}</h2>${fields}<div><button class="primary" type="submit">${icon("play")}${action}</button></div></form></article><article class="stack" id="result"><h2>Result</h2><p>Run the tool to see results here.</p></article></div>`;
  const form = $("form"),
    result = $("#result"),
    submit = $("[type=submit]"),
    file = $("[type=file]"),
    steps = [];
  form.autocomplete = "off";
  if (tool.id === "jwt") {
    const sync = () => {
      const sign = form.mode.value === "sign";
      form.algorithm.parentElement.hidden = !sign;
      form.secret.required = sign;
      submit.textContent = sign
        ? "Sign token"
        : form.secret.value
          ? "Verify token"
          : "Decode token";
    };
    form.oninput = sync;
    sync();
  }
  const pdf = tool.id === "pdf-inspect";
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
      $("#filename").textContent =
        file.files[0]?.name || (pdf ? "Up to 32 MiB" : "Up to 4 MB");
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
      if (q.port) q.port = Number(q.port);
      if (q.precision === "") delete q.precision;
      else if (q.precision) q.precision = Number(q.precision);
      if (q.samples) q.samples = Number(q.samples);
      if (path === "ctf/chain")
        q.steps = steps.length ? steps : [$("#step").value];
      if (file?.files.length && !q.path) {
        const f = file.files[0];
        if (pdf && f.size > 32 * 1048576) throw Error("PDF exceeds 32 MiB");
        if (!pdf && f.size > 4194304)
          throw Error(
            "Upload limit is 4 MB. Use a local path for larger files.",
          );
        if (!pdf) q.input = "";
        q.data = await read(f, signal);
      }
      const data = await api(path, q);
      if (signal.aborted) return;
      output(result, data);
      snack(t(tool.label) + t(" complete"));
      if (tool.id === "ascii") result.querySelector("pre").className = "banner";
    } catch (err) {
      if (signal.aborted) return;
      result.innerHTML = '<div class="error"></div>';
      result.firstChild.textContent = err.message;
      snack(err.message);
    } finally {
      submit.disabled = false;
    }
  };
}
