import { esc, icon, badge, snack, fmt, table, chips, bindLabels, t } from "../core.js";
const art = `<svg class="art" viewBox="0 0 180 164" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round">
<path opacity=".48" d="M0 140l47-24m-33 48 71-36m45 0 50 25M122 53l48-24v-9m-21 78 31-16M28 85l-13-7V58" stroke-dasharray="4 4"/>
<path d="M12 110l78 40 79-40-79-40z" fill="currentColor" opacity=".14"/>
${[74, 50, 26].map((y) => `<g transform="translate(36 ${y})"><path d="M0 24 53 0l53 24v18L53 68 0 42z" fill="var(--primary-container)"/><path d="M53 50l53-26v18L53 68z" fill="currentColor" opacity=".48"/><path d="M0 24l53 26 53-26M53 50v18M8 37l20 10"/><circle cx="44" cy="55" r="2" fill="currentColor"/></g>`).join("")}
<path d="M26 32h12m-6-6v12M150 123h12m-6-6v12"/><circle cx="15" cy="55" r="3"/><circle cx="170" cy="17" r="3"/></svg>`;

export async function mount(el, ctx) {
  const { api, updated, navigate, signal } = ctx;
  const $ = (s) => el.querySelector(s);
  let timer,
    latest,
    ports = [],
    busy = false;
  signal.addEventListener("abort", () => clearTimeout(timer));
  async function refresh() {
    if (busy || signal.aborted) return;
    busy = true;
    clearTimeout(timer);
    try {
      const [s, listeners, mem, vault, share] = await Promise.all([
        api("system"),
        api("ports"),
        api("memory/status"),
        api("vault/status"),
        api("share/status"),
      ]);
      if (signal.aborted) return;
      ports = listeners.ports;
      latest = [s, mem, vault, share, new Date()];
      paint(...latest);
      el.classList.remove("loading-summary");
    } catch (err) {
      if (!signal.aborted) {
        updated.textContent = t("Refresh failed");
        snack(err.message);
      }
    } finally {
      busy = false;
      if (!signal.aborted) timer = setTimeout(refresh, 15000);
    }
  }

  function paint(s, { snapshot: snap, policy: pol }, vault, share, time) {
    updated.innerHTML =
      '<i class="dot"></i>' +
      t("Updated ") +
      time.toLocaleTimeString(document.documentElement.lang);
    const d = s.disks?.[0];
    const used = d?.total ? Math.round(100 * (1 - d.available / d.total)) : 0;
    $(".host b").title = $(".host b").textContent = s.hostname;
    $(".spec").textContent = [
      s.os === "linux" ? "Linux" : "Windows",
      s.arch,
      s.cpus + t(" CPUs"),
      s.go,
    ].join(" · ");
    const policy = $("#policy");
    policy.className = "tag " + (pol.enabled ? "good" : "off");
    policy.textContent = pol.enabled
      ? t("Auto · ≥") + pol.threshold_percent + "%"
      : t("Auto OFF");
    $("#ram").textContent = snap.total_bytes ? snap.used_percent + "%" : "—";
    $("#ram-bar").value = snap.used_percent || 0;
    $("#ram-free").textContent =
      (snap.total_bytes
        ? fmt(snap.available_bytes) +
          t(" free of ") +
          fmt(snap.total_bytes) +
          " · "
        : "") +
      t("App ") +
      fmt(s.rss);
    $("#disk").textContent = d ? used + "%" : "—";
    $("#disk-bar").value = used;
    $("#disk-free").textContent = d
      ? fmt(d.available) + t(" free of ") + fmt(d.total)
      : t("Unavailable");
    $("#vault-state").textContent =
      {
        uninitialized: t("Set up vault"),
        locked: t("Locked"),
        unlocked: t("Unlocked"),
      }[vault.state] || t("Unavailable");
    $("#share-state").textContent = share.Active ? t("Active") : t("Offline");
    $("#port-count").textContent = ports.length;
    const scroll = $("#ports .scroll");
    const x = scroll?.scrollLeft,
      y = scroll?.scrollTop;
    filter();
    if (scroll) $("#ports .scroll").scrollTo(x, y);
    $("#details").textContent =
      s.cwd +
      "\n" +
      s.disks
        .map(
          (v) =>
            v.path + " · " + fmt(v.available) + t(" free of ") + fmt(v.total),
        )
        .join("\n");
    $(".tools").innerHTML = Object.entries(s.tools)
      .map(
        ([k, v], i) =>
          `<div class="between"><div class="row">${badge(["CTF", "Disk", "Logs", "Security", "Dev", "Security", "Network"][i])}<code>${esc(k)}</code></div><span class="tag ${v ? "good" : "off"}">${v ? t("Installed") : t("Not found")}</span></div>`,
      )
      .join("");
  }

  el.classList.add("loading-summary");
  el.innerHTML = `<div class="stats">
<article class="host"><h2>${badge("host")}Local host</h2><b>…</b><p class="spec"></p>${art}</article>
<article><div class="between"><h2>${badge("memory")}Memory</h2><span class="tag off" id="policy">…</span></div>
<div class="metric"><span id="ram">…</span><small> RAM used</small></div>
<progress aria-label="RAM used" id="ram-bar" max="100"></progress><p id="ram-free"></p>
<div class="row"><button class="tonal compact-btn" id="quick-clean">${icon("clean")}Clean now</button><button class="outline compact-btn" id="open-memory">Manage</button></div></article>
<article><h2>${badge("Disk")}Disk usage</h2><div class="metric"><span id="disk">…</span><small> used</small></div>
<progress aria-label="Disk used" id="disk-bar" max="100"></progress><p id="disk-free"></p></article></div>
<div class="services">
<button data-page="vault">${badge("Security")}Vault <span id="vault-state">…</span></button>
<button data-page="share">${badge("share")}LAN Share <span id="share-state">…</span></button>
</div>
<div class="bottom"><article class="stack"><div class="between"><h2>${icon("ports")}Listening ports <span class="tag" id="port-count">…</span></h2><div class="row"><input class="search-inline" id="port-search" placeholder="Filter port or process" aria-label="Filter listening ports" /><div id="filters" class="row"></div></div></div><div id="ports"></div></article>
<article class="stack"><h2>${icon("Dev")}Companion tools</h2><div class="tools"></div></article></div>
<details><summary>System details</summary><pre id="details"></pre></details>`;
  for (const b of el.querySelectorAll("[data-page]"))
    b.onclick = () => navigate(b.dataset.page);
  document.querySelector("#refresh").onclick = refresh;
  el.insertAdjacentHTML(
    "afterbegin",
    `<article class="stack smart"><div class="between"><h2>${icon("Dev")}Smart Paste</h2><small>Local detection · No clipboard monitoring</small></div><textarea rows="2" aria-label="Smart Paste" placeholder="Paste a link, token, color, JSON or schedule…" autocomplete="off" spellcheck="false"></textarea><div class="row"><button class="primary" disabled>Open tool</button><small aria-live="polite"></small></div></article>`,
  );
  bindLabels(el, signal);
  document.addEventListener(
    "languagechange",
    () => {
      $("#filters").replaceChildren();
      if (latest) paint(...latest);
      box.oninput();
    },
    { signal },
  );
  const box = $(".smart textarea"),
    open = $(".smart button");
  box.oninput = () => {
    const target = detect(box.value.trim());
    open.disabled = !target;
    open.textContent = target ? t("Open ") + t(target[2]) : t("Open tool");
    $(".smart .row small").textContent =
      box.value && !target ? t("No match yet") : "";
    open.onclick = () => {
      if (target) {
        ctx.jump(target[0], target[1], box.value.trim());
        box.value = "";
      }
    };
  };
  $("#open-memory").onclick = () => navigate("system", "memory");
  $("#quick-clean").onclick = async (e) => {
    const btn = e.currentTarget;
    btn.disabled = true;
    try {
      const { result } = await api("memory/clean", {});
      snack(
        result.reclaimed_bytes > 0
          ? `${t("Reclaimed ")}${fmt(result.reclaimed_bytes)} (${result.actions.join(", ")})`
          : `${t("Cleanup complete")} (${result.actions.join(", ")})`,
      );
      await refresh();
    } catch (err) {
      if (!signal.aborted) snack(err.message);
    } finally {
      btn.disabled = false;
    }
  };
  let protoKey = 0;
  function filter(key = protoKey) {
    if (key !== protoKey || !$("#filters").children.length)
      chips($("#filters"), [t("All"), "TCP", "UDP"], key, filter);
    protoKey = key;
    const q = ($("#port-search")?.value || "").trim().toLowerCase();
    $("#ports").innerHTML = table(
      ["Port", "Protocol", "Address", "Process", "PID"].map(t),
      ports
        .filter((p) => !key || p.Protocol === ["", "TCP", "UDP"][key])
        .filter(
          (p) =>
            !q ||
            String(p.Port).includes(q) ||
            (p.Process || "").toLowerCase().includes(q) ||
            (p.Address || "").toLowerCase().includes(q),
        )
        .map((p) => [
          `<code>${p.Port}</code>`,
          `<span class="tag ${p.Protocol === "UDP" ? "udp" : ""}">${p.Protocol}</span>`,
          esc(p.Address),
          esc(p.Process) || "—",
          p.PID || "—",
        ]),
    );
  }
  $("#port-search").oninput = () => filter(protoKey);
  await refresh();
}

