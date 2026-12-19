import { shortcuts } from "./shortcuts.js";
import * as share from "./workspaces/share.js";
import * as studio from "./workspaces/studio.js";
import * as links from "./workspaces/links.js";
import * as vault from "./workspaces/vault.js";
import { icon, chips } from "./core.js";
import { api } from "./api.js";
import { workspaces } from "./registry.js";
import * as home from "./workspaces/home.js";
import * as memory from "./workspaces/memory.js";
import * as generic from "./workspaces/generic.js";
const $ = (s) => document.querySelector(s),
  root = document.documentElement;
const drawer = $("#drawer");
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
for (const d of [colors, palette, drawer])
  d.onclick = (e) => {
    if (e.target === d) d.close();
  };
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
    drawer.close();
    $("#search").click();
  }
  if (palette.open && e.key === "Enter" && e.target.tagName === "INPUT")
    $("#palette button")?.click();
});

function navigate(id, tool) {
  location.hash = "/" + id + (tool ? "/" + tool : "");
}

function commands() {
  const list = $("#palette section");
  const query = $("#palette input").value.toLowerCase().trim();
  list.replaceChildren();
  for (const ws of workspaces) {
    for (const tool of ws.tools.length ? ws.tools : [null]) {
      const label = ws.label + (tool ? " · " + tool.label : "");
      const extra = {
        overview: "ports host",
        memory: "auto-clean",
        network: "latency probe",
      };
      if (
        !(label + " " + (extra[tool?.id] || "")).toLowerCase().includes(query)
      )
        continue;
      const b = document.createElement("button");
      b.innerHTML = icon(ws.icon) + label;
      b.onclick = () => {
        palette.close();
        navigate(ws.id, tool?.id);
      };
      list.append(b);
    }
  }
  if (!list.childElementCount) list.textContent = "No matching tools";
}

const mobile = matchMedia("(width < 600px)");
const mobileShortcuts = ["home", "vault", "studio", "share"];
drawer.querySelector("button").onclick = () => drawer.close();
function navigation(active) {
  const nav = $("nav"),
    list = $("#drawer section");
  nav.replaceChildren();
  list.replaceChildren();
  function add(parent, ws, selected) {
    const b = document.createElement("button");
    b.innerHTML = "<span>" + icon(ws.icon) + "</span>" + ws.label;
    if (selected) {
      b.className = "active";
      b.setAttribute("aria-current", "page");
    }
    b.onclick = () => {
      drawer.close();
      navigate(ws.id);
    };
    parent.append(b);
    return b;
  }
  for (const ws of workspaces) {
    add(list, ws, active === ws);
    if (!mobile.matches || mobileShortcuts.includes(ws.id))
      add(nav, ws, active === ws);
  }
  if (mobile.matches) {
    const more = add(
      nav,
      { label: "More", icon: "more" },
      !mobileShortcuts.includes(active.id),
    );
    more.setAttribute("aria-haspopup", "dialog");
    more.onclick = () => drawer.showModal();
  } else drawer.close();
}

function route() {
  const [, id, toolID] = location.hash.split("/");
  const workspace = workspaces.find((w) => w.id === id) ?? workspaces[0];
  const tool =
    workspace.tools.find((t) => t.id === toolID) ?? workspace.tools[0];
  return { workspace, tool };
}

let dispose, pending, expiry;
function jump(id, tool, value) {
  pending = { id, tool, value };
  clearTimeout(expiry);
  expiry = setTimeout(() => {
    pending = undefined;
  }, 30000);
  navigate(id, tool);
}
function render() {
  dispose?.();
  const { workspace, tool } = route();
  navigation(workspace);
  const controller = new AbortController();
  const { signal } = controller;
  const view =
    workspace.id === "share"
      ? share
      : workspace.id === "studio" &&
          ["image", "pdf", "pin", "gif"].includes(tool.id)
        ? studio
        : workspace.id === "links"
          ? links
          : workspace.id === "vault"
            ? vault
            : workspace.id === "home"
              ? home
              : tool?.id === "memory"
                ? memory
                : generic;
  const title =
    view === home
      ? "Overview"
      : view === memory
        ? "Memory & Auto-Clean"
        : workspace.label;
  document.title = title + " · toolbench";
  $("main").innerHTML =
    `<div class="wrap"><div class="between title"><h1 tabindex="-1">${title}</h1>${view !== share && view !== studio && view !== links && view !== vault && view !== generic ? `<div class="row"><small id="updated"></small><button class="primary" id="refresh">${icon("refresh")}Refresh</button></div>` : ""}</div>${workspace.tools.length > 1 ? '<div class="row tabs"></div>' : ""}<div id="view"></div></div>`;
  shortcuts(workspace, tool);
  if ($("#refresh")) $("#refresh").onclick = render;
  if (workspace.id === "studio") {
    const tabs = $(".tabs");
    tabs.innerHTML =
      '<select aria-label="Studio tool"></select><button class="tonal" id="find-tool">' +
      icon("search") +
      "Search tools</button>";
    const list = tabs.querySelector("select");
    for (const t of workspace.tools) list.add(new Option(t.label, t.id));
    list.value = tool.id;
    list.onchange = () => navigate(workspace.id, list.value);
    $("#find-tool").onclick = () => {
      $("#search").click();
      $("#palette input").value = "Studio · ";
      commands();
      $("#palette input").focus();
    };
  } else if ($(".tabs"))
    chips(
      $(".tabs"),
      workspace.tools.map((t) => t.label),
      workspace.tools.indexOf(tool),
      (i) => navigate(workspace.id, workspace.tools[i].id),
    );
  const container = $("#view");
  window.scrollTo(0, 0);
  $("main h1").focus({ preventScroll: true });
  dispose = () => controller.abort();
  if (!tool && view !== vault) {
    container.innerHTML = `<article class="coming"><span class="badge">${icon(workspace.icon)}</span><h2>${workspace.label} is coming soon</h2><button class="tonal">Back to Home</button></article>`;
    container.querySelector("button").onclick = () => navigate("home");
    return;
  }
  const prefill =
    pending?.id === workspace.id && pending.tool === tool?.id
      ? pending.value
      : "";
  clearTimeout(expiry);
  pending = undefined;
  const ctx = {
    jump,
    prefill,
    workspace,
    tool,
    navigate,
    updated: $("#updated"),
    signal,
    api: (path, data) => api(path, data, signal),
  };
  container.innerHTML = "<progress></progress>";
  const instance = view.mount(container, ctx);
  if (prefill && view !== vault) {
    const input = container.querySelector("[name=input],#shared");
    input.autocomplete = "off";
    input.spellcheck = false;
    input.value = prefill;
  }
  delete ctx.prefill;
  if (view === home)
    instance.catch((err) => {
      if (!signal.aborted) container.textContent = err.message;
    });
  dispose = () => {
    controller.abort();
    instance?.dispose?.();
  };
}
mobile.addEventListener("change", () => navigation(route().workspace));
window.addEventListener("hashchange", render);
render();
