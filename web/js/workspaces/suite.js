import { read } from "./studio.js";
import { esc, icon, snack, chips, field, folder, table } from "../core.js";

const area = (label) =>
  `<label>${label}<textarea name="input" spellcheck="false" rows="9"></textarea></label>`;
const select = (label, name, options) =>
  `<label>${label}<select name="${name}">${Object.entries(options)
    .map(([key, value]) => `<option value="${key}">${value}</option>`)
    .join("")}</select></label>`;
const transforms = {
  camel: "camelCase",
  pascal: "PascalCase",
  snake: "snake_case",
  screaming: "SCREAMING_SNAKE",
  kebab: "kebab-case",
  title: "Title Case",
  upper: "UPPER",
  lower: "lower",
  sort: "Sort lines",
  unique: "Unique lines",
  reverse: "Reverse lines",
  trim: "Trim lines",
  base: "Number Base Converter",
  stats: "Stats only",
};
const check = (key, label) =>
  `<label class="row"><input type="checkbox" data-bit="${key}" aria-label="${key.replaceAll("_", " ")}">${label}</label>`;
const grid = `<div class="permissions"><span></span><b>Read</b><b>Write</b><b>Execute</b>${["Owner", "Group", "Other"].map((who) => `<b>${who}</b>${["read", "write", "execute"].map((bit) => check(who.toLowerCase() + "_" + bit, "")).join("")}`).join("")}</div><div class="row">${["setuid", "setgid", "sticky"].map((k) => check(k, k)).join("")}</div>`;
const hexSource = (label, name, path, file) => `
<label>${label}<textarea name="${name}" rows="3" spellcheck="false"></textarea></label>
<div class="field-grid"><label>Upload · 64 MiB max<input type="file" data-file="${file}"></label>
<label>Local file path<input name="${path}"></label></div>`;
const languages = {
  go: "Go",
  typescript: "TypeScript",
  rust: "Rust",
  python: "Python",
};
const numeric = (name, label, value, min = "", max = "", step = "any") =>
  `<label>${label}<input name="${name}" type="number" required min="${min}" max="${max}" step="${step}" value="${value}"></label>`;
const toggle = (name, label, checked = false) =>
  `<label class="row"><input type="checkbox" name="${name}" ${checked ? "checked" : ""}>${label}</label>`;
