import { esc, icon, field, select, table, snack } from "../core.js";
import { read } from "./studio.js";

const image = `<label>Source image<input type="file" required accept="image/png,image/gif,image/bmp,image/jpeg"></label><small>PNG · JPEG · GIF · BMP up to 16 MiB</small><div class="preview"></div>`;
const tools = {
  palette: [
    "convert/palette",
    image,
    "Extract palette",
    "Choose an image to see up to eight dominant colors and copy CSS variables.",
  ],
  favicon: [
    "convert/favicon",
    image,
    "Download ZIP",
    "Includes a 16 + 32 px ICO, five PNGs, a web manifest and HTML links. Square artwork works best.",
  ],
  "csv-explore": [
    "dev/csv-explore",
    `<label>CSV or TSV file<input type="file" accept=".csv,.tsv,.txt"></label>
 <label>Delimited text<textarea name="input" rows="6" required placeholder="Name,Score&#10;Ada,92&#10;Lin,85"></textarea></label>
 <div class="field-grid">${select("delimiter", "Delimiter", "auto comma tab semicolon pipe")}${field("search", "Search", "All rows")}
 <label>Search column<input name="search_column" list="columns" placeholder="All columns"></label>
 <label>Sort column<input name="sort_column" list="columns" placeholder="Original order"></label>
 <datalist id="columns"></datalist>${select("order", "Order", "asc desc")}
 <label>Export<select name="export"><option value="">Preview only</option><option value="csv">CSV</option><option value="json">JSON</option><option value="markdown">Markdown</option></select></label></div>`,
    "Explore",
    "Use the first row for column names. Explore once to populate column suggestions. Statistics and exports include all matches within the first 5,000 rows.",
  ],
  "json-schema": [
    "dev/json-schema",
    field("input", "JSON input", '{"score": 92}', true) +
      field(
        "schema",
        "Schema",
        "Infer from the sample or paste a schema",
        true,
      ) +
      `<div><button type="submit" value="validate" class="tonal">Validate</button></div>`,
    "Infer schema",
    "Infer a Draft 2020-12 schema, then edit the input and validate. Checks types, properties, required keys, arrays, enum, const, bounds and RE2 patterns.",
  ],
  "http-client": [
    "system/http-client",
    select("method", "Method", "GET POST PUT PATCH DELETE HEAD") +
      field("url", "URL", "https://example.org/") +
      field(
        "headers",
        "Headers · JSON object",
        '{"Accept":"application/json"}',
        true,
      ) +
      field("body", "Request body", "Optional", true) +
      `<label class="row"><input type="checkbox" name="allow_loopback">Allow loopback for local development</label><small>Public ports 80 and 443 by default. Opt in only for trusted local servers. Redirects are returned as-is.</small>`,
    "Send request",
    "10 second timeout · 2 MiB response limit. The generated curl command includes any credentials you enter.",
  ],
};
function download(blob, name) {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = name;
  link.click();
  snack("Export started · " + link.download);
  setTimeout(() => URL.revokeObjectURL(link.href), 30000);
}
function csvResult(form, d, format) {
  form
    .querySelector("datalist")
    .replaceChildren(...d.columns.map((k) => new Option(k, k)));
  if (format)
    download(
      new Blob([d.export], { type: "text/plain;charset=utf-8" }),
      "filtered." + (format === "markdown" ? "md" : format),
    );
  return `<h2>${d.matched} of ${d.total} rows matched</h2>${d.truncated ? "<p>Stopped at 5,000 rows.</p>" : ""}<h3>Column statistics</h3>${table(
    ["Column", "Non-empty", "Unique", "Numeric", "Min", "Max", "Sum", "Mean"],
    d.stats.map((s) => [
      esc(s.column),
      s.non_empty,
      s.unique,
      s.numeric,
      s.min ?? "—",
      s.max ?? "—",
      s.sum ?? "—",
      s.mean ?? "—",
    ]),
  )}<h3>Preview · ${d.rows.length} rows</h3>${table(
    d.columns.map(esc),
    d.rows.map((r) => r.map(esc)),
  )}`;
}
export function explorers(el, { tool, api, workspace, signal }) {
  const id = tool.id;
  if (!Object.hasOwn(tools, id)) return false;
  const [path, fields, action, hint] = tools[id];
  el.innerHTML = `<div class="grid suite"><article><form class="stack" autocomplete="off"><h2>${icon(workspace.icon)}${tool.label}</h2>${fields}<div><button class="primary">${icon("play")}${action}</button></div></form></article><article class="stack" aria-live="polite"><h2>Result</h2><p>${hint}</p></article></div>`;
  const form = el.querySelector("form"),
    result = el.querySelector("article:last-child"),
    file = form.querySelector("[type=file]");
  let preview;
  if (file)
    file.onchange = async () => {
      const f = file.files[0];
      if (!f) return;
      if (id === "csv-explore") {
        if (f.size > 4 << 20) {
          result.textContent = "File exceeds 4 MiB";
          snack(result.textContent);
          return;
        }
        try {
          const input = await read(f, signal, true);
          if (!signal.aborted && file.files[0] === f)
            form.elements.input.value = input;
        } catch (err) {
          if (!signal.aborted) {
            result.textContent = err.message;
            snack(err.message);
          }
        }
        return;
      }
      if (preview) URL.revokeObjectURL(preview);
      if (f.size > 16 << 20) {
        file.value = "";
        result.textContent = "Image exceeds 16 MiB";
        snack(result.textContent);
        return;
      }
      preview = URL.createObjectURL(f);
      const img = new Image();
      img.src = preview;
      img.alt = "Source image";
      form.querySelector(".preview").replaceChildren(img);
    };
  signal.addEventListener("abort", () => {
    if (preview) URL.revokeObjectURL(preview);
  });
  form.onsubmit = async (event) => {
    event.preventDefault();
    const q = Object.fromEntries(new FormData(form));
    const buttons = form.querySelectorAll("button");
    buttons.forEach((b) => (b.disabled = true));
    result.textContent = "Working…";
    try {
      if (id === "http-client") {
        q.headers = JSON.parse(q.headers.trim() || "{}");
        q.allow_loopback = form.elements.allow_loopback.checked;
      }
      if (id === "json-schema") q.mode = event.submitter?.value || "infer";
      if (id === "palette" || id === "favicon")
        q.image = await read(file.files[0], signal);
      const d = await api(path, q);
      if (signal.aborted) return;
      let copy, label;
      if (id === "csv-explore") result.innerHTML = csvResult(form, d, q.export);
      if (id === "favicon") {
        download(d, "favicon.zip");
        result.textContent = "favicon.zip is ready. " + hint;
      }
      if (id === "palette") {
        result.innerHTML = `<h2>Dominant colors</h2>${d.colors.map((c) => `<div class="row"><svg width="72" height="60" aria-label="${esc(c.hex)}"><rect width="72" height="60" rx="16" fill="${esc(c.hex)}"/></svg><div><strong>${esc(c.hex)} · ${c.percent}%</strong><br>${esc(c.rgb)}<br>${esc(c.hsl)}</div></div>`).join("")}<pre>${esc(d.css)}</pre>`;
        copy = d.css;
        label = "Copy CSS";
      }
      if (id === "json-schema") {
        if (d.schema) {
          copy = JSON.stringify(d.schema, null, 2);
          label = "Copy schema";
          form.elements.schema.value = copy;
          result.innerHTML = `<h2>Draft 2020-12</h2><pre>${esc(copy)}</pre>`;
        } else
          result.innerHTML = `<h2>${d.valid ? "Valid" : "Invalid"}</h2><pre>${esc(d.errors.join("\n"))}</pre>`;
      }
      if (id === "http-client") {
        result.innerHTML = `<h2>HTTP ${d.status} · ${d.duration_ms} ms</h2><small>${esc(d.content_type)}</small><pre>${esc(d.body)}</pre><details><summary>Response headers</summary><pre>${esc(JSON.stringify(d.headers, null, 2))}</pre></details><h3>curl</h3><pre>${esc(d.curl)}</pre>`;
        copy = d.curl;
        label = "Copy curl";
      }
      if (copy) {
        const b = document.createElement("button");
        b.className = "tonal";
        b.textContent = label;
        b.onclick = async () => {
          try {
            await navigator.clipboard.writeText(copy);
            snack("Copied");
          } catch {
            snack("Clipboard unavailable");
          }
        };
        result.append(b);
      }
    } catch (e) {
      if (!signal.aborted) {
        result.textContent = e.message;
        snack(e.message);
      }
    } finally {
      buttons.forEach((b) => (b.disabled = false));
    }
  };
  return true;
}
