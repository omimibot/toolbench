import { esc, icon, snack } from "../core.js";

let draft = "";
const fields = (data) =>
  '<dl class="link-fields">' +
  Object.entries(data)
    .filter(([, value]) => value != null && String(value) !== "")
    .map(
      ([key, value]) =>
        `<div><dt>${esc(key.replaceAll("_", " "))}</dt><dd>${esc(Array.isArray(value) ? value.join(" · ") : value)}</dd></div>`,
    )
    .join("") +
  "</dl>";
const active = (j) => ["running", "queued"].includes(j.state);

export function mount(el, { tool, signal, api, navigate }) {
  const $ = (s) => el.querySelector(s);
  const media = tool.id === "media",
    inspect = tool.id === "inspect";
  const call = async (path, data) => {
    const result = await api("links/" + path, data);
    signal.throwIfAborted();
    return result;
  };
  el.innerHTML = `<div class="stack link-hub"><article class="stack">
 <div class="row"><span class="badge">${icon("links")}</span><h2>${media ? "Fetch public media" : inspect ? "Inspect a page or create a QR code" : "Universal Link Hub · 万链合一"}</h2></div>
 <label>Share text, URL or Bilibili ID<textarea id="shared" maxlength="16000" placeholder="Paste a share snippet, https://… or BV17x411w7KC"></textarea></label>
 ${
   media
     ? `<small>Only download public, non-DRM media you have permission to save. Companions handle their own network requests.</small>
 <div class="row"><label>Preset<select id="preset"><option value="direct">Direct file</option><option>best</option><option>1080p</option><option>720p</option><option>audio-mp3</option><option>audio-m4a</option></select></label><label class="row"><input id="subs" type="checkbox" disabled>Subtitles</label></div>
 <div class="row"><button class="primary" id="download">Download</button><button class="outline" id="probe">Probe formats</button></div>`
     : inspect
       ? `
 <div class="row"><select id="target" aria-label="QR content"><option value="cleaned">Cleaned URL</option><option value="original">Original URL</option></select><button class="tonal" id="qr">Generate QR</button><button class="primary" id="inspect">Inspect online</button></div>
 <small>QR generation is offline. Inspect contacts the original URL and follows public redirects.</small>`
       : `
 <div class="row"><button class="primary" id="parse">Clean &amp; parse</button><small>Offline · Recognized signatures keep their query parameters</small></div>`
 }
 </article><div id="result" aria-live="polite"></div>${
   media
     ? `<article class="stack"><h2>Local Transcode</h2>
 <small>Use a trusted local media file. Requires FFmpeg on PATH.</small>
 <label>Absolute file path<input id="local-path" autocomplete="off"></label>
 <div class="field-grid"><label>Output preset<select id="local-preset"><option>audio-mp3</option><option>audio-m4a</option><option>audio-wav</option><option>video-720p</option><option>video-480p</option><option>gif</option></select></label>
 <label>Start (optional)<input id="local-start" placeholder="HH:MM:SS or seconds"></label>
 <label>End (optional)<input id="local-end" placeholder="HH:MM:SS or seconds"></label></div>
 <div><button class="primary" id="transcode">Transcode</button></div></article>
 <article class="stack"><h2>Companions &amp; jobs</h2><div id="status">Checking local tools…</div></article>`
     : ""
 }</div>`;
  $("#shared").value = draft;
  $("#shared").oninput = (e) => {
    draft = e.target.value;
    $("#result").replaceChildren();
  };
  const result = $("#result");
  function action(button, fn) {
    button.onclick = async () => {
      button.disabled = true;
      try {
        await fn();
      } catch (e) {
        if (!signal.aborted) snack(e.message);
      } finally {
        button.disabled = false;
      }
    };
  }
  const parse = (qr) => call("parse", { input: $("#shared").value, qr });
  const show = (html) => {
    result.innerHTML = `<article class="stack">${html}</article>`;
  };
  if (!media && !inspect)
    action($("#parse"), async () => {
      const { platform, cleaned, av, ...details } = await parse();
      show(
        `<h2>${esc(platform)}</h2><label>Cleaned URL<input readonly value="${esc(cleaned)}"></label><div class="row"><button class="tonal" id="copy">Copy cleaned URL</button><button class="outline" id="next">Inspect &amp; QR</button></div>` +
          fields({ ...details, AV: av ? "av" + av : null }),
      );
      action($("#copy"), async () => {
        await navigator.clipboard.writeText(cleaned);
        snack("Copied");
      });
      $("#next").onclick = () => navigate("links", "inspect");
    });
  if (inspect) {
    action($("#qr"), async () => {
      const data = await parse($("#target").value);
      show(
        `<img class="link-qr" alt="URL QR code" src="${esc(data.qr)}">` +
          fields({
            encoded: data[$("#target").value],
            warnings: data.warnings,
          }),
      );
    });
    action($("#inspect"), async () =>
      show(fields(await call("inspect", { url: (await parse()).original }))),
    );
  }
  if (!media) return;
  let timer,
    sequence = 0;
  async function refresh() {
    clearTimeout(timer);
    const n = ++sequence;
    try {
      const s = await call("media/status");
      if (n !== sequence) return;
      const describe = (t) =>
        t.available ? t.version + " · " + t.path : "Unavailable";
      $("#status").innerHTML =
        fields({
          "yt-dlp": describe(s.yt_dlp),
          ffmpeg: describe(s.ffmpeg),
          downloads: s.directory,
        }) +
        s.jobs
          .map(
            (j) =>
              `<div class="row link-job"><strong>${esc(j.preset)}</strong>${esc(j.state)} ${esc(j.progress)}% ${esc(j.error || j.files?.join(", "))}${active(j) ? `<button class="outline" data-id="${esc(j.id)}">Cancel</button>` : ""}</div>`,
          )
          .join("");
      for (const b of el.querySelectorAll("[data-id]"))
        action(b, async () => {
          await call("media/cancel", { id: b.dataset.id });
          await refresh();
        });
      if (s.jobs.some(active)) timer = setTimeout(refresh, 1200);
    } catch (e) {
      if (!signal.aborted) $("#status").textContent = e.message;
    }
  }
  $("#preset").onchange = () => {
    $("#subs").disabled = $("#preset").value === "direct";
    $("#subs").checked = false;
  };
  action($("#transcode"), async () => {
    await call("media/transcode", {
      input: $("#local-path").value,
      preset: $("#local-preset").value,
      start: $("#local-start").value,
      end: $("#local-end").value,
    });
    await refresh();
  });
  action($("#download"), async () => {
    await call("media/download", {
      url: (await parse()).original,
      preset: $("#preset").value,
      subtitles: $("#subs").checked,
    });
    await refresh();
  });
  action($("#probe"), async () => {
    const { formats, subtitles, ...info } = await call("media/probe", {
      url: (await parse()).original,
    });
    show(
      fields({
        ...info,
        subtitles: Object.keys(subtitles || {}),
        formats: formats?.map((f) =>
          [f.format_id, f.ext, f.format_note, f.vcodec, f.acodec]
            .filter(Boolean)
            .join(" "),
        ),
      }),
    );
  });
  refresh();
  return {
    dispose() {
      clearTimeout(timer);
    },
  };
}
