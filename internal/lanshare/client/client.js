const $ = (s) => document.querySelector(s),
  statusLine = $("[role=status]");
let token;
async function run(button, fn) {
  button.disabled = true;
  statusLine.textContent = "";
  try {
    await fn();
  } catch (e) {
    statusLine.textContent = e.message;
  } finally {
    button.disabled = false;
  }
}
async function refresh() {
  const r = await fetch("/files", { headers: { "X-Share-Token": token } });
  if (!r.ok) throw Error("Session unavailable. Reload to pair again.");
  const data = await r.json();
  $("section").hidden = false;
  $("#pair").hidden = true;
  $("#send").hidden = !data.allow_upload;
  $("span").textContent = "Choose a file up to " + data.max_upload_mb + " MiB";
  $("#files").textContent = data.files?.length ? "" : "No files yet.";
  for (const f of data.files || []) {
    const a = document.createElement("a");
    a.href = "/files/" + f.ID;
    a.download = f.Name + (f.Folder ? ".zip" : "");
    a.textContent = a.download + " · " + f.Bytes.toLocaleString() + " bytes";
    $("#files").append(a);
  }
}
$("#pair").onsubmit = (e) => {
  e.preventDefault();
  run(e.submitter, async () => {
    const r = await fetch("/pair", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ pin: $("#pair input").value }),
    });
    if (!r.ok)
      throw Error(
        r.status === 429
          ? "Too many attempts. Ask the host to rotate the PIN."
          : r.status === 410
            ? "PIN expired. Ask for a new PIN."
            : "Incorrect PIN.",
      );
    token = (await r.json()).token;
    await refresh();
  });
};
$("#refresh").onclick = (e) => run(e.target, refresh);
$("#send").onsubmit = (e) => {
  e.preventDefault();
  run(e.submitter, async () => {
    const file = $("#send input").files[0];
    const r = await fetch("/upload", {
      method: "POST",
      headers: {
        "X-Share-Token": token,
        "X-File-Name": encodeURIComponent(file.name),
      },
      body: file,
    });
    if (!r.ok)
      throw Error(
        r.status === 413 ? "File exceeds the inbox limit." : "Upload rejected.",
      );
    statusLine.textContent = "Upload complete";
    $("#send").reset();
  });
};
