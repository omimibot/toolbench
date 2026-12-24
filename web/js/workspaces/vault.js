import { api } from "../api.js";
import { esc, icon, snack, chips } from "../core.js";

const password = (label = "Master password", name = "password") =>
  `<label>${label}<input type="password" required name="${name}" autocomplete="${name === "password" ? "current-password" : "new-password"}"></label>`;
const backup = `<form id="restore"><h2>Restore encrypted backup</h2><p>Restoring replaces all accounts, notes and the master password. Older backups can roll back HOTP counters.</p><label>Backup JSON<input type="file" accept=".json" required></label>${password("Backup password")}<button class="outline">Restore backup</button></form>`;
export function mount(el, { signal, prefill }) {
  const expiry = setTimeout(() => {
    prefill = "";
  }, 60000);
  signal.addEventListener("abort", () => {
    clearTimeout(expiry);
    prefill = "";
  });
  let session = "",
    timer,
    tab = 0,
    accounts = [],
    offset = 0,
    changing = false,
    polling = false;
  const $ = (s) => el.querySelector(s);
  const hotp = new Map();
  function guard(fn) {
    return async (event) => {
      event?.preventDefault();
      const button = event?.submitter || event?.currentTarget;
      if (button) button.disabled = true;
      try {
        await fn(event);
      } catch (e) {
        if (signal.aborted) return;
        if (e.status === 401) gate(false);
        snack(e.message);
      } finally {
        if (button) button.disabled = false;
      }
    };
  }
  async function call(path, data) {
    const transition = path === "lock" || path === "backup/import";
    if (transition) changing = true;
    let result;
    try {
      result = await api("vault/" + path, data, signal, session);
    } finally {
      if (transition) changing = false;
    }
    signal.throwIfAborted();
    return result;
  }
  function form(selector, fn) {
    const node = $(selector);
    node.onsubmit = guard(async () => {
      const data = Object.fromEntries(new FormData(node));
      await fn(data, node);
    });
  }
  function restore() {
    form("#restore", async ({ password }, node) => {
      const file = node.querySelector("input").files[0];
      if (file.size > 4194304) throw Error("Backup too large");
      let backup;
      try {
        backup = JSON.parse(await file.text());
      } catch {
        throw Error("Invalid backup JSON");
      }
      if (!confirm("Replace this vault with the backup?")) return;
      await call("backup/import", { password, backup });
      gate(false);
      snack("Vault restored");
    });
  }
  function gate(setup) {
    clearInterval(timer);
    session = "";
    accounts = [];
    hotp.clear();
    el.innerHTML = `<article class="vault-gate"><span class="badge">${icon("Security")}</span><form id="gate"><h2>${setup ? "Create a local vault" : "Unlock vault"}</h2><p>${setup ? "Choose a strong, unique password. Forgotten passwords cannot be recovered." : "Your accounts stay encrypted on this device."}</p>${password()}${setup ? password("Confirm password", "confirm") : ""}<button class="primary">${setup ? "Create vault" : "Unlock"}</button></form>${setup ? backup : ""}</article>`;
    if (setup) restore();
    form("#gate", async ({ password, confirm }) => {
      if (setup) {
        if (password !== confirm) throw Error("Passwords do not match");
        await call("init", { password });
        gate(false);
      }
      session = (await call("unlock", { password })).session;
      el.innerHTML = `<div class="between"><div class="row tabs"></div><button class="tonal" id="lock">${icon("Security")}Lock now</button></div><section id="panel"></section>`;
      $("#lock").onclick = guard(async () => {
        try {
          await call("lock", {});
        } finally {
          gate(false);
        }
      });
      show(prefill ? 1 : 0);
      if (prefill) {
        $("#import textarea").value = prefill;
        prefill = "";
      }
      timer = setInterval(guard(poll), 1000);
      await poll();
    });
  }
  function show(i) {
    tab = i;
    chips(
      $(".tabs"),
      ["Codes", "Add / Import", "Backup & Security", "Notes"],
      tab,
      show,
    );
    const panel = $("#panel");
    if (i === 0) {
      panel.innerHTML = `<input type="search" aria-label="Search accounts" placeholder="Search accounts" id="filter"><button class="tonal" id="migration">Export accounts…</button><div class="vault-list"></div><dialog></dialog>`;
      $("#filter").oninput = draw;
      $("#migration").onclick = migration;
      draw();
    } else if (i === 1) add(panel);
    else if (i === 3) guard(() => notes(panel))();
    else security(panel);
  }
  async function poll() {
    if (changing || polling || !session) return;
    polling = true;
    const token = session;
    try {
      const result = await call("codes");
      if (!session || token !== session) return;
      offset = result.server_time * 1000 - performance.now();
      const changed =
        accounts.map((a) => a.id + a.counter).join() !==
        result.accounts.map((a) => a.id + a.counter).join();
      accounts = result.accounts;
      if (tab === 0) {
        if (changed) draw();
        else tick();
      }
    } catch (error) {
      if (session === token && !signal.aborted) gate(false);
      throw error;
    } finally {
      polling = false;
    }
  }
  function tick() {
    const now = Math.floor((performance.now() + offset) / 1000);
    for (const card of el.querySelectorAll(".vault-card")) {
      const a = accounts[card.dataset.index],
        code = a.code || hotp.get(a.id);
      const copy = card.querySelector(".copy");
      copy.disabled = !code;
      copy.innerHTML = esc(code || "••••••") + icon("copy");
      if (a.code) {
        const left = a.period - (now % a.period);
        card.querySelector("progress").value = left;
        card.querySelector("small").textContent = left + "s";
      }
    }
  }
  async function revealUri(path, data, d) {
    const { uri } = await call(path, data);
    if (!d.isConnected || !d.open) return;
    d.innerHTML = `<h2>Authenticator URI</h2><p>This contains unencrypted secrets. Keep it private.</p><label>Exported URI<textarea readonly spellcheck="false" rows="5"></textarea></label><button class="tonal">Select text</button><button class="primary">Close</button>`;
    d.querySelector("textarea").value = uri;
    d.querySelector(".tonal").onclick = () =>
      d.querySelector("textarea").select();
    d.querySelector(".primary").onclick = () => d.close();
  }
  function migration() {
    const d = $("dialog");
    d.innerHTML = `<h2>Google Authenticator migration</h2><p>Select up to 100 accounts. Use individual URI export for Steam Guard, 7 digits, custom periods or counters above 2⁶³−1.</p><div class="stack"></div><button class="tonal">Cancel</button><button class="primary" disabled>Reveal migration URI</button>`;
    const list = d.querySelector(".stack");
    const submit = d.querySelector(".primary");
    for (const a of accounts) {
      const label = document.createElement("label");
      const box = document.createElement("input");
      box.type = "checkbox";
      box.value = a.id;
      box.disabled =
        a.kind === "steam" ||
        a.digits === 7 ||
        (a.kind === "totp" && a.period !== 30) ||
        BigInt(a.counter) > 9223372036854775807n;
      label.append(
        box,
        [a.issuer, a.name, a.kind.toUpperCase()].filter(Boolean).join(" · "),
      );
      list.append(label);
    }
    const selected = () =>
      [...list.querySelectorAll(":checked")].map((b) => b.value);
    list.onchange = () => {
      const count = selected().length;
      submit.disabled = !count || count > 100;
      submit.textContent = `Reveal migration URI (${count}/100)`;
    };
    submit.onclick = guard(() =>
      revealUri("export/migration", { ids: selected() }, d),
    );
    d.querySelector(".tonal").onclick = () => d.close();
    d.onclose = () => d.replaceChildren();
    d.showModal();
  }
  function draw() {
    $("#migration").hidden = !accounts.length;
    const query = $("#filter").value.toLowerCase();
    const list = $(".vault-list");
    list.replaceChildren();
    accounts.forEach((a, i) => {
      if (
        !(a.issuer + " " + a.name + " " + a.kind).toLowerCase().includes(query)
      )
        return;
      const card = document.createElement("article");
      card.className = "vault-card";
      card.dataset.index = i;
      card.innerHTML = `<div class="between"><h2>${esc(a.issuer || a.name)}</h2><span class="tag">${a.kind === "steam" ? "Steam Guard" : a.kind.toUpperCase()}</span></div><p>${esc(a.issuer ? a.name : "")}</p><div class="between"><button class="copy" aria-label="Copy code"></button>${a.code ? "<small></small>" : '<button class="primary next">Next</button>'}</div>${a.code ? `<progress aria-label="Seconds remaining" max="${a.period}"></progress>` : `<small>Counter ${esc(a.counter)}</small>`}<div class="between"><button class="tonal qr">Reveal QR</button><button class="tonal uri">Reveal URI</button><button class="warn delete">Delete</button></div>`;
      const { id } = a;
      card.querySelector(".copy").onclick = guard(async () => {
        await navigator.clipboard.writeText(accounts[i].code || hotp.get(id));
        snack("Code copied");
      });
      if (!a.code)
        card.querySelector(".next").onclick = guard(async () => {
          const { code } = await call("hotp/next", { id });
          if (session) {
            hotp.set(id, code);
            tick();
            await poll();
          }
        });
      card.querySelector(".delete").onclick = guard(async () => {
        if (confirm("Delete " + a.name + "?")) {
          await call("accounts/delete", { id });
          hotp.delete(id);
          await poll();
        }
      });
      card.querySelector(".uri").onclick = guard(async () => {
        const d = $("dialog");
        d.onclose = () => d.replaceChildren();
        d.showModal();
        try {
          await revealUri("export/uri", { id }, d);
        } catch (error) {
          d.close();
          throw error;
        }
      });
      card.querySelector(".qr").onclick = guard(async () => {
        const d = $("dialog");
        const { image } = await call("qr", { id });
        if (!d.isConnected) return;
        d.innerHTML = `<h2>${esc(a.name)}</h2><p>This QR contains the secret. Keep it private.</p><img alt="Account QR"><button class="primary">Close</button>`;
        d.querySelector("img").src = image;
        d.querySelector("button").onclick = () => d.close();
        d.onclose = () => d.replaceChildren();
        d.showModal();
      });
      list.append(card);
    });
    if (!list.childElementCount) {
      list.innerHTML = `<article><h2>${accounts.length ? "No matching accounts" : "Add your first account"}</h2><p>Generate codes offline for TOTP, HOTP and Steam Guard.</p><button class="primary">Add account</button></article>`;
      list.querySelector("button").onclick = () => show(1);
    }
    tick();
  }
  async function added(path, data) {
    const { added, skipped } = await call(path, data);
    if (!session) return;
    show(0);
    await poll();
    snack(
      added == null
        ? "Accounts saved"
        : `${added} added · ${skipped} duplicates skipped`,
    );
  }
  function add(panel) {
    panel.innerHTML = `<div class="grid"><article><form id="manual"><h2>Manual entry</h2><label>Type<select name="kind"><option value="totp">TOTP</option><option value="hotp">HOTP</option><option value="steam">Steam Guard</option></select></label><label>Account name<input name="name" required></label><label>Issuer<input name="issuer"></label><label>Secret<input name="secret" required type="password" autocomplete="off"></label><label>Encoding<select name="encoding"><option value="base32">Base32</option><option value="base64">Base64</option></select></label><div id="params"></div><button class="primary">Save account</button></form></article><article><form id="import"><h2>Import accounts</h2><label>Open a Steam maFile<input type="file" accept=".maFile,.json"></label><label>Authenticator, Steam or Google migration URI, or maFile JSON<textarea required spellcheck="false" autocomplete="off" name="uri" placeholder="otpauth://…"></textarea></label><button class="tonal">Preview</button></form><div id="preview"></div></article></div>`;
    const kind = $("[name=kind]");
    kind.onchange = () => {
      $("[name=encoding]").value = kind.value === "steam" ? "base64" : "base32";
      $("#params").innerHTML =
        kind.value === "steam"
          ? ""
          : `<label>Algorithm<select name="algorithm"><option>SHA1</option><option>SHA256</option><option>SHA512</option></select></label><label>Digits<select name="digits"><option>6</option><option>7</option><option>8</option></select></label>${kind.value === "hotp" ? '<label>Counter<input name="counter" pattern="[0-9]+" required value="0"></label>' : '<label>Period (seconds)<input type="number" min="1" max="86400" required name="period" value="30"></label>'}`;
    };
    kind.onchange();
    form("#manual", (q) =>
      added("accounts", {
        ...q,
        digits: Number(q.digits || 0),
        period: Number(q.period || 0),
      }),
    );
    const preview = $("#preview"),
      input = $("textarea");
    const picker = $("#import [type=file]");
    picker.onchange = () => {
      input.required = !picker.files.length;
      if (picker.files.length) input.value = "";
      preview.replaceChildren();
    };
    input.oninput = () => {
      picker.value = "";
      input.required = true;
      preview.replaceChildren();
    };
    form("#import", async ({ uri }) => {
      const file = picker.files[0];
      const current = () =>
        preview.isConnected &&
        picker.files[0] === file &&
        (file || input.value === uri);
      if (file) {
        if (file.size > 100000) throw Error("Steam maFile is too large");
        uri = await file.text();
        if (!current()) return;
      }
      const { accounts } = await call("import/preview", { uri });
      if (!current()) return;
      preview.innerHTML = `<div class="scroll"><table><thead><tr><th>Issuer</th><th>Account</th><th>Type</th></tr></thead><tbody>${accounts.map((a, i) => `<tr><td>${esc(a.issuer)}</td><td>${esc(a.name)}</td><td>${a.kind.toUpperCase()}${a.suggestSteam ? `<label><input type="checkbox" value="${i}">Use Steam Guard?</label>` : ""}</td></tr>`).join("")}</tbody></table></div><button class="primary">Import accounts</button>`;
      preview.querySelector("button").onclick = guard(() =>
        added("import/commit", {
          uri,
          steam: [...preview.querySelectorAll(":checked")].map((c) =>
            Number(c.value),
          ),
        }),
      );
    });
  }
  async function notes(panel) {
    panel.innerHTML = `<div class="grid"><article class="stack"><div class="between"><h2>Encrypted notes</h2><button class="tonal" id="new-note">New note</button></div><input type="search" autocomplete="off" placeholder="Search notes" aria-label="Search notes"><select aria-label="Filter by tag"><option value="">All tags</option></select><div class="stack note-list"></div></article><article><form id="note" autocomplete="off"><label>Title<input name="title" required></label><label>Tags<input name="tags" placeholder="Comma separated"></label><label>Note or snippet<textarea name="body" rows="10" spellcheck="false"></textarea></label><div class="row"><button disabled class="primary">Save note</button><button class="tonal" type="button" id="copy-note">Copy</button><button type="button" class="warn" id="delete-note" disabled>Delete</button></div></form></article></div>`;
    const editor = $("#note"),
      fields = editor.elements,
      search = $("[type=search]"),
      filter = $("select"),
      list = $(".note-list"),
      del = $("#delete-note");
    let id = "";
    function edit(n = {}) {
      id = n.id || "";
      fields.title.value = n.title || "";
      fields.tags.value = (n.tags || []).join(", ");
      fields.body.value = n.body || "";
      del.disabled = !id;
    }
    $("#new-note").onclick = () => {
      edit();
      fields.title.focus();
    };
    $("#copy-note").onclick = guard(async () => {
      await navigator.clipboard.writeText(fields.body.value);
      snack("Note copied");
    });
    const { notes: items } = await call("notes");
    if (!editor.isConnected) return;
    editor.querySelector(".primary").disabled = false;
    for (const tag of [...new Set(items.flatMap((n) => n.tags))].sort())
      filter.add(new Option(tag, tag));
    function render() {
      list.replaceChildren();
      for (const n of items) {
        if (filter.value && !n.tags.includes(filter.value)) continue;
        if (
          ![n.title, n.body, ...n.tags]
            .join(" ")
            .toLowerCase()
            .includes(search.value.toLowerCase())
        )
          continue;
        const b = document.createElement("button");
        b.className = "outline";
        b.textContent =
          n.title + (n.tags.length ? " · " + n.tags.join(", ") : "");
        b.onclick = () => edit(n);
        list.append(b);
      }
      if (!list.childElementCount)
        list.textContent = items.length
          ? "No matching notes"
          : "Save your first note or snippet.";
    }
    search.oninput = filter.onchange = render;
    render();
    form("#note", async (data) => {
      await call("notes", {
        ...data,
        id,
        tags: data.tags
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
      });
      if (editor.isConnected) await notes(panel);
    });
    del.onclick = guard(async () => {
      if (!confirm("Delete this note?")) return;
      await call("notes/delete", { id });
      if (editor.isConnected) await notes(panel);
    });
  }
  function security(panel) {
    panel.innerHTML = `<div class="grid"><article><form id="change"><h2>Change password</h2><p>Locks after 5 minutes of inactivity or 30 minutes total. Viewing codes does not reset the timer.</p>${password()}${password("New password", "newPassword")}${password("Confirm new password", "confirm")}<button class="primary">Change password</button></form></article><article><h2>Encrypted backup</h2><p>Keep this file and its password safe.</p><button class="tonal" id="export">Export encrypted backup</button>${backup}</article></div>`;
    form("#change", async ({ password, newPassword, confirm }, node) => {
      if (newPassword !== confirm) throw Error("Passwords do not match");
      await call("password", { password, newPassword });
      node.reset();
      snack("Password changed");
    });
    $("#export").onclick = guard(async () => {
      const { backup } = await call("backup/export", {});
      const link = document.createElement("a");
      link.href = URL.createObjectURL(
        new Blob([JSON.stringify(backup)], { type: "application/json" }),
      );
      link.download = "toolbench-vault.json";
      link.click();
      snack("Export started · " + link.download);
      setTimeout(() => URL.revokeObjectURL(link.href), 10000);
    });
    restore();
  }
  guard(async () => gate((await call("status")).state === "uninitialized"))();
  return {
    dispose() {
      clearInterval(timer);
      if (session) api("vault/lock", {}, undefined, session).catch(() => {});
      session = "";
      hotp.clear();
      accounts = [];
    },
  };
}
