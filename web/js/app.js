import { shortcuts, setupCommands } from "./shortcuts.js";
import * as share from "./workspaces/share.js";
import * as studio from "./workspaces/studio.js";
import * as links from "./workspaces/links.js";
import * as vault from "./workspaces/vault.js";
import { icon, chips, snack, bindLabels, t } from "./core.js";
import { api } from "./api.js";
import { workspaces } from "./registry.js";
import * as home from "./workspaces/home.js";
import * as memory from "./workspaces/memory.js";
import * as generic from "./workspaces/generic.js";
const $ = (s) => document.querySelector(s),
  root = document.documentElement;
const drawer = $("#drawer");
root.lang = localStorage.language === "zh" ? "zh-CN" : "en";
bindLabels(document.body);
$("#language").onclick = () => {
  const chinese = root.lang === "en";
  localStorage.language = chinese ? "zh" : "en";
  root.lang = chinese ? "zh-CN" : "en";
  document.dispatchEvent(new Event("languagechange"));
  navigation(route().workspace);
};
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
const colors = $("#colors");
$("#seed").onclick = () => {
  colors.innerHTML = `<h2>${t("Theme color")}</h2>`;
  for (const [key, name, color] of [
    ["Blue", "Google Blue", "#0b57d0"],
    ["Teal", "Teal", "#006b61"],
    ["Green", "Forest Green", "#326b36"],
    ["Violet", "Violet", "#6842bb"],
  ]) {
    const b = document.createElement("button");
    b.innerHTML = `<svg viewBox="0 0 20 20"><circle cx="10" cy="10" r="9" fill="${color}"/></svg>${t(name)} ${root.dataset.seed === key ? "✓" : ""}`;
    b.onclick = () => {
      localStorage.seed = key;
      theme();
      colors.close();
    };
    colors.append(b);
  }
  colors.showModal();
};
for (const d of [colors, $("#palette"), $("#keys"), drawer])
  d.onclick = (e) => {
    if (e.target === d) d.close();
  };
$("#search").insertAdjacentHTML("afterbegin", icon("search"));
const openCommands = setupCommands();

function navigate(id, tool) {
  location.hash = "/" + id + (tool ? "/" + tool : "");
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
    b.innerHTML = "<span>" + icon(ws.icon) + "</span>" + t(ws.label);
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

  $("main").innerHTML =
    `<div class="wrap"><div class="between title"><h1 tabindex="-1"></h1>${view !== share && view !== studio && view !== links && view !== vault && view !== generic ? `<div class="row"><small id="updated"></small><button class="primary" id="refresh">${icon("refresh")}Refresh</button></div>` : ""}</div>${workspace.tools.length > 1 ? '<div class="row tabs"></div>' : ""}<div id="view"></div></div>`;
  function translateTitle() {
    $("main h1").textContent = t(title);
    document.title = t(title) + " · toolbench";
  }
  translateTitle();
  document.addEventListener("languagechange", translateTitle, { signal });
  shortcuts(workspace, tool, signal);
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
    $("#find-tool").onclick = () => openCommands(t("Studio") + " ");
  } else if ($(".tabs"))
    chips(
      $(".tabs"),
      workspace.tools.map((t) => t.label),
      workspace.tools.indexOf(tool),
      (i) => navigate(workspace.id, workspace.tools[i].id),
    );
  bindLabels($(".title"), signal);
  if ($(".tabs")) bindLabels($(".tabs"), signal);
  const container = $("#view");
  window.scrollTo(0, 0);
  if (dispose) $("main h1").focus({ preventScroll: true });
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
      if (!signal.aborted) {
        container.textContent = err.message;
        snack(err.message);
      }
    });
  dispose = () => {
    controller.abort();
    instance?.dispose?.();
  };
}
mobile.addEventListener("change", () => navigation(route().workspace));
window.addEventListener("hashchange", render);
render();
