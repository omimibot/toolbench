import { esc, fmt, icon, snack } from "../core.js";
const toggle = (id, text) =>
  `<div class="between"><strong>${text}</strong><label class="switch"><input id="${id}" aria-label="${text}" type="checkbox" role="switch"><span></span></label></div>`;
function table(labels, rows) {
  return rows.length
    ? `<div class="share-scroll"><table><thead><tr>${labels.map((x) => `<th>${x}</th>`).join("")}</tr></thead><tbody>${rows.map((row) => `<tr>${row.map((x) => `<td>${esc(x)}</td>`).join("")}</tr>`).join("")}</tbody></table></div>`
    : "<small>Nothing here yet</small>";
}
function countdown(date) {
  const left = Math.max(0, Math.ceil((Date.parse(date) - Date.now()) / 1000));
  return left
    ? Math.floor(left / 60) + ":" + String(left % 60).padStart(2, "0")
    : "Expired";
}
export function mount(root, { api, signal }) {
  const $ = (s) => root.querySelector(s);
  root.innerHTML = `<section class="sharing">
 <article class="trust"><strong>Trusted networks only</strong> · HTTP exposes the PIN and file contents to network observers. Anyone with the PIN can access every shared item. Choose loopback to test on this device.</article>
 <div class="share-grid">
 <article><h2>Shared files</h2>
 <div class="share-drop"><label class="file tonal">${icon("upload")}Choose files<input type="file" multiple></label><p>or drop files here</p></div>
 <div id="paths"><label>Absolute file or folder path<input id="path" placeholder="Local path"></label><button class="tonal" id="add">Add path</button></div>
 <div id="manifest"></div><button id="clear">Clear selection</button></article>
 <article><form id="setup">
 <h2>Session settings</h2>
 <label>Network interface<select id="iface" required></select></label>
 <label>Session length (minutes)<input id="ttl" type="number" min="5" max="120" required value="15"></label>
 ${toggle("allow", "Send & receive")}
 <small id="mode">Read-only · downloads only</small>
 <div id="receive" hidden><label>Receive directory<input id="dir" placeholder="Absolute local directory"></label>
 <label>Maximum per upload (MiB)<input type="number" id="limit" min="1" value="1024"></label></div>
 ${toggle("discover", "LAN peer discovery")}
 <small>Broadcasts your device name, URL and session ID over UDP.</small>
 <button class="primary" id="start">Start share</button></form>
 <div id="active" hidden><div class="between"><h2>Active session</h2><button class="tonal" id="stop">Stop share</button></div>
 <div id="connection"></div>
 <div class="between"><strong id="pin"></strong><button class="tonal" id="rotate">Rotate PIN</button></div>
 <p id="clock"></p></div></article></div>
 <article id="inbox" hidden></article><article id="peers" hidden></article>
 <article><h2>Transfer log</h2><div id="log"></div></article></section>`;
  let paths = [],
    state = {},
    timer,
    version = 0;
  function manifest() {
    const rows = (state.Files || []).map((f) => [
      f.Name,
      f.Folder ? "ZIP" : "File",
      fmt(f.Bytes),
      f.SHA256 || (f.Folder ? "—" : "After first request"),
    ]);
    $("#manifest").innerHTML = table(
      ["Name", "Type", "Size", "SHA-256"],
      rows.concat(paths.map((x) => [x, "Local", "—", "—"])),
    );
    $("#clear").hidden = state.Active || (!paths.length && !rows.length);
  }
  function render(s) {
    const started = s.Active && !state.Active;
    state = s;
    if (!$("#iface").options.length)
      $("#iface").innerHTML =
        s.Interfaces.map(
          (ip) =>
            `<option value="${ip}">${ip}${ip === "127.0.0.1" ? " · Loopback" : ""}</option>`,
        ).join("") + '<option value="0.0.0.0">All interfaces</option>';
    $("#setup").hidden = $("#paths").hidden = s.Active;
    $("#active").hidden = !s.Active;
    if (s.Active) {
      paths = [];
      if ($("#connection").dataset.url !== s.URLs[0]) {
        $("#connection").dataset.url = s.URLs[0];
        $("#connection").innerHTML =
          `<img alt="Share URL QR code" src="${s.QR}">${s.URLs.map((u) => `<div class="row"><a target="_blank" rel="noopener" href="${u}">${u}</a><button>Copy</button></div>`).join("")}<small>${s.Allow ? "Send & receive · " + s.Limit + " MiB per file" : "Read-only"}</small>`;
        $("#connection")
          .querySelectorAll("button")
          .forEach(
            (b, i) =>
              (b.onclick = () =>
                act(async () => {
                  await navigator.clipboard.writeText(s.URLs[i]);
                  snack("URL copied");
                })),
          );
      }
      $("#pin").textContent = s.PIN;
      $("#clock").textContent =
        (s.Locked
          ? "Pairing locked · rotate PIN"
          : "PIN · " + countdown(s.PINExpires)) +
        "   /   Session · " +
        countdown(s.Expires);
    }
    if (started) $("#active").scrollIntoView({ block: "center" });
    manifest();
    $("#inbox").hidden = !s.Inbox;
    $("#inbox").innerHTML =
      "<h2>Received inbox</h2><p>" +
      esc(s.Inbox) +
      "</p>" +
      table(
        ["Sender filename", "Stored as", "Size"],
        (s.Received || []).map((f) => [f.Name, f.ID, fmt(f.Bytes)]),
      );
    $("#peers").hidden = !s.Discover;
    $("#peers").innerHTML =
      "<h2>Nearby peers</h2><p>Untrusted announcements · verify the device and pair with its PIN.</p>" +
      table(
        ["Device", "URL"],
        (s.Peers || []).map((p) => [p.Name, p.URL]),
      );
    $("#log").innerHTML = table(
      ["Time", "Direction", "Remote IP", "Name", "Bytes", "Status"],
      (s.Log || [])
        .slice()
        .reverse()
        .map((t) => [
          new Date(t.Time).toLocaleTimeString(),
          t.Direction,
          t.IP,
          t.Name,
          t.Total == null
            ? t.Bytes
            : `${t.Bytes} of ${t.Total} · offset ${t.Offset}`,
          t.Status,
        ]),
    );
  }
  async function refresh() {
    const v = ++version;
    clearTimeout(timer);
    try {
      const s = await api("share/status");
      if (!signal.aborted && version === v) render(s);
    } catch (e) {
      if (!signal.aborted) snack(e.message);
    } finally {
      if (!signal.aborted && v === version && state.Active)
        timer = setTimeout(refresh, 1000);
    }
  }
  signal.addEventListener("abort", () => clearTimeout(timer));
  async function act(fn) {
    try {
      await fn();
    } catch (e) {
      if (!signal.aborted) snack(e.message);
    }
    if (!signal.aborted) await refresh();
  }
  $("#allow").onchange = () => {
    const on = $("#allow").checked;
    $("#mode").hidden = on;
    $("#receive").hidden = !on;
    $("#dir").required = $("#limit").required = on;
  };
  $("#add").onclick = () => {
    const p = $("#path");
    if (p.value) {
      paths.push(p.value);
      p.value = "";
      manifest();
    }
  };
  $("#clear").onclick = () => {
    paths = [];
    act(() => api("share/stop", {}));
  };
  $("#setup").onsubmit = (e) => {
    e.preventDefault();
    act(() =>
      api("share/start", {
        interface: $("#iface").value,
        paths,
        allow_upload: $("#allow").checked,
        receive_dir: $("#dir").value,
        ttl_minutes: +$("#ttl").value,
        max_upload_mb: +$("#limit").value,
        discoverable: $("#discover").checked,
      }),
    );
  };
  $("#rotate").onclick = () => act(() => api("share/rotate-pin", {}));
  $("#stop").onclick = () => act(() => api("share/stop", {}));
  const picker = $(".share-drop input");
  function stage(files) {
    act(async () => {
      $("#start").disabled = true;
      try {
        for (const f of files) {
          if (f.size > 1024 ** 3)
            throw Error("For files over 1 GiB, add an absolute path.");
          const r = await fetch("/api/share/stage", {
            method: "POST",
            headers: {
              "X-Toolbench-Token": document.querySelector(
                "meta[name=toolbench-token]",
              ).content,
              "X-File-Name": encodeURIComponent(f.name),
            },
            body: f,
            signal,
          });
          if (!r.ok) throw Error((await r.json()).error);
        }
      } finally {
        $("#start").disabled = false;
        picker.value = "";
      }
    });
  }
  picker.onchange = () => stage([...picker.files]);
  $(".share-drop").ondragover = (e) => e.preventDefault();
  $(".share-drop").ondrop = (e) => {
    e.preventDefault();
    stage([...e.dataTransfer.files]);
  };
  refresh();
}
