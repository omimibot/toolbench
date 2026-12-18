import { esc, icon, snack, chips } from "../core.js";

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
const definitions = {
  x509: ["security/x509", area("PEM certificate chain or CSR"), "Decode"],
  "regex-test": [
    "security/regex-test",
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
  let revision = 0,
    timer,
    language = 0;
  if (form.base) form.base.value = "10";
  if (form.pattern)
    form.querySelector(".tonal").onclick = () =>
      jump("analyze", "regex-redos", form.pattern.value);
  function draw(d) {
    let raw = d.output ?? JSON.stringify(d.blocks, null, 2);
    result.innerHTML = `<div class="between"><h2>${id === "markdown" ? "Preview" : "Result"}</h2><button class="icon" title="Copy result">${icon("copy")}</button></div><div class="stack detail"></div><pre></pre>`;
    const detail = result.querySelector(".detail"),
      pre = result.querySelector("pre");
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
    if (d.bits) {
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
    if (d.matches) {
      detail.innerHTML = `<b>${d.matches.length} matches${d.truncated ? " · first 500 only" : ""}</b><div class="scroll"><table><thead><tr><th>Group</th><th>Bytes</th><th>Value</th></tr></thead><tbody>${d.matches.map((m) => m.groups.map((g) => `<tr><td>${g.number ? "$" + g.number + " " + esc(g.name) : "Match"}</td><td>${g.start < 0 ? "—" : g.start + "–" + g.end}</td><td>${esc(g.value)}</td></tr>`).join("")).join("")}</tbody></table></div><b>Replacement preview</b>`;
      raw = d.preview;
    }
    if (d.go) {
      detail.className = "row";
      function choose(i) {
        language = i;
        chips(detail, ["Go", "Python", "JavaScript", "PowerShell"], i, choose);
        raw = d[["go", "python", "javascript", "powershell"][i]];
        pre.textContent = raw;
      }
      choose(language);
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
  async function run(fromGrid = false) {
    clearTimeout(timer);
    const seq = ++revision;
    const q = Object.fromEntries(new FormData(form));
    if (id === "regex-test")
      q.flags = boxes
        .filter((b) => b.checked)
        .map((b) => b.value)
        .join("");
    if (fromGrid)
      q.bits = Object.fromEntries(boxes.map((b) => [b.dataset.bit, b.checked]));
    if (form.base) q.base = Number(q.base);
    try {
      const data = await api(path, q);
      if (seq !== revision || signal.aborted) return;
      if (fromGrid) form.input.value = data.octal;
      draw(data);
    } catch (e) {
      if (seq === revision && !signal.aborted) result.textContent = e.message;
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
  signal.addEventListener("abort", () => clearTimeout(timer));
  if (id === "chmod") run();
  return true;
}
