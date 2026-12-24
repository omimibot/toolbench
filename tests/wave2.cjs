// Run with Playwright installed. Always isolate the server's vault and downloads.
const { chromium } = require("playwright");
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const assert = require("node:assert/strict");
const home = fs.mkdtempSync(require("node:os").tmpdir() + "/toolbench-");
const server = spawn(
  process.argv[2] || "target/debug/toolbench",
  ["--no-open"],
  {
    env: { ...process.env, HOME: home, XDG_CONFIG_HOME: home, AppData: home },
    stdio: ["ignore", "pipe", "inherit"],
  },
);
(async () => {
  const base = String((await once(server.stdout, "data"))[0]).trim();
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH,
  });
  try {
    const page = await browser.newPage();
    page.setDefaultTimeout(15000);
    const errors = [];
    page.on("console", (m) => {
      if (["error", "warning"].includes(m.type())) errors.push(m.text());
    });
    page.on("pageerror", (e) => errors.push(e.message));
    page.on("response", (r) => {
      if (r.status() >= 400) errors.push([r.url(), r.status()]);
    });
    await page.addInitScript(() =>
      document.addEventListener("securitypolicyviolation", (e) =>
        console.error(e.violatedDirective),
      ),
    );
    const click = (s) => page.locator(s).first().click();
    const tab = (name) =>
      page.locator(".tabs").getByText(name, { exact: true }).click();
    const fill = (s, value) => page.fill(s, value);
    const password = "wave2-test";
    await page.goto(base + "/#/vault/");
    await fill("#gate [name=password]", password);
    await fill("#gate [name=confirm]", password);
    await click("#gate button");
    for (const kind of ["totp", "steam", "hotp"]) {
      await tab("Add / Import");
      await page.selectOption("#manual [name=kind]", kind);
      await fill("#manual [name=name]", kind + " demo");
      await fill(
        "#manual [name=secret]",
        kind === "steam"
          ? "MTIzNDU2Nzg5MDEyMzQ1Njc4OTA="
          : "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ",
      );
      await click("#manual button");
      await page.getByText(kind + " demo", { exact: true }).waitFor();
    }
    await click(".next");
    await page.getByText("755224", { exact: true }).waitFor();
    await tab("Add / Import");
    await fill(
      "#import textarea",
      "otpauth-migration://offline?data=ChAKBDEyMzQSBkdvb2dsZTAC",
    );
    await click("#import button");
    await click("#preview button");
    await page.getByText("Google", { exact: true }).waitFor();
    await click(".qr");
    await page.waitForFunction(
      () => document.querySelector("dialog img")?.naturalWidth > 0,
    );
    await click("dialog[open] .primary");
    await tab("Notes");
    await fill("#note [name=title]", "Sample note");
    await fill("#note [name=body]", "secret note text");
    await click("#note .primary");
    await page.waitForSelector(".note-list button");
    await tab("Backup & Security");
    const download = page.waitForEvent("download");
    await click("#export");
    const backup = fs.readFileSync(await (await download).path(), "utf8");
    assert.equal(JSON.parse(backup).iterations, 600000);
    assert(!backup.includes("secret note text"));
    await click("#lock");
    await fill("#gate [name=password]", password);
    await click("#gate button");
    await page.getByText("Google", { exact: true }).waitFor();
    assert.equal(await page.locator(".qr").count(), 4);
    await tab("Notes");
    await click(".note-list button");
    assert.equal(await page.inputValue("#note textarea"), "secret note text");
    await page.goto(base + "/#/links/clean");
    await page.context().grantPermissions(["clipboard-read", "clipboard-write"]);
    await fill("#shared", "https://example.org/?utm_source=abc\nep123");
    await click("#batch");
    assert.equal(
      await page.inputValue("#result textarea"),
      "https://example.org/\nhttps://www.bilibili.com/bangumi/play/ep123",
    );
    await click("#copy-all");
    assert.equal(
      await page.evaluate(() => navigator.clipboard.readText()),
      await page.inputValue("#result textarea"),
    );
    await fill(
      "#shared",
      "【视频】https://www.bilibili.com/video/BV17x411w7KC?spm_id_from=abc&utm_x=1&p=2。",
    );
    await click("#parse");
    assert.equal(
      await page.inputValue("#result input"),
      "https://www.bilibili.com/video/BV17x411w7KC?p=2",
    );
    assert.match(await page.innerText("#result"), /av170001/);
    await click("#copy-canonical");
    assert.equal(
      await page.evaluate(() => navigator.clipboard.readText()),
      "https://www.bilibili.com/video/BV17x411w7KC?p=2",
    );
    await click("#next");
    await click("#qr");
    await page.waitForFunction(
      () => document.querySelector(".link-qr")?.naturalWidth > 0,
    );
    await page.goto(base + "/#/links/media");
    await page.waitForSelector("#status dl");
    assert.equal(await page.locator("#local-preset option").count(), 6);
    await page.selectOption("#local-preset", "video-720p");
    await fill("#local-start", "00:00:01");
    await fill("#local-end", "3");
    if (process.env.TEST_FFMPEG) {
      const path = home + "/tone.wav";
      require("node:child_process").execFileSync("ffmpeg", [
        "-loglevel",
        "error",
        "-f",
        "lavfi",
        "-i",
        "sine=duration=4",
        path,
      ]);
      await page.selectOption("#local-preset", "audio-wav");
      await fill("#local-path", path);
      await click("#transcode");
      await page.locator(".link-job").filter({ hasText: "done" }).waitFor();
      const files = fs
        .readdirSync(home + "/Downloads/Toolbench")
        .filter((n) => n.endsWith(".wav"));
      assert.equal(files.length, 1);
      const size = fs.statSync(home + "/Downloads/Toolbench/" + files[0]).size;
      assert(size >= 176400 && size < 177000);
    }
    assert.deepEqual(errors, []);
    console.log("Vault and Links passed. No console, HTTP or CSP errors.");
  } finally {
    await browser.close();
  }
})()
  .catch((e) => {
    console.error(e);
    process.exitCode = 1;
  })
  .finally(async () => {
    server.kill();
    if (server.exitCode === null && server.signalCode === null)
      await once(server, "exit");
    fs.rmSync(home, { recursive: true, force: true });
  });
