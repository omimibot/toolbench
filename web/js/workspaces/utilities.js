import { field, input, select, table, esc, icon, snack } from "../core.js";
const secret = (name, label) =>
  `<label>${label}<input name="${name}" type="password" autocomplete="new-password"></label>`;
const modes = {
  qr: {
    text: ["Text", input("Text")],
    url: ["URL", field("input", "URL", "https://")],
    wifi: [
      "Wi-Fi",
      field("ssid", "SSID") +
        select("security", "Security", "WPA WEP nopass") +
        secret("password", "Password") +
        '<label class="row"><input type="checkbox" name="hidden">Hidden network</label><small>The preview and QR code include the password for secured networks.</small>',
    ],
    mailto: [
      "Email",
      field("email", "Email") +
        field("subject", "Subject") +
        field("body", "Body", "", true),
    ],
    tel: ["Telephone", field("phone", "Phone")],
    mecard: [
      "Contact · MeCard",
      field("name", "Name") + field("phone", "Phone") + field("email", "Email"),
    ],
  },
  calc: {
    bytes: [
      "Bytes & transfer time",
      field("input", "Size", "4.7 GB or 512 MiB") +
        field("speed", "Custom speed (optional)", "Mbps or 2 Gbps"),
    ],
    bitwise: [
      "Bitwise · 64-bit",
      field("input", "Integer", "Decimal, 0x, 0b or 0o") +
        '<label>Operation<select name="op"><option value="">None</option><option>and</option><option>or</option><option>xor</option><option>shl</option><option>shr</option></select></label>' +
        field("other", "Operand or shift count"),
    ],
    float: [
      "IEEE-754",
      field("input", "Floating-point number", "1.5, NaN or Inf"),
    ],
  },
  "http-headers": {
    headers: [
      "Security grade",
      input(
        "Response headers",
        "HTTP/2 200\nContent-Security-Policy: default-src 'self'",
      ) +
        "<small>Offline checklist only. Remove sensitive cookie values before pasting.</small>",
    ],
    status: ["HTTP status", field("input", "Status code", "404")],
    mime: [
      "MIME reference",
      field("input", "Extension or MIME type", ".png or application/json"),
    ],
  },
};
const tools = {
  qr: ["convert/qr", "Generate QR", "<small>Up to 213 encoded bytes</small>"],
  calc: ["dev/calc", "Calculate"],
  "http-headers": ["security/http-headers", "Check"],
  "json-query": [
    "dev/json-query",
    "Query",
    input("JSON") +
      field("path", "JSONPath", "$.books[*].title") +
      "<small>Start with $. Use ..key to search recursively.</small>",
  ],
  "json-diff": [
    "dev/json-diff",
    "Compare",
    input("Original JSON") + field("other", "Updated JSON", "", true),
  ],
  keygen: [
    "security/keygen",
    "Generate keypair",
    select("algorithm", "Algorithm", "Ed25519 ECDSA-P256 RSA-2048") +
      "<small>Generated locally. Keep the private key secret. Toolbench does not save a copy.</small>",
  ],
  hmac: [
    "security/hmac",
    "Compute & verify",
    select("algorithm", "Digest", "SHA256 SHA512 SHA1") +
      secret("key", "Key (UTF-8)") +
      field("message", "Message (UTF-8)", "", true) +
      field("expected", "Expected MAC (optional)", "Hex or base64"),
  ],
};
const rows = (o) =>
  '<dl class="link-fields">' +
  Object.entries(o)
    .map(
      ([k, v]) =>
        `<div><dt>${esc(k.replaceAll("_", " "))}</dt><dd>${esc(v === null ? "—" : String(v))}</dd></div>`,
    )
    .join("") +
  "</dl>";