const octet = String.raw`(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)`;
const regexPresets = {
  Email: String.raw`(?i)\b[\w.%+-]+@[\w.-]+\.[a-z]{2,}\b`,
  IPv4: String.raw`\b(?:${octet}\.){3}${octet}\b`,
  SemVer: String.raw`\b(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)(?:-[\w.-]+)?(?:\+[\w.-]+)?\b`,
  UUID: String.raw`(?i)\b[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}\b`,
  "ISO Date": String.raw`\b\d{4}-(?:0[1-9]|1[0-2])-(?:0[1-9]|[12]\d|3[01])\b`,
  URL: String.raw`(?i)https?://[^\s<>"']+`,
};
const cheatSheet = String.raw`<details><summary>Regex Cheat Sheet</summary><div class="row" id="patterns"></div>
${table(
  ["RE2", "Meaning"],
  [
    ["^ · $", "Start · end"],
    [". · \\d · \\w · \\s", "Any · digit · word · whitespace"],
    ["[a-z] · [^a-z]", "Range · excluded range"],
    ["* · + · ?", "Zero or more · one or more · optional"],
    ["{n,m}", "Between n and m"],
    ["(…) · (?:…)", "Capture · group only"],
    ["a|b", "Either alternative"],
    ["\\b", "Word boundary"],
    ["$1 · $name", "Replacement captures"],
  ],
)}
<small>Presets find common formats. RE2 excludes lookaround and backreferences.</small></details>`;
const definitions = {
  search: [
    "system/search",
    folder +
      field("query", "Search for", "Literal text or RE2 expression") +
      field("glob", "Filename glob", "*.go") +
      '<div class="row">' +
      toggle("regex", "RE2 regex") +
      toggle("case_insensitive", "Ignore case") +
      toggle("skip_hidden", "Skip hidden", true) +
      '</div><details><summary>Search limits</summary><div class="stack">' +
      numeric("max_files", "Files", 5000, 1, 5000, 1) +
      numeric("max_file_bytes", "Bytes per file", 4194304, 1, 4194304, 1) +
      numeric("max_matches", "Matches", 500, 1, 500, 1) +
      "</div></details>",
    "Search files",
  ],
  manifest: [
    "system/manifest",
    folder +
      select("Mode", "mode", { generate: "Generate", verify: "Verify" }) +
      '<div data-mode="verify">' +
      field(
        "manifest",
        "Paste SHA256SUMS",
        "SHA-256 followed by two spaces and a relative path",
        true,
      ) +
      "</div><small>Up to 5,000 files and 1 GiB. Symlinks are excluded.</small>",
    "Run manifest",
  ],
  gitignore: [
    "dev/gitignore",
    '<fieldset class="presets"><legend>Stack presets</legend>' +
      Object.entries({
        go: "Go",
        rust: "Rust",
        python: "Python",
        node: "Node.js",
        java: "Java",
        cpp: "C++",
        docker: "Docker",
        linux: "Linux",
        macos: "macOS",
        windows: "Windows",
        vscode: "VS Code",
        jetbrains: "JetBrains",
      })
        .map(([key, label]) => toggle(key, label))
        .join("") +
      "</fieldset>",
    "Generate .gitignore",
  ],
  nginx: [
    "dev/nginx",
    field("domain", "Domain", "example.com") +
      select("Mode", "mode", {
        proxy: "Reverse proxy",
        spa: "Single-page app",
        static: "Static site",
      }) +
      '<div class="stack" data-mode="proxy">' +
      field("upstream", "Upstream", "127.0.0.1:8080") +
      toggle("websocket", "WebSocket") +
      '</div><div class="row">' +
      toggle("tls", "TLS") +
      toggle("security_headers", "Security headers", true) +
      toggle("gzip", "Gzip") +
      "</div>",
    "Generate config",
  ],
  template: [
    "dev/template",
    field("template", "Template", "Hello {{user.name}}", true) +
      field("data", "JSON or .env data", '{"user":{"name":"Ada"}}', true) +
      toggle("strict", "Require every key"),
    "Expand template",
  ],
  ua: ["analyze/ua", area("User-Agent"), "Parse User-Agent"],
  "ip-convert": [
    "system/ip-convert",
    field("input", "IPv4, IPv6, decimal or 0x hex", "192.168.1.1"),
    "Convert address",
  ],

  "text-pdf": [
    "convert/text-pdf",
    select("Document format", "mode", {
      markdown: "Markdown",
      text: "Plain text",
    }) +
      area("Document") +
      select("Paper", "page_size", { a4: "A4", letter: "Letter" }) +
      numeric("margin_pt", "Margin (pt)", 48, 0, 144, 1) +
      "<small>Built-in fonts support Western European text. Other characters become question marks.</small>",
    "Download PDF",
  ],
  jsx: [
    "convert/jsx",
    area("HTML or SVG") +
      "<small>Review generated JSX before use. Conversion does not sanitize markup.</small>",
    "Convert to JSX",
  ],
  css: [
    "convert/css",
    select("Format", "mode", { beautify: "Beautify", minify: "Minify" }) +
      area("CSS"),
    "Format CSS",
  ],
  entities: ["analyze/entities", area("Text or logs"), "Extract entities"],
  units: [
    "dev/units",
    select("Category", "category", {}) +
      numeric("value", "Value", 1) +
      '<div class="field-grid">' +
      select("From", "from", {}) +
      select("To", "to", {}) +
      "</div>",
    "Convert",
  ],
  math: [
    "dev/math",
    select("Calculation", "mode", {
      expr: "Expression",
      percent: "Percentage",
      loan: "Loan",
    }) +
      `<div class="stack" data-mode="expr"><label>Expression<input name="input" placeholder="sqrt(81) + 2^3"></label><small>Angles in radians · pi, e, sin, cos, tan, sqrt, log10, ln, abs, floor, ceil, round, min, max</small></div><div class="field-grid" data-mode="percent">${numeric("x", "X · starting value", 20) + numeric("y", "Y · ending value", 80)}</div><div class="stack" data-mode="loan">${numeric("principal", "Principal", 10000, 0.01) + numeric("annual_rate", "Annual interest (%)", 5, 0) + numeric("months", "Term (months)", 36, 1, 1200, 1)}</div>`,
    "Calculate",
  ],
  mock: [
    "dev/mock",
    select("Generate", "mode", {
      slug: "URL slug",
      lorem: "Lorem ipsum",
      dataset: "Mock dataset",
    }) +
      `<div data-mode="slug">${area("Title or text")}</div><div data-mode="lorem">${numeric("count", "Paragraphs", 3, 1, 20, 1)}</div><div class="stack" data-mode="dataset">${numeric("count", "Records", 10, 1, 200, 1) + select("Format", "format", { json: "JSON", csv: "CSV" })}</div>`,
    "Generate",
  ],
  "json-types": [
    "dev/json-types",
    area("JSON sample") +
      `<div class="field-grid"><label>Root type<input name="root" placeholder="Root"></label>${select("Language", "language", { all: "All languages", ...languages })}</div>`,
    "Generate types",
  ],
  protobuf: [
    "analyze/protobuf",
    area("Wire bytes · 1 MiB maximum") +
      select("Encoding", "encoding", { hex: "Hex", base64: "Base64" }) +
      "<small>Nested messages are inferred up to 16 levels and 1,000 fields including tentative matches. Text and hex previews show up to 64 bytes.</small>",
    "Decode",
  ],
  mac: [
    "system/mac",
    `<label>MAC address<input name="input" placeholder="B8:27:EB:12:34:56"></label><small>Accepts colon, hyphen, dotted or bare hex. Vendor hints use a partial offline list.</small><button type="button" class="tonal">Generate local unicast MAC</button>`,
    "Analyze",
  ],
  timezones: [
    "dev/timezones",
    `<label>Timestamp<input name="input" placeholder="now"></label><label>Compare with (optional)<input name="other" placeholder="2026-12-31T18:00:00Z"></label><small>ISO 8601, Unix seconds or milliseconds, or now. Dates without a zone use UTC. Business hours run from 09:00 to 18:00 on weekdays.</small>`,
    "Convert",
  ],
  "key-inspect": [
    "security/key-inspect",
    area("Unencrypted PEM private or public key") +
      `<label>Certificate or CSR (optional)<textarea name="other" rows="5" spellcheck="false"></textarea></label><small>Processed in memory. Matching checks public keys only and does not establish trust.</small>`,
    "Inspect key",
  ],
  hex: [
    "analyze/hex",
    hexSource("Paste text, upload or enter a path", "input", "path", "data") +
      `<div class="field-grid"><label>Byte offset<input name="offset" type="number" min="0" value="0" required></label>
<label>Page size in bytes<input name="length" type="number" min="1" max="16384" value="1024" required></label>
<label>Search this page<input name="search"></label>${select("Search as", "search_mode", { ascii: "ASCII", hex: "Hex bytes" })}</div>
<details><summary>Compare a second input</summary>${hexSource("Comparison text", "other", "other_path", "other_data")}</details>`,
    "Inspect",
  ],
  xml: [
    "convert/xml",
    area("XML") +
      select("Mode", "mode", {
        format: "Format",
        minify: "Minify",
        validate: "Validate",
      }),
    "Run",
  ],
  "env-diff": [
    "dev/env-diff",
    area("Original .env · A") +
      `<label>Updated .env · B<textarea rows="7" name="other" spellcheck="false"></textarea></label><small>All values are masked in the combined .env.example.</small>`,
    "Compare & redact",
  ],
  "docker-compose": [
    "dev/docker-compose",
    area("Docker run command") +
      "<small>Review credentials and warnings before sharing compose.yml.</small>",
    "Convert",
  ],
  certgen: [
    "security/certgen",
    `<div class="field-grid">${select("Mode", "mode", { selfsigned: "Self-signed", csr: "CSR" })}${select("Key type", "key_type", { ed25519: "Ed25519", "ecdsa-p256": "ECDSA P-256" })}</div>
<label>Common name<input required name="common_name" value="localhost"></label>
<label>Subject alternative names<input name="sans" placeholder="localhost, 127.0.0.1, ::1"></label>
<label>Organization<input name="org"></label><label>Certificate validity in days<input required name="validity_days" type="number" min="1" max="825" value="365"></label>
<small>Keep the unencrypted private key safe. Leaving this tool discards the result.</small>`,
    "Generate",
  ],
  classic: [
    "ctf/classic",
    area("Input") +
      `<div class="field-grid">${select("Algorithm", "algorithm", { morse: "Morse · ITU", nato: "NATO phonetic", braille: "Unicode Braille", base58: "Base58 · Bitcoin", base85: "Base85 · ASCII85", vigenere: "Vigenère", caesar: "Caesar", rot13: "ROT13", atbash: "Atbash", rail_fence: "Rail Fence", gzip: "Gzip", zlib: "Zlib" })}${select("Direction", "mode", { encode: "Encode", decode: "Decode" })}</div>
<label hidden>Key<input name="key"></label><div hidden>${select("Compressed format", "format", { base64: "Base64", hex: "Hex" })}</div>`,
    "Run",
  ],

  x509: ["security/x509", area("PEM certificate chain or CSR"), "Decode"],
  "regex-test": [
    "security/regex-test",
    cheatSheet +
      `<label>Pattern<input name="pattern" spellcheck="false" placeholder="(?P&lt;word&gt;\\w+)"></label><div class="row">${["i · Ignore case", "m · Multiline", "s · Dot matches newline"].map((s) => `<label class="row"><input type="checkbox" value="${s[0]}">${s}</label>`).join("")}</div>${area("Test text")}<label>Replacement<input name="replacement" placeholder="$1 or $name"></label>`,
    "Test regex",
  ],
  chmod: [
    "system/chmod",
    `<div class="field-grid"><label>Octal or symbolic<input name="input" value="755"></label><label>Umask (optional)<input name="umask" placeholder="022"></label></div>${grid}`,
    "Calculate",
  ],
  curl: [
    "dev/curl",
    area("cURL command") +
      "<small>Generated code includes credentials. Review before sharing or running.</small>",
    "Convert",
  ],
  sql: [
    "dev/sql",
    area("SQL") +
      `<div class="field-grid">${select("Dialect", "dialect", { standard: "Standard", postgresql: "PostgreSQL", mysql: "MySQL", sqlite: "SQLite" })}${select("Mode", "mode", { format: "Format", minify: "Minify" })}${select("Keywords", "case", { upper: "UPPERCASE", lower: "lowercase" })}</div>`,
    "Run",
  ],
  markdown: ["dev/markdown", area("Markdown"), "Preview"],
  text: [
    "dev/text",
    area("Text or integer") +
      select("Transform", "mode", transforms) +
      `<div hidden id="bases">${select("Input base", "base", { 2: "Binary", 8: "Octal", 10: "Decimal", 16: "Hexadecimal" })}</div>`,
    "Transform",
  ],
};
export function suite(el, { tool, api, jump, workspace, signal }) {
  const id = tool.id;
  if (!Object.hasOwn(definitions, id)) return false;
  const [path, fields, action] = definitions[id];
  el.innerHTML = `<div class="grid suite"><article><form class="stack" autocomplete="off"><h2>${icon(workspace.icon)}${tool.label}</h2>${fields}<div class="row"><button class="primary">${icon("play")}${action}</button>${id === "regex-test" ? '<button type="button" class="tonal">Check ReDoS</button>' : ""}</div></form></article><article class="stack" id="result" aria-live="polite"><h2>Result</h2></article></div>`;
  const form = el.querySelector("form"),
    result = el.querySelector("#result"),
    boxes = [...form.querySelectorAll("[type=checkbox]")];
  let documentURL,
    revision = 0,
    timer,
    language = 0;
  if (["math", "mock", "manifest", "nginx"].includes(id)) {
    const sync = () => {
      for (const panel of form.querySelectorAll("[data-mode]")) {
        panel.hidden = panel.dataset.mode !== form.mode.value;
        for (const control of panel.querySelectorAll("input,textarea,select"))
          control.disabled = panel.hidden;
      }
    };
    form.mode.onchange = sync;
    sync();
  }
  if (id === "units") {
    const { category, from, to } = form.elements;
    const fill = (list, items) =>
      list.replaceChildren(...items.map((x) => new Option(x, x)));
    form.querySelector("button").disabled = true;
    api(path)
      .then((names) => {
        fill(category, Object.keys(names));
        category.value = "length";
        category.onchange = () => {
          const units = names[category.value];
          fill(from, units);
          fill(to, units);
          to.selectedIndex = 1;
        };
        category.onchange();
        from.value = "m";
        to.value = "ft";
        form.querySelector("button").disabled = false;
      })
      .catch((e) => (result.textContent = e.message));
  }
  if (form.base) form.base.value = "10";
  if (id === "classic")
    form.algorithm.onchange = () => {
      const algo = form.algorithm.value;
      form.key.parentElement.hidden = ![
        "vigenere",
        "caesar",
        "rail_fence",
      ].includes(algo);
      form.key.placeholder =
        {
          vigenere: "A–Z",
          caesar: "Shift (default 3)",
          rail_fence: "2–1024 rails",
        }[algo] || "";
      form.format.closest("div").hidden = !["gzip", "zlib"].includes(algo);
    };
  if (id === "regex-test")
    chips(
      form.querySelector("#patterns"),
      Object.keys(regexPresets),
      -1,
      (i) => {
        form.pattern.value = Object.values(regexPresets)[i];
        form.pattern.dispatchEvent(new Event("input", { bubbles: true }));
        form.pattern.focus();
      },
    );
  if (form.pattern)
    form.querySelector(".tonal").onclick = () =>
      jump("analyze", "regex-redos", form.pattern.value);
  if (id === "mac")
    form.querySelector(".tonal").onclick = () => run(false, true);
  function draw(d, q) {
    let raw = d.output ?? JSON.stringify(d.blocks, null, 2);
    result.innerHTML = `<div class="between"><h2>${id === "markdown" ? "Preview" : "Result"}</h2><button class="icon" title="Copy result">${icon("copy")}</button></div><div class="stack detail"></div><pre></pre>`;
    const detail = result.querySelector(".detail"),
      pre = result.querySelector("pre");
    function note(text) {
      const line = document.createElement("small");
      line.textContent = text;
      detail.append(line);
    }
    function action(label, fn) {
      const button = document.createElement("button");
      button.className = "tonal";
      button.textContent = label;
      button.onclick = fn;
      detail.append(button);
    }
    function rows(headers, values) {
      detail.insertAdjacentHTML(
        "beforeend",
        table(
          headers,
          values.map((row) => row.map((v) => esc(String(v)))),
        ),
      );
      pre.hidden = true;
      raw = values.map((row) => row.join("\t")).join("\n");
    }
    if (["search", "manifest"].includes(id) && (d.skipped || d.truncated))
      note(
        `Partial results · ${d.skipped} entries skipped · ${d.skipped_dirs} directories`,
      );
    if (id === "search") {
      note(`${d.files_scanned} files scanned · ${d.matches.length} matches`);
      rows(
        ["File", "Line", "Column", "Snippet"],
        d.matches.map((m) => [m.file, m.line, m.column, m.snippet]),
      );
    }
    if (id === "manifest") {
      note(`${d.files} files · ${d.bytes} bytes`);
      if (d.results) {
        note(
          Object.entries(d.counts)
            .map(([k, v]) => k + " " + v)
            .join(" · "),
        );
        rows(
          ["File", "Status"],
          d.results.map((r) => [r.file, r.status]),
        );
      } else {
        raw = d.manifest;
        action("Use for verification", () => {
          form.mode.value = "verify";
          form.mode.onchange();
          form.manifest.value = d.manifest;
          form.manifest.focus();
        });
      }
    }
    if (id === "template")
      note(
        d.replaced_count +
          " replaced" +
          (d.missing_keys.length
            ? " · Missing keys · " + d.missing_keys.join(", ")
            : ""),
      );
    if (["ua", "ip-convert"].includes(id))
      rows(
        ["Property", "Value"],
        Object.entries(d).map(([k, v]) => [k.replaceAll("_", " "), v]),
      );
    if (id === "css")
      note(
        `${d.original_bytes} → ${d.output_bytes} bytes · ${d.savings_percent.toFixed(1)}% saved`,
      );
    if (id === "entities")
      raw = Object.entries(d.entities)
        .map(
          ([k, v]) =>
            k.toUpperCase() + " (" + d.counts[k] + ")\n" + v.join("\n"),
        )
        .join("\n\n");
    if (id === "units") {
      const display = (v) => Number(v.toPrecision(12));
      const heading = document.createElement("h2");
      heading.textContent = display(d.result) + " " + q.to;
      detail.append(heading);
      raw = Object.entries(d.values)
        .map(([unit, value]) => display(value) + " " + unit)
        .join("\n");
    }
    if (id === "math") {
      const labels = {
        monthly_payment: "Monthly payment",
        total_payment: "Total payment",
        total_interest: "Total interest",
        percent_of: "X% of Y",
        change_percent: "Change from X to Y (%)",
        ratio_percent: "X as % of Y",
        result: "Result",
      };
      raw = Object.entries(labels)
        .filter(([k]) => k in d)
        .map(
          ([k, label]) =>
            label +
            "   " +
            (d[k] === null
              ? "Undefined"
              : q.mode === "loan"
                ? d[k].toFixed(2)
                : Number(d[k].toPrecision(14))),
        )
        .join("\n");
    }
    if (id === "hex") {
      note(`${d.size} bytes · Offset ${d.offset}`);
      if (d.matches)
        note(`Matches (${d.matches.length}) · ${d.matches.join(", ")}`);
      if (d.differences)
        note(
          `Differences (${d.differences.length}) · ${d.differences.join(", ")}`,
        );
      const size = Number(form.elements.namedItem("length").value);
      function page(n) {
        form.elements.offset.value = n;
        run();
      }
      if (d.offset > 0)
        action("Previous page", () => page(Math.max(0, d.offset - size)));
      if (d.offset + size < Math.max(d.size, d.other_size || 0))
        action("Next page", () => page(d.offset + size));
      pre.className = "hex-dump";
    }
    if (id === "xml") {
      note(`${d.elements} elements · ${d.attributes} attributes`);
      if (!d.valid) raw = `Line ${d.line}, column ${d.column} · ${d.error}`;
    }
    if (id === "env-diff") {
      for (const key of ["missing", "added", "changed"])
        note(`${key} in B · ${d[key].join(", ") || "None"}`);
      note("Redacted .env.example");
    }
    if (d.warnings?.length) note(d.warnings.join(" · "));
    if (id === "certgen") {
      note("SHA-256 · " + d.sha256);
      action("Open in X.509 Decoder", () => jump("analyze", "x509", d.output));
      const secret = document.createElement("details");
      secret.innerHTML =
        "<summary>Reveal private key · PKCS#8</summary><pre></pre>";
      secret.querySelector("pre").textContent = d.private_key;
      result.append(secret);
    }
    if (d.blocks) {
      pre.hidden = true;
      for (const block of d.blocks) {
        const section = document.createElement("section");
        const title = document.createElement("h2");
        title.textContent = block.subject || block.type;
        const list = document.createElement("dl");
        list.className = "certificate";
        for (const [key, value] of Object.entries(block)) {
          if (value == null || (Array.isArray(value) && !value.length))
            continue;
          const dt = document.createElement("dt"),
            dd = document.createElement("dd");
          dt.textContent = key.replaceAll("_", " ");
          dd.textContent = Array.isArray(value) ? value.join(", ") : value;
          list.append(dt, dd);
        }
        section.append(title, list);
        detail.append(section);
      }
    }
    if (id === "mac") {
      form.input.value = d.colon;
      note(
        [
          d.broadcast ? "Broadcast" : d.vendor,
          d.multicast ? "Multicast" : "Unicast",
          d.local ? "Locally administered" : "Universally administered",
        ].join(" · "),
      );
      raw = `Colon    ${d.colon}
Hyphen   ${d.hyphen}
Cisco    ${d.dot}
Bare     ${d.bare}
OUI      ${d.oui}
EUI-64   ${d.eui64}
IPv6     ${d.link_local}`;
    }
    if (id === "key-inspect") {
      note([d.format, d.algorithm, d.curve || d.bits + " bits"].join(" · "));
      if ("match" in d)
        note(d.match ? "Public keys match" : "Public keys do not match");
      raw = [
        "SPKI · " + d.fingerprint,
        d.other_fingerprint && "Certificate / CSR · " + d.other_fingerprint,
        d.public_pem,
        d.authorized_keys,
      ]
        .filter(Boolean)
        .join("\n\n");
    }
    if (id === "protobuf") {
      note(d.bytes + " bytes · " + d.fields.length + " top-level fields");
      raw = JSON.stringify(d.fields, null, 2);
    }
    if (id === "timezones") {
      const diff = d.diff;
      if (diff) {
        note(
          `${diff.days} days · ${diff.weeks} weeks + ${diff.remainder_days} days · ${diff.business_days} business days`,
        );
        note(
          `${diff.hours} hours · ${diff.minutes} minutes · ${diff.seconds} seconds`,
        );
      }
      const list = document.createElement("dl");
      list.className = "certificate";
      for (const z of d.zones) {
        const title = document.createElement("dt"),
          value = document.createElement("dd");
        title.textContent = z.zone.replaceAll("_", " ");
        value.textContent = [
          z.local,
          "UTC" + z.offset,
          z.day_delta === 1
            ? "Next day"
            : z.day_delta === -1
              ? "Previous day"
              : "",
          z.business_hours ? "Business hours" : "",
          z.fallback ? "Fixed offset" : "",
        ]
          .filter(Boolean)
          .join(" · ");
        value.title = z.rfc3339;
        list.append(title, value);
      }
      detail.append(list);
      raw = JSON.stringify(d, null, 2);
      pre.hidden = true;
    }
    if (id === "chmod" && d.bits) {
      for (const box of boxes) box.checked = d.bits[box.dataset.bit];
      raw =
        `${d.octal}   ${d.symbolic}\n${d.command}` +
        (d.effective ? `\nEffective mode   ${d.effective}` : "");
    }
    if (d.html !== undefined) {
      detail.className = "preview";
      detail.innerHTML = d.html;
      raw = d.html;
      pre.hidden = true;
    }
    if (d.words !== undefined)
      detail.textContent = `${d.words} words · ${d.characters} characters · ${d.lines} lines · ${d.bytes} UTF-8 bytes`;
    if (id === "regex-test" && d.matches) {
      detail.innerHTML = `<b>${d.matches.length} matches${d.truncated ? " · first 500 only" : ""}</b><div class="scroll"><table><thead><tr><th>Group</th><th>Bytes</th><th>Value</th></tr></thead><tbody>${d.matches.map((m) => m.groups.map((g) => `<tr><td>${g.number ? "$" + g.number + " " + esc(g.name) : "Match"}</td><td>${g.start < 0 ? "—" : g.start + "–" + g.end}</td><td>${esc(g.value)}</td></tr>`).join("")).join("")}</tbody></table></div><b>Replacement preview</b>`;
      raw = d.preview;
    }
    if (id === "json-types" || d.go) {
      const options =
        id === "json-types"
          ? languages
          : {
              go: "Go",
              python: "Python",
              javascript: "JavaScript",
              powershell: "PowerShell",
            };
      const keys = Object.keys(options).filter((k) => k in d);
      detail.className = "row";
      function choose(i) {
        language = i;
        chips(
          detail,
          keys.map((k) => options[k]),
          i,
          choose,
        );
        raw = d[keys[i]];
        pre.textContent = raw;
      }
      choose(language < keys.length ? language : 0);
    }
    pre.textContent = raw;
    result.querySelector("button").onclick = async () => {
      try {
        await navigator.clipboard.writeText(raw);
        snack("Copied");
      } catch {
        snack("Clipboard unavailable");
      }
    };
  }
  async function run(fromGrid = false, generate = false) {
    clearTimeout(timer);
    const seq = ++revision;
    const q = Object.fromEntries(new FormData(form));
    for (const field of form.querySelectorAll('input[type="number"]:enabled'))
      if (["units", "math", "mock", "text-pdf", "search"].includes(id))
        q[field.name] = field.valueAsNumber;
    if (id === "gitignore") {
      q.presets = Object.keys(q);
      for (const key of q.presets) delete q[key];
    } else if (["nginx", "template", "search"].includes(id)) {
      for (const box of boxes) q[box.name] = box.checked && !box.disabled;
    }
    if (id === "regex-test")
      q.flags = boxes
        .filter((b) => b.checked)
        .map((b) => b.value)
        .join("");
    if (generate) q.mode = "generate";
    if (fromGrid)
      q.bits = Object.fromEntries(boxes.map((b) => [b.dataset.bit, b.checked]));
    if (form.base) q.base = Number(q.base);
    try {
      if (id === "certgen") q.validity_days = Number(q.validity_days);
      if (id === "hex") {
        q.length = Number(q.length);
        q.offset = Number(q.offset);
        q.diff = form.querySelector("details").open;
        if (!q.diff) {
          delete q.other;
          delete q.other_path;
        }
        for (const el of form.querySelectorAll("[data-file]")) {
          const file = el.files[0];
          if (!file || (!q.diff && el.dataset.file === "other_data")) continue;
          if (file.size > 64 * 1024 * 1024) throw Error("File exceeds 64 MiB");
          q[el.dataset.file] = await read(file, signal);
          const other = el.dataset.file === "other_data";
          delete q[other ? "other" : "input"];
          delete q[other ? "other_path" : "path"];
        }
      }
      const data = await api(path, q);
      if (seq !== revision || signal.aborted) return;
      if (fromGrid) form.input.value = data.octal;
      if (id === "text-pdf") {
        const a = document.createElement("a");
        if (documentURL) URL.revokeObjectURL(documentURL);
        documentURL = URL.createObjectURL(data);
        a.href = documentURL;
        a.download = "document.pdf";
        a.className = "tonal";
        a.textContent = "Download PDF again";
        result.replaceChildren(a);
        a.onclick = () => snack("Export started · " + a.download);
        a.click();

        return;
      }
      draw(data, q);
    } catch (e) {
      if (seq === revision && !signal.aborted) {
        result.textContent = e.message;
        snack(e.message);
      }
    }
  }
  form.onsubmit = (e) => {
    e.preventDefault();
    run();
  };
  form.oninput = (e) => {
    if (form.base)
      form.querySelector("#bases").hidden = form.mode.value !== "base";
    if (e.target.dataset.bit) {
      run(true);
      return;
    }
    if (["regex-test", "markdown", "text", "chmod"].includes(id)) {
      revision++;
      clearTimeout(timer);
      timer = setTimeout(() => run(), 220);
    }
  };
  signal.addEventListener("abort", () => {
    clearTimeout(timer);
    if (documentURL) URL.revokeObjectURL(documentURL);
  });
  if (id === "chmod") run();
  return true;
}
