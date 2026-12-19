import { workspaces } from "./registry.js";
const labels = new Map();
for (const w of workspaces) {
  if (w.id === "home") continue;
  if (!w.tools.length) labels.set(w.id, w.label);
  for (const t of w.tools) labels.set(w.id + "/" + t.id, t.label);
}
function ids(key) {
  try {
    const list = JSON.parse(localStorage.getItem(key));
    return [...new Set(list.filter((id) => labels.has(id)))];
  } catch {
    return [];
  }
}
function save(key, list) {
  localStorage.setItem(key, JSON.stringify(list));
}
export function shortcuts(workspace, tool) {
  if (workspace.id === "home") {
    const bar = document.createElement("section");
    bar.className = "stack smart";
    for (const key of ["favorites", "recent"]) {
      const row = document.createElement("div");
      row.className = "row";
      const label = document.createElement("strong");
      label.textContent = key === "favorites" ? "Favorites" : "Recent tools";
      row.append(label);
      for (const id of ids(key)) {
        const b = document.createElement("button");
        b.className = "chip";
        b.textContent = labels.get(id);
        b.onclick = () => (location.hash = "/" + id);
        row.append(b);
      }
      if (row.childElementCount === 1) {
        if (key === "recent") continue;
        const hint = document.createElement("small");
        hint.textContent = "Select the star beside a tool to pin it here.";
        row.append(hint);
      }
      bar.append(row);
    }
    document.querySelector("#view").before(bar);
    return;
  }
  const id = workspace.id + (tool ? "/" + tool.id : "");
  save("recent", [id, ...ids("recent").filter((x) => x !== id)].slice(0, 6));
  const star = document.createElement("button");
  star.id = "favorite";
  star.className = "icon";
  function update() {
    const active = ids("favorites").includes(id);
    star.title = (active ? "Unfavorite " : "Favorite ") + labels.get(id);
    star.setAttribute("aria-label", star.title);
    star.setAttribute("aria-pressed", active);
    star.innerHTML = `<svg viewBox="0 0 24 24" width="24" height="24" aria-hidden="true"><path fill="${active ? "currentColor" : "none"}" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" d="M12 3l2.8 5.9 6.5.9-4.7 4.6 1.1 6.5-5.7-3-5.7 3 1.1-6.5-4.7-4.6 6.5-.9Z"/></svg>`;
  }
  star.onclick = () => {
    const list = ids("favorites");
    save(
      "favorites",
      list.includes(id) ? list.filter((x) => x !== id) : [id, ...list],
    );
    update();
  };
  update();
  const title = document.querySelector("h1");
  const row = document.createElement("div");
  row.className = "row";
  title.before(row);
  row.append(title, star);
}
