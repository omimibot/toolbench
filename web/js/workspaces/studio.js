import { icon, fmt, snack } from "../core.js";
export function read(file, signal, text = false) {
  return new Promise((resolve, reject) => {
    signal.throwIfAborted();
    const reader = new FileReader();
    const abort = () => reader.abort();
    reader.onabort = () => reject(signal.reason);
    reader.onloadend = () => signal.removeEventListener("abort", abort);
    signal.addEventListener("abort", abort, { once: true });
    reader.onload = () =>
      resolve(
        text
          ? reader.result
          : reader.result.slice(reader.result.indexOf(",") + 1),
      );
    reader.onerror = () => reject(reader.error);
    if (text) reader.readAsText(file);
    else reader.readAsDataURL(file);
  });
}
const select = (name, label, items) =>
  `<label>${label}<select name="${name}">${items
    .split(" ")
    .map((x) => `<option value="${x}">${x.toUpperCase()}</option>`)
    .join("")}</select></label>`;
const number = (name, label, min, max, value = "") =>
  `<label>${label}<input type="number" name="${name}" min="${min}" max="${max}" value="${value}"></label>`;
const check = (name, label, on = false) =>
  `<label class="row"><input name="${name}" type="checkbox" ${on ? "checked" : ""}>${label}</label>`;
const range = (name, label, min, max) =>
  `<label>${label}<span aria-hidden="true"></span><input type="range" name="${name}" min="${min}" max="${max}" value="100"></label>`;