const block = (title, text) => `<h3>${esc(title)}</h3><pre>${esc(text)}</pre>`;
function render(id, d) {
  if (id === "qr")
    return (
      `<h2>QR version ${d.version}</h2><img class="link-qr" alt="Generated QR code" src="${d.png}"><div class="row"><button class="tonal" data-format="png">Download PNG</button><button class="outline" data-format="svg">Download SVG</button></div>` +
      block("Payload", d.payload)
    );
  if (d.matches)
    return (
      `<h2>${d.count} matches</h2>` +
      d.matches.map((m) => block(m.path, m.formatted)).join("")
    );
  if (d.entries)
    return (
      rows(d.summary) +
      d.entries
        .map(({ type, path, formatted }) =>
          block(type + " · " + path, formatted),
        )
        .join("")
    );
  if (d.findings)
    return (
      `<h2>Grade ${d.grade} · ${d.score}/100</h2>` +
      rows(
        Object.fromEntries(
          d.findings.map((f) => [f.header, f.status + " " + f.advice]),
        ),
      )
    );
  if (d.transfer)
    return (
      `<h2>${d.bytes} bytes</h2><h3>Transfer time</h3>` +
      table(
        ["Speed", "Seconds"],
        d.transfer.map((t) => [
          t.bps >= 1e9 ? t.bps / 1e9 + " Gbps" : t.bps / 1e6 + " Mbps",
          Number(t.seconds.toPrecision(7)),
        ]),
      ) +
      "<h3>Size equivalents</h3>" +
      table(
        ["IEC", "SI"],
        Array.from("KMGTPE", (k) => [
          Number(d.iec[k + "iB"].toPrecision(9)) + " " + k + "iB",
          Number(d.si[k + "B"].toPrecision(9)) + " " + k + "B",
        ]),
      )
    );
  if (d.float32)
    return ["float32", "float64"]
      .map((k) => "<h3>" + k + "</h3>" + rows(d[k]))
      .join("");
  if (id === "keygen")
    return (
      rows({ algorithm: d.algorithm, bits: d.bits, fingerprint: d.fingerprint }) +
      block("OpenSSH authorized_keys", d.authorized_keys) +
      block("Public key · PKIX", d.public_pem) +
      "<details><summary>Reveal private key · PKCS#8</summary><pre>" +
      esc(d.private_pem) +
      "</pre></details>"
    );
  if (id === "hmac")
    return (
      (d.verified === undefined
        ? ""
        : `<h2>${d.verified ? "MAC verified" : "MAC mismatch"}</h2>`) + rows(d)
    );
  return rows(d);
}
export function utilities(el, { tool, workspace, api, signal }) {
  const id = tool.id;
  if (!Object.hasOwn(tools, id)) return false;
  const [path, action, fields = ""] = tools[id],
    options = modes[id];
  el.innerHTML = `<div class="grid suite"><article><form class="stack" autocomplete="off" spellcheck="false"><h2>${icon(workspace.icon)}${tool.label}</h2>${
    options
      ? `<label>Mode<select name="mode">${Object.entries(options)
          .map(([k, [label]]) => `<option value="${k}">${label}</option>`)
          .join("")}</select></label><div class="stack" id="inputs"></div>`
      : ""
  }${fields}<div><button class="primary">${icon("play")}${action}</button></div></form></article><article id="result" class="stack" aria-live="polite"><h2>Result</h2></article></div>`;
  const form = el.querySelector("form"),
    out = el.querySelector("#result"),
    button = form.querySelector("button");
  let revision = 0;
  form.oninput = () => {
    revision++;
    out.innerHTML = "<h2>Result</h2>";
  };
  if (options) {
    const mode = form.elements.mode;
    mode.onchange = () => {
      el.querySelector("#inputs").innerHTML = options[mode.value][1];
    };
    mode.onchange();
  }
  form.onsubmit = async (e) => {
    e.preventDefault();
    const current = ++revision;
    const q = Object.fromEntries(new FormData(form));
    if (q.hidden) q.hidden = true;
    button.disabled = true;
    out.innerHTML = "<progress></progress>";
    try {
      const data = await api(path, q);
      if (signal.aborted || revision !== current) return;
      out.innerHTML = render(id, data);
      for (const b of out.querySelectorAll("[data-format]"))
        b.onclick = () => {
          const a = document.createElement("a"),
            ext = b.dataset.format;
          a.download = "qr." + ext;
          a.href =
            ext === "png"
              ? data.png
              : "data:image/svg+xml;charset=utf-8," +
                encodeURIComponent(data.svg);
          a.click();
          snack("Export started · " + a.download);
        };
      for (const pre of out.querySelectorAll("pre")) {
        const b = document.createElement("button");
        b.className = "outline";
        b.textContent = "Copy";
        b.onclick = async () => {
          try {
            await navigator.clipboard.writeText(pre.textContent);
            snack("Copied");
          } catch {
            snack("Clipboard unavailable");
          }
        };
        pre.after(b);
      }
    } catch (err) {
      if (current === revision && !signal.aborted) {
        out.textContent = err.message;
        snack(err.message);
      }
    } finally {
      button.disabled = false;
    }
  };
  return true;
}
