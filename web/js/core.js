const esc = (s) =>
  String(s ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
const paths = {
  links:
    "M10 13a5 5 0 0 0 7 0l4-4a5 5 0 0 0-7-7l-2 2M14 11a5 5 0 0 0-7 0l-4 4a5 5 0 0 0 7 7l2-2",
  share:
    "M5 9a3 3 0 1 0 0 6 3 3 0 1 0 0-6M18 2a3 3 0 1 0 0 6 3 3 0 1 0 0-6M18 16a3 3 0 1 0 0 6 3 3 0 1 0 0-6M8 11l7-5M8 13l7 5",
  more: "M4 6h16M4 12h16M4 18h16",
  analyze: "M3 21h18M5 17V9m7 8V3m7 14v-5",
  Overview: "M3 3h7v7H3zM14 3h7v7h-7zM3 14h7v7H3zM14 14h7v7h-7z",
  Memory:
    "M5 5h14v14H5zM9 9h6v6H9zM9 2v3m6-3v3M9 19v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3",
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
  clean:
    "M12 3l1.8 4.6L18.5 9l-4.7 1.4L12 15l-1.8-4.6L5.5 9l4.7-1.4zM5 18l.9 2.1L8 21l-2.1.9L5 24l-.9-2.1L2 21l2.1-.9z",
  shield: "M12 2l7 3v6q0 6.5-7 10.5Q5 17.5 5 11V5z",
};
const icon = (k) =>
  `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.85" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${paths[k]}"/></svg>`;
const badge = (k) => `<span class="badge">${icon(k)}</span>`;
let timer;
function snack(msg) {
  const a = document.querySelector("aside");
  a.replaceChildren(document.createTextNode(msg));
  clearTimeout(timer);
  timer = setTimeout(() => (a.textContent = ""), 3000);
}
const fmt = (n) => {
  n = Number(n) || 0;
  let i = 0;
  while (n >= 1024 && i < 4) {
    n /= 1024;
    i++;
  }
  return Number(n.toFixed(1)) + " " + ["B", "KB", "MB", "GB", "TB"][i];
};
const fmtTime = (iso) => (iso ? new Date(iso).toLocaleTimeString() : "—");
const table = (headers, rows) =>
  `<div class="scroll"><table><thead><tr>${headers.map((h) => "<th>" + h + "</th>").join("")}</tr></thead><tbody>${rows.map((row) => "<tr>" + row.map((c) => "<td>" + c + "</td>").join("") + "</tr>").join("")}</tbody></table>${rows.length ? "" : "<p>No matching entries</p>"}</div>`;
function chips(el, labels, active, fn) {
  el.replaceChildren();
  labels.forEach((v, n) => {
    const b = document.createElement("button");
    b.type = "button";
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
function chart(values, title) {
  if (!values?.length) return "";
  if (values.length === 1) values = [values[0], values[0]];
  const peak = Math.max(...values, 0.00001);
  return `<h2>${title}</h2><svg class="chart" viewBox="0 0 500 140" preserveAspectRatio="none"><polyline fill="none" stroke="currentColor" stroke-width="2.5" points="${values.map((v, i) => [10 + (i * 480) / Math.max(1, values.length - 1), 130 - (120 * v) / peak].join(",")).join(" ")}"/></svg>`;
}
export {
  esc,
  icon,
  badge,
  snack,
  fmt,
  fmtTime,
  table,
  chips,
  field,
  input,
  source,
  folder,
  select,
  chart,
};
