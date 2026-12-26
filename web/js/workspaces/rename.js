import { field, select, esc, table, snack } from "../core.js";
export function rename(el, api, signal) {
  const check = (key, label) =>
    `<label class="row"><input type="checkbox" name="${key}">${label}</label>`;
  el.innerHTML = `<div class="stack"><article><form class="stack"><h2>PowerRename</h2>${field("path", "Directory", "Absolute path")}<div class="grid">${field("find", "Find", "Text or regular expression")}${field("replace", "Replace", "Replacement or $1")}${field("template", "Optional template", "{name}-{n:03}{ext}")}${select("case", "Case", "none lower upper title")}</div>
 <small>Templates run after replacement on every entry. {ext} includes the dot. Names must be valid on Windows. Collisions ignore case. Keep the directory idle during changes.</small>
 <div class="row">${check("regex", "Regex")}${check("recursive", "Recursive")}${check("include_dirs", "Include directories")}</div>
 <div class="row"><button class="primary">Preview</button><button type="button" class="tonal" disabled id="apply">Apply</button></div></form></article>
 <article class="stack" id="diff" aria-live="polite"></article>
 <article class="stack"><h2>Last batch</h2><div id="history"></div><div><button class="outline" id="undo" disabled>Undo last batch</button></div></article></div>`;
  const $ = (s) => el.querySelector(s),
    form = $("form"),
    diff = $("#diff"),
    apply = $("#apply"),
    undo = $("#undo");
  const call = (action, data) => api("disk/rename/" + action, data);
  const rows = (d) =>
    table(
      ["Before", "After", "Conflict"],
      d.rows.map((r) => [
        esc(r.before),
        esc(r.after),
        r.conflict ? `<span class="error">${esc(r.conflict)}</span>` : "",
      ]),
    );
  let preview;
  async function history() {
    const d = await call("history");
    undo.disabled = !d.available;
    $("#history").innerHTML = d.available
      ? `<details><summary>${esc(d.root)}</summary>${rows(d)}</details>`
      : "No batch to undo";
  }
  function refreshHistory() {
    if (signal.aborted) return;
    history().catch((e) => {
      if (!signal.aborted) snack(e.message);
    });
  }
  function reset() {
    apply.disabled = true;
    preview = "";
    diff.textContent = "Preview changes before applying.";
  }
  form.oninput = reset;
  reset();
  async function run(action, data) {
    reset();
    form.inert = true;
    undo.disabled = true;
    try {
      const d = await call(action, data);
      if (action === "preview") {
        preview = d.preview;
        apply.disabled = !d.ready;
        diff.innerHTML =
          "<h2>" +
          (d.ready
            ? "Ready to apply"
            : d.rows.some((r) => r.conflict)
              ? "Resolve conflicts before applying"
              : "No changes") +
          "</h2>" +
          rows(d);
      } else {
        diff.textContent =
          action === "apply" ? "Batch applied" : "Batch undone";
      }
    } catch (e) {
      diff.textContent = e.message;
    } finally {
      form.inert = false;
      refreshHistory();
    }
  }
  form.onsubmit = (e) => {
    e.preventDefault();
    const q = Object.fromEntries(new FormData(form));
    for (const k of ["recursive", "include_dirs", "regex"]) q[k] = !!q[k];
    run("preview", q);
  };
  apply.onclick = () => run("apply", { preview });
  undo.onclick = () => run("undo", {});
  refreshHistory();
}