function detect(s) {
  if (/^-----BEGIN (?:RSA |EC )?(?:PRIVATE|PUBLIC) KEY-----/.test(s))
    return ["analyze", "key-inspect", "PEM Key Inspector"];
  if (/^docker +run +/.test(s))
    return ["studio", "docker-compose", "Docker Run to Compose"];
  if (/^curl +/.test(s)) return ["studio", "curl", "cURL to Code"];
  if (/^-----BEGIN CERTIFICATE( REQUEST)?-----/.test(s))
    return ["analyze", "x509", "X.509 Decoder"];
  if (!s) return;
  if (/^(otpauth|otpauth-migration|steam):\/\//i.test(s))
    return ["vault", undefined, "Vault · Add / Import"];
  if (/^[\[{]/.test(s)) {
    try {
      JSON.parse(s);
      return ["studio", "json", "JSON"];
    } catch {
      // Share snippets can also start with a bracket.
    }
  }
  if (
    /https?:\/\/\S+|^BV[\w]{10}$|^av\d+$|^(?:www\.)?(?:bilibili\.com|b23\.tv|youtube\.com|youtu\.be|douyin\.com)\//i.test(
      s,
    )
  )
    return ["links", "clean", "Clean & Parse"];
  if (/^[\w-]+\.[\w-]+\.[\w-]*$/.test(s)) return ["studio", "jwt", "JWT"];
  if (
    /^@(hourly|daily|weekly|monthly)$|^(?:[\d*,\/-]+\s+){3}[\da-z*,\/-]+\s+[\da-z*,\/-]+$/i.test(
      s,
    )
  )
    return ["studio", "cron", "Cron"];
  if (/^(?:[\d.]+|[\da-f:.]*:[\da-f:.]*)\/\d{1,3}$/i.test(s))
    return ["system", "cidr", "CIDR"];
  if (/^#(?:[a-f\d]{3}|[a-f\d]{6}|[a-f\d]{8})$|^(rgb|hsl)\(.+\)$/i.test(s))
    return ["studio", "color", "Color & Contrast"];
  if (/^-?\d{10}(\d{3})?$/.test(s)) return ["studio", "timestamp", "Timestamp"];
  if (/^[a-z\d+/]{4,}={0,2}$|^[a-z\d+/]{2,3}={1,2}$/i.test(s)) {
    try {
      atob(s);
      return ["analyze", "auto-decode", "Auto decode"];
    } catch {}
  }
}
