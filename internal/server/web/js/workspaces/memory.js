import {
  esc,
  icon,
  badge,
  snack,
  fmt,
  fmtTime,
  table,
  chips,
  chart,
} from "../core.js";
export function mount(el, { api, updated, signal }) {
  const $ = (s) => el.querySelector(s);
  let live = true,
    dirty = false,
    mode = "threshold",
    latest = null;

  el.innerHTML = `<div id="mem-stats" class="stats"></div>
<article class="stack mem-chart-card"><div class="between"><h2>${icon("Memory")}Live memory pressure</h2><div class="row"><button class="chip active" id="mem-live" aria-pressed="true">Live 3s</button><button class="outline compact-btn" id="mem-preview">Preview dry run</button><button class="primary compact-btn" id="mem-clean-now">${icon("clean")}Clean now</button></div></div><div id="mem-chart"></div></article>
<div class="grid">
  <article><form class="stack" id="mem-form">
    <h2>${icon("shield")}Auto-clean policy</h2>
    <div class="toggle-row"><div><strong>Automatic memory cleanup</strong><p>Monitor RAM usage in the background and reclaim safely</p></div><label class="switch"><input type="checkbox" name="enabled" role="switch" /><span></span></label></div>
    <div><p class="field-caption">Trigger mode</p><div class="row" id="mem-modes"></div></div>
    <div class="field-grid">
      <label>Threshold (% RAM)<input type="number" name="threshold_percent" min="50" max="95" step="1" /></label>
      <label>Interval (minutes)<input type="number" name="interval_minutes" min="1" max="1440" /></label>
      <label>Poll interval (sec)<input type="number" name="poll_seconds" min="5" max="300" /></label>
      <label>Cooldown (sec)<input type="number" name="cooldown_seconds" min="15" max="3600" /></label>
    </div>
    <div class="toggle-row"><div><strong>Trim process working sets</strong><p id="hint-trim">Windows EmptyWorkingSet on accessible user processes</p></div><label class="switch"><input type="checkbox" name="trim_processes" role="switch" /><span></span></label></div>
    <div class="toggle-row"><div><strong>Drop Linux kernel caches</strong><p id="hint-drop">Runs sync then writes /proc/sys/vm/drop_caches (root required)</p></div><label class="switch"><input type="checkbox" name="drop_caches" role="switch" /><span></span></label></div>
    <div class="field-grid">
      <label>Linux drop_caches level<select name="drop_caches_level"><option value="1">1 · PageCache</option><option value="2">2 · Dentries & inodes</option><option value="3">3 · All clean caches</option></select></label>
      <label>Temp min age (minutes)<input type="number" name="temp_min_age_minutes" min="5" max="43200" /></label>
    </div>
    <div class="toggle-row"><div><strong>Clean stale temp files</strong><p id="hint-temp">Opt-in: removes only old regular files in the OS temp folder</p></div><label class="switch"><input type="checkbox" name="clean_temp" role="switch" /><span></span></label></div>
    <label>Excluded processes (comma-separated)<input name="exclude_processes" placeholder="explorer.exe, Code.exe, toolbench" /></label>
    <div id="mem-cap-note" class="mem-note" hidden></div>
    <div class="row"><button class="primary" type="submit" id="mem-save">Save policy</button><button class="tonal" type="button" id="mem-reset-dirty" hidden>Discard edits</button></div>
  </form></article>
  <div class="stack">
    <article class="stack"><div class="between"><h2>${icon("host")}Top memory processes</h2><input class="search-inline" id="proc-search" placeholder="Filter PID or process" aria-label="Filter processes" /></div><div id="mem-procs"></div></article>
    <article class="stack"><div class="between"><h2>${icon("Logs")}Cleanup history</h2><span class="tag" id="mem-hist-count">0 runs</span></div><div id="mem-last-notes"></div><div id="mem-history"></div></article>
  </div>
</div>`;

  const form = $("#mem-form");
  const modes = ["threshold", "interval", "both"];
  const modeLabels = ["Threshold", "Interval", "Both"];

  function drawModes() {
    chips(
      $("#mem-modes"),
      modeLabels,
      Math.max(0, modes.indexOf(mode)),
      (idx) => {
        mode = modes[idx];
        dirty = true;
        $("#mem-reset-dirty").hidden = false;
        drawModes();
      },
    );
  }

  function fillForm(p, caps) {
    mode = p.mode || "threshold";
    drawModes();
    form.enabled.checked = !!p.enabled;
    form.threshold_percent.value = p.threshold_percent;
    form.interval_minutes.value = p.interval_minutes;
    form.poll_seconds.value = p.poll_seconds;
    form.cooldown_seconds.value = p.cooldown_seconds;
    form.trim_processes.checked = !!p.trim_processes;
    form.drop_caches.checked = !!p.drop_caches;
    form.drop_caches_level.value = String(p.drop_caches_level || 1);
    form.clean_temp.checked = !!p.clean_temp;
    form.temp_min_age_minutes.value = p.temp_min_age_minutes;
    form.exclude_processes.value = (p.exclude_processes || []).join(", ");
    if (caps?.temp_dir) {
      $("#hint-temp").textContent =
        "Opt-in: removes only old regular files inside " + caps.temp_dir;
    }
    if (caps?.privilege_note) {
      $("#mem-cap-note").textContent = caps.privilege_note;
      $("#mem-cap-note").hidden = false;
    }
    dirty = false;
    $("#mem-reset-dirty").hidden = true;
  }

  function readForm() {
    return {
      enabled: form.enabled.checked,
      mode,
      threshold_percent: Number(form.threshold_percent.value),
      interval_minutes: Number(form.interval_minutes.value),
      poll_seconds: Number(form.poll_seconds.value),
      cooldown_seconds: Number(form.cooldown_seconds.value),
      trim_processes: form.trim_processes.checked,
      drop_caches: form.drop_caches.checked,
      drop_caches_level: Number(form.drop_caches_level.value),
      clean_temp: form.clean_temp.checked,
      temp_min_age_minutes: Number(form.temp_min_age_minutes.value),
      exclude_processes: form.exclude_processes.value
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
    };
  }

  function renderProcs(procs) {
    const q = ($("#proc-search")?.value || "").trim().toLowerCase();
    const list = (procs || []).filter(
      (p) =>
        !q ||
        String(p.pid).includes(q) ||
        (p.name || "").toLowerCase().includes(q),
    );
    $("#mem-procs").innerHTML = table(
      ["PID", "Process", "RSS", "% RAM"],
      list.map((p) => [
        `<code>${p.pid}</code>`,
        esc(p.name),
        fmt(p.rss_bytes),
        p.percent.toFixed(1) + "%",
      ]),
    );
  }

  function paint(st, forceForm = false) {
    if (!el.isConnected) return;
    latest = st;
    const snap = st.snapshot,
      pol = st.policy,
      stats = st.stats;
    if (updated) {
      updated.innerHTML =
        '<i class="dot"></i>Updated ' + new Date().toLocaleTimeString();
    }
    const cacheBits = [];
    if (snap.cached_bytes) cacheBits.push("Cache " + fmt(snap.cached_bytes));
    if (snap.buffers_bytes) cacheBits.push("Buf " + fmt(snap.buffers_bytes));
    if (snap.reclaimable_bytes)
      cacheBits.push("Slab " + fmt(snap.reclaimable_bytes));
    if (snap.swap_total_bytes)
      cacheBits.push(
        `Swap ${fmt(snap.swap_used_bytes)}/${fmt(snap.swap_total_bytes)}`,
      );
    if (snap.psi_some_avg10)
      cacheBits.push(`PSI ${snap.psi_some_avg10.toFixed(2)}`);

    const modeDesc =
      pol.mode === "threshold"
        ? `Threshold ≥ ${pol.threshold_percent}%`
        : pol.mode === "interval"
          ? `Every ${pol.interval_minutes} min`
          : `≥ ${pol.threshold_percent}% or every ${pol.interval_minutes}m`;

    $("#mem-stats").innerHTML = `<article class="host">
      <h2>${badge("memory")}System RAM</h2>
      <div class="metric">${snap.total_bytes ? snap.used_percent.toFixed(1) + "<small>% used</small>" : "N/A"}</div>
      ${snap.total_bytes ? `<progress max="100" value="${snap.used_percent}"></progress>` : ""}
      <p class="spec">${snap.total_bytes ? `${fmt(snap.available_bytes)} free of ${fmt(snap.total_bytes)}` : "Host metrics unavailable"}${cacheBits.length ? "<br>" + esc(cacheBits.join(" · ")) : ""}</p>
    </article>
    <article>
      <div class="between"><h2>${badge("shield")}Auto-clean guard</h2><span class="tag ${pol.enabled ? "good" : "off"}">${pol.enabled ? "Active" : "Paused"}</span></div>
      <div class="metric">${fmt(stats.total_reclaimed_bytes).replace(" ", " <small>")}</small></div>
      <p>${modeDesc} · ${stats.total_runs} runs (${stats.auto_runs} auto)${stats.cooldown_remaining_sec ? ` · cooldown ${stats.cooldown_remaining_sec}s` : ""}</p>
    </article>
    <article>
      <h2>${badge("host")}Toolbench footprint</h2>
      <div class="metric">${fmt(snap.process_rss_bytes).replace(" ", " <small>")}</small></div>
      <p>Go heap ${fmt(snap.process_heap_bytes)} · in-use ${fmt(snap.process_heap_inuse)} · temp freed ${fmt(stats.total_temp_freed_bytes)}</p>
    </article>`;

    const vals = (st.samples || []).map((s) => s.used_percent);
    $("#mem-chart").innerHTML = vals.length
      ? chart(vals, `RAM usage % (latest ${vals[vals.length - 1].toFixed(1)}%)`)
      : "<p>Collecting memory samples…</p>";

    if (forceForm || !dirty) fillForm(pol, snap.capabilities);
    renderProcs(snap.top_processes);

    const hist = st.history || [];
    $("#mem-hist-count").textContent = `${hist.length} recent`;
    const latestNotes = hist[0]?.notes || [];
    $("#mem-last-notes").innerHTML = latestNotes.length
      ? `<div class="mem-note">${latestNotes.map(esc).join("<br>")}</div>`
      : "";
    $("#mem-history").innerHTML = table(
      ["Time", "Trigger", "RAM %", "Reclaimed", "Temp", "Actions"],
      hist.map((h) => [
        fmtTime(h.timestamp),
        `<span class="tag ${h.dry_run ? "off" : h.trigger === "threshold" || h.trigger === "interval" ? "good" : ""}">${esc(h.trigger)}</span>`,
        `${h.before_used_percent.toFixed(1)}% → ${h.after_used_percent.toFixed(1)}%`,
        fmt(h.reclaimed_bytes),
        h.temp_files_removed
          ? `${h.temp_files_removed} (${fmt(h.temp_freed_bytes)})`
          : "—",
        esc((h.actions || []).join(", ")),
      ]),
    );
  }

  let polling = false;
  async function refresh(forceForm = false) {
    if (polling) return;
    polling = true;
    try {
      paint(await api("memory/status"), forceForm);
    } catch (err) {
      if (!signal.aborted) snack(err.message);
    } finally {
      polling = false;
    }
  }

  async function runClean(dryRun) {
    const btn = dryRun ? $("#mem-preview") : $("#mem-clean-now");
    btn.disabled = true;
    try {
      const p = readForm();
      const resp = await api("memory/clean", {
        dry_run: dryRun,
        trim_processes: p.trim_processes,
        drop_caches: p.drop_caches,
        drop_caches_level: p.drop_caches_level,
        clean_temp: p.clean_temp,
        temp_min_age_minutes: p.temp_min_age_minutes,
        exclude_processes: p.exclude_processes,
      });
      paint(resp.status);
      const r = resp.result;
      snack(
        dryRun
          ? `Dry run: ${r.processes_trimmed} procs eligible, ${r.temp_files_removed} temp files (${fmt(r.temp_freed_bytes)})`
          : `Cleaned: ${fmt(r.reclaimed_bytes)} RAM, ${fmt(r.temp_freed_bytes)} temp (${r.duration_ms} ms)`,
      );
    } catch (err) {
      if (!signal.aborted) snack(err.message);
    } finally {
      btn.disabled = false;
    }
  }

  form.oninput = () => {
    dirty = true;
    $("#mem-reset-dirty").hidden = false;
  };
  form.onchange = form.oninput;
  $("#mem-reset-dirty").onclick = () => {
    if (latest) fillForm(latest.policy, latest.snapshot.capabilities);
  };
  form.onsubmit = async (e) => {
    e.preventDefault();
    const saveBtn = $("#mem-save");
    saveBtn.disabled = true;
    try {
      const st = await api("memory/policy", readForm());
      paint(st, true);
      snack(
        st.policy.enabled
          ? `Auto-clean enabled (${st.policy.mode})`
          : "Auto-clean policy saved (paused)",
      );
    } catch (err) {
      if (!signal.aborted) snack(err.message);
    } finally {
      saveBtn.disabled = false;
    }
  };
  $("#mem-clean-now").onclick = () => runClean(false);
  $("#mem-preview").onclick = () => runClean(true);
  $("#proc-search").oninput = () => {
    if (latest) renderProcs(latest.snapshot.top_processes);
  };
  $("#mem-live").onclick = (e) => {
    live = !live;
    e.currentTarget.setAttribute("aria-pressed", String(live));
    e.currentTarget.classList.toggle("active", live);
    e.currentTarget.textContent = live ? "Live 3s" : "Paused";
  };

  refresh(true);
  const timer = setInterval(() => {
    if (live && !document.hidden) refresh();
  }, 3000);
  return {
    dispose() {
      clearInterval(timer);
    },
  };
}