function download(href, name) {
  const link = document.createElement("a");
  link.href = href;
  link.download = name;
  link.click();
  snack("Export started · " + link.download);
}
export function mount(root, { tool, api, signal }) {
  const gif = tool.id === "gif",
    batchMode = gif || tool.id === "pdf",
    limit = gif ? 30 : 50,
    pin = tool.id === "pin";
  const $ = (s) => root.querySelector(s);
  const quality = number("quality", "JPEG quality", 1, 100, 90);
  const rotation = select("rotate", "Rotate clockwise", "0 90 180 270");
  root.innerHTML = `<section class="studio">
 <article><h2>${tool.label}</h2>
 <div class="drop"><label class="file tonal">${icon("upload")}${batchMode ? "Add images" : "Choose image"}<input type="file" accept="image/png,image/jpeg,image/gif,image/bmp" ${batchMode ? "multiple" : ""}></label>
 <p>Drop ${batchMode ? `up to ${limit} images` : "an image"} here${pin ? " or paste with Ctrl + V" : ""}</p>
 <small>PNG · JPEG · GIF · BMP &nbsp; / &nbsp; 16 MiB each</small></div>
 <div class="preview"></div></article>
 <article><h2>${pin ? "Floating window" : gif ? "Animation settings" : batchMode ? "Page layout" : "Export settings"}</h2>
 <form><div class="options">${
   gif
     ? number("delay_ms", "Frame delay (ms)", 20, 5000, 250) +
       number("loop_count", "Repeats · 0 for infinite", 0, 65535, 0) +
       number("max_width", "Maximum width (px)", 1, 1280, 640) +
       number("max_height", "Maximum height (px)", 1, 1280, 640)
     : batchMode
       ? select("page_size", "Page size", "fit a4 letter") +
         select("orientation", "Orientation", "auto portrait landscape") +
         number("margin_pt", "Margin (pt)", 0, 72, 0) +
         select("fit_mode", "Fit", "contain fill") +
         quality +
         check("strip_metadata", "Strip metadata", true)
       : pin
         ? range("zoom", "Zoom", 25, 300) +
           range("opacity", "Opacity", 20, 100) +
           rotation
         : select("format", "Format", "png jpeg gif bmp") +
           '<label>Watermark text<input name="watermark_text" maxlength="128" placeholder="Optional · printable ASCII"></label>' +
           select(
             "watermark_pos",
             "Watermark position",
             "bottom-right center tiled",
           ) +
           number("watermark_opacity", "Watermark opacity (%)", 10, 100, 60) +
           quality +
           number("crop_x", "Crop left (px)", 0, 8191) +
           number("crop_y", "Crop top (px)", 0, 8191) +
           number("crop_w", "Crop width (px)", 1, 8192) +
           number("crop_h", "Crop height (px)", 1, 8192) +
           number("width", "Width (px)", 1, 8192) +
           number("height", "Height (px)", 1, 8192) +
           rotation +
           check("preserve_aspect", "Keep aspect ratio", true) +
           check("flip_horizontal", "Flip horizontally") +
           check("flip_vertical", "Flip vertically") +
           check("grayscale", "Grayscale")
 }</div>
 <p>${pin ? "Drag a native pin to move it. Scroll to zoom, use + or − for opacity and press Esc to close." : gif ? "Add 2–30 frames in order. Delays round to 10 ms." : batchMode ? "Fit sizes each page to its image. JPEG orientation is automatic. Fill crops to the margins." : "Crop from the top left before resizing. Set both crop dimensions or leave them blank. Re-encoding removes metadata."}</p>
 <div class="row">${pin ? '<button class="tonal" type="button" id="pip">Browser Picture-in-Picture</button>' : ""}
 <button class="primary" type="submit" disabled>${pin ? "Native OS Always-on-Top" : gif ? "Download GIF" : batchMode ? "Download PDF" : "Convert & download"}</button></div>
 <p role="status"></p></form><div class="result"></div></article></section>`;
  const preview = $(".preview"),
    form = $("form"),
    submit = $("[type=submit]"),
    status = $("[role=status]"),
    result = $(".result");
  let items = [],
    native = false,
    busy = false,
    pip,
    canvas;
  const value = (k) => Number(form.elements[k].value);
  function paint() {
    if (!pin) return;
    for (const input of form.querySelectorAll("[type=range]"))
      input.previousElementSibling.textContent = input.value + "%";
    if (!items.length) return;
    const img = items[0].img;
    for (const c of [
      canvas,
      pip && !pip.closed ? pip.document.querySelector("canvas") : null,
    ]) {
      if (!c) continue;
      const ctx = c.getContext("2d");
      c.width = 900;
      c.height = 550;
      ctx.translate(450, 275);
      const turn = value("rotate");
      ctx.rotate((turn * Math.PI) / 180);
      const scale =
        (Math.min(
          (turn % 180 ? 550 : 900) / img.width,
          (turn % 180 ? 900 : 550) / img.height,
        ) *
          value("zoom")) /
        100;
      ctx.scale(scale, scale);
      ctx.globalAlpha = value("opacity") / 100;
      ctx.drawImage(img, -img.width / 2, -img.height / 2);
    }
  }
  function render(keepResult = false) {
    preview.replaceChildren();
    if (!keepResult) result.replaceChildren();
    submit.disabled = busy || items.length < (gif ? 2 : 1) || (pin && !native);
    if (pin) {
      $("#pip").disabled = !items.length;
      if (items.length) {
        canvas = document.createElement("canvas");
        preview.append(canvas);
      }
      paint();
      return;
    }
    items.forEach(({ img, file }, i) => {
      const line = document.createElement("div"),
        name = document.createElement("span");
      line.className = batchMode ? "page row" : "single";
      name.textContent = `${file.name} · ${img.naturalWidth} × ${img.naturalHeight} · ${fmt(file.size)}`;
      line.append(img, name);
      if (batchMode)
        for (const [label, d] of [
          ["Move up", -1],
          ["Move down", 1],
          ["Remove", 0],
        ]) {
          const b = document.createElement("button");
          b.textContent = label;
          b.disabled = busy || !items[i + d];
          b.onclick = () => {
            const [item] = items.splice(i, 1);
            if (d) items.splice(i + d, 0, item);
            else URL.revokeObjectURL(item.img.src);
            render();
          };
          line.append(b);
        }
      preview.append(line);
    });
  }
  async function add(files) {
    if (busy || !files.length) return;
    busy = true;
    render();
    try {
      const batch = Array.from(files).slice(0, batchMode ? limit + 1 : 1);
      if (
        batchMode &&
        (batch.length + items.length > limit ||
          [...items.map((i) => i.file), ...batch].reduce(
            (n, f) => n + f.size,
            0,
          ) >
            64 * 1024 * 1024)
      )
        throw Error(`Choose up to ${limit} images totaling 64 MiB`);
      for (const file of batch) {
        if (file.size > 16 * 1024 * 1024) throw Error("Image exceeds 16 MiB");
        const img = new Image();
        img.alt = file.name;
        img.src = URL.createObjectURL(file);
        try {
          await img.decode();
        } catch {
          URL.revokeObjectURL(img.src);
          throw Error("Unable to preview image");
        }
        if (
          img.naturalWidth > 8192 ||
          img.naturalHeight > 8192 ||
          img.naturalWidth * img.naturalHeight > 25000000
        ) {
          URL.revokeObjectURL(img.src);
          throw Error("Maximum 8192 px per side and 25 million pixels");
        }
        if (signal.aborted) {
          URL.revokeObjectURL(img.src);
          return;
        }
        if (!batchMode && items.length)
          URL.revokeObjectURL(items.pop().img.src);
        items.push({ file, img });
      }
    } catch (e) {
      if (!signal.aborted) snack(e.message);
    } finally {
      busy = false;
      render();
    }
  }
  const picker = $("[type=file]");
  picker.onchange = () => {
    add(picker.files);
    picker.value = "";
  };
  root.ondragover = (e) => e.preventDefault();
  root.ondrop = (e) => {
    e.preventDefault();
    add(e.dataTransfer.files);
  };
  if (pin) {
    document.addEventListener("paste", (e) => add(e.clipboardData.files), {
      signal,
    });
    form.oninput = paint;
    api("pin/capabilities")
      .then((s) => {
        native = s.native;
        status.textContent = s.message;
        render();
      })
      .catch((e) => (status.textContent = e.message));
    $("#pip").onclick = async () => {
      try {
        if (!window.documentPictureInPicture)
          throw Error(
            "Picture-in-Picture unavailable. Use native pin or the Studio preview.",
          );
        pip = await window.documentPictureInPicture.requestWindow({
          width: 450,
          height: 275,
        });
        const doc = pip.document;
        doc.head.append(
          document.querySelector("link[rel=stylesheet]").cloneNode(),
        );
        doc.body.className = "pin-window";
        doc.body.append(doc.createElement("canvas"));
        paint();
      } catch (e) {
        if (!signal.aborted) snack(e.message);
      }
    };
  }
  render();
  form.onsubmit = async (e) => {
    e.preventDefault();
    if (busy || !items.length) return;
    busy = true;
    render();
    status.textContent = "Processing…";
    try {
      const data = Object.fromEntries(new FormData(form));
      for (const el of form.elements) {
        if (el.type === "checkbox") data[el.name] = el.checked;
        if (["number", "range"].includes(el.type) || el.name === "rotate")
          data[el.name] = Number(el.value);
      }
      if (gif) {
        data.frames = await Promise.all(items.map((i) => read(i.file, signal)));
        const r = await api("convert/gif", data);
        download(r.data_url, "animation.gif");
        status.textContent = "GIF ready · " + items.length + " frames";
        const preview = new Image();
        preview.alt = "Animated GIF preview";
        preview.src = r.data_url;
        preview.className = "gif-preview";
        result.append(preview);
      } else if (batchMode) {
        data.images = await Promise.all(items.map((i) => read(i.file, signal)));
        const url = URL.createObjectURL(await api("convert/pdf", data));
        download(url, "studio.pdf");
        setTimeout(() => URL.revokeObjectURL(url), 60000);
        status.textContent = "PDF ready";
      } else {
        data.image = await read(items[0].file, signal);
        if (pin) {
          await api("pin/native", data);
          status.textContent = "Native pin started";
        } else {
          const r = await api("convert/image", data);
          download(r.data_url, "studio." + data.format);
          status.textContent = `${r.width} × ${r.height} · ${r.byte_delta >= 0 ? "+" : ""}${r.byte_delta} bytes`;
          const copy = document.createElement("button");
          copy.className = "tonal";
          copy.textContent = "Copy data URI";
          copy.onclick = async () => {
            try {
              await navigator.clipboard.writeText(r.data_url);
              snack("Data URI copied");
            } catch {
              snack("Clipboard unavailable");
            }
          };
          result.append(copy);
        }
      }
    } catch (e) {
      if (!signal.aborted) {
        status.textContent = e.message;
        snack(e.message);
      }
    } finally {
      busy = false;
      if (batchMode) render(true);
      submit.disabled = items.length < (gif ? 2 : 1) || (pin && !native);
    }
  };
  return {
    dispose() {
      pip?.close();
      items.forEach((i) => URL.revokeObjectURL(i.img.src));
    },
  };
}
