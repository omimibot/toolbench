// Run after cargo build with Playwright and Chromium installed.
const assert = require("node:assert/strict");
const { chromium } = require("playwright");
const withServer = require("./server.cjs");

// Resolve CSS colors (including color-mix) in the same browser as the UI.
async function contrast(page) {
  const audit = await page.evaluate(() => {
    const root = document.documentElement;
    const original = root.dataset.seed;
    const ctx = document
      .createElement("canvas")
      .getContext("2d", { willReadFrequently: true });
    const style = getComputedStyle(root);
    function luminance(role) {
      ctx.fillStyle = style.getPropertyValue("--" + role).trim();
      ctx.fillRect(0, 0, 1, 1);
      const [r, g, b] = Array.from(ctx.getImageData(0, 0, 1, 1).data, (n) => {
        const v = n / 255;
        return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r + 0.7152 * g + 0.0722 * b;
    }
    const checks = [];
    for (const seed of ["Blue", "Teal", "Green", "Violet"]) {
      root.dataset.seed = seed;
      for (const [fg, bg] of [
        ["on-surface", "surface"],
        ["muted", "surface-container"],
        ["muted", "surface-container-lowest"],
        ["primary", "surface"],
        ["primary", "accent"],
        ["on-primary", "primary"],
        ["on-primary-container", "primary-container"],
        ["on-secondary-container", "secondary-container"],
        ["tertiary", "tertiary-container"],
        ["on-error-container", "error-container"],
      ]) {
        const a = luminance(fg),
          b = luminance(bg);
        checks.push({
          seed,
          fg,
          bg,
          ratio: (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05),
        });
      }
    }
    root.dataset.seed = original;
    return checks;
  });
  assert.deepEqual(
    audit.filter((c) => c.ratio < 4.5),
    [],
  );
  console.log(
    audit.length,
    "contrast checks, minimum",
    Math.min(...audit.map((c) => c.ratio)).toFixed(2),
  );
}

async function exercise(browser, base, width) {
  const page = await browser.newPage({
    viewport: { width, height: width === 390 ? 844 : 900 },
    reducedMotion: width === 390 ? "reduce" : "no-preference",
    permissions: ["clipboard-read", "clipboard-write"],
  });
  page.setDefaultTimeout(8000);
  const errors = [];
  page.on("console", (m) => {
    if (["error", "warning"].includes(m.type())) errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(e.stack));
  page.on("requestfailed", (r) => errors.push([r.url(), r.failure()]));
  page.on("response", (r) => {
    if (r.status() >= 400) errors.push([r.url(), r.status()]);
  });
  page.on("request", (r) => {
    if (
      /^https?:/.test(r.url()) &&
      new URL(r.url()).origin !== new URL(base).origin
    )
      errors.push("External request " + r.url());
  });
  await page.addInitScript(() => {
    document.addEventListener("securitypolicyviolation", (e) =>
      console.error(e.violatedDirective),
    );
    window.shifts = [];
    new PerformanceObserver((entries) => {
      for (const e of entries.getEntries())
        if (!e.hadRecentInput) window.shifts.push(e.value);
    }).observe({ type: "layout-shift", buffered: true });
  });
  const key = (k) => page.keyboard.press(k);
  const wait = (s) => page.locator(s).waitFor();
  const layout = async () => {
    assert.deepEqual(
      await page.evaluate(() =>
        [...document.querySelectorAll("html,body,main,dialog[open],#commands")]
          .filter((el) => el.scrollWidth > el.clientWidth)
          .map((el) => el.tagName + "#" + el.id),
      ),
      [],
    );
    assert.equal(
      await page.locator("[style],style,script:not([src])").count(),
      0,
    );
  };
  const snack = (msg) =>
    page
      .locator("aside[role=status][aria-live=polite]")
      .filter({ hasText: msg })
      .waitFor();
  const selected = page.locator("#commands [aria-selected=true]");
  const search = async (query, expected) => {
    await page.fill("#palette input", query);
    assert.equal(await selected.textContent(), expected);
  };
  const home = async () => {
    await wait("#vault-state:text('Set up vault')");
    await wait("#share-state:text('Offline')");
    await wait("#ram-bar[value]");
    await page.evaluate(
      () =>
        new Promise((resolve) =>
          requestAnimationFrame(() => requestAnimationFrame(() => resolve())),
        ),
    );
    assert.deepEqual(await page.evaluate(() => window.shifts), []);
    await layout();
  };
  await page.goto(base);
  await home();
  await contrast(page);
  await page.fill(".smart textarea", "preserve draft");
  const refreshed = page.waitForResponse((r) =>
    r.url().endsWith("/api/share/status"),
  );
  await page.click("#refresh");
  await refreshed;
  assert.equal(await page.inputValue(".smart textarea"), "preserve draft");
  // Exercise the repeat action without changing the machine's memory state.
  await page.route("**/api/memory/clean", (route) =>
    route.fulfill({
      json: { result: { reclaimed_bytes: 0, actions: ["preview"] } },
    }),
  );
  await page.click("#quick-clean");
  await snack("Cleanup complete");
  await wait("#quick-clean:enabled");
  await page.waitForLoadState("networkidle");
  await key("Control+k");
  await wait("#palette[open] input:focus");
  const count = await page.locator("#commands button").count();
  assert(count >= 84);
  await layout();
  for (const [query, label] of [
    ["2FA", "Vault"],
    ["验证码", "Vault"],
    ["LAN", "Share · LAN Share"],
    ["局域网", "Share · LAN Share"],
    ["QR", "Studio · QR Studio"],
    ["PDF", "Studio · Images to PDF"],
    ["JWT", "Studio · JWT Sign & Verify"],
    ["CTF", "Analyze · CTF forensics"],
    ["系统 内存", "System · Memory"],
    ["studio jsn", "Studio · JSON"],
  ])
    await search(query, label);
  await key("ArrowDown");
  assert.equal(await selected.getAttribute("id"), "command-1");
  await key("ArrowUp");
  assert.equal(await selected.getAttribute("id"), "command-0");
  await key("Enter");
  await wait("#view textarea[name=input]");
  assert.equal(new URL(page.url()).hash, "#/studio/json");
  await key("/");
  await wait("#palette[open]");
  assert.equal(await selected.textContent(), "Studio · JSONRecent");
  await key("Escape");
  await page.locator("#palette").waitFor({ state: "hidden" });
  await key("?");
  await wait("#keys[open]");
  await layout();
  await key("Escape");
  await page.click("#favorite");
  await snack("Pinned JSON");
  await page.click("#theme");
  await page.reload();
  await wait('html.dark #favorite[aria-pressed="true"]');
  await layout();
  await contrast(page);
  const field = page.locator("#view textarea[name=input]");
  await field.focus();
  await key("/");
  await key("?");
  assert.equal(await field.inputValue(), "/?");
  await field.fill('{"hello":42}');
  await key("Control+Enter");
  await snack("JSON complete");
  assert.deepEqual(JSON.parse(await page.textContent("#result pre")), {
    hello: 42,
  });
  await page.click('[title="Copy result"]');
  await snack("Copied to clipboard");
  assert.equal(
    await page.evaluate(() => navigator.clipboard.readText()),
    await page.textContent("#result pre"),
  );
  await layout();
  await page.locator("nav").getByText("Home").click();
  await wait("#share-state:text('Offline')");
  await wait(".shortcuts .row:last-child button:text-is('JSON')");
  await layout();
  await page.locator(".shortcuts .row:first-child button").click();
  await page.click("#favorite");
  await snack("Unpinned JSON");
  await page.click("#theme");
  await page.reload();
  await wait('html:not(.dark) #favorite[aria-pressed="false"]');
  await layout();
  await key("Meta+k");
  await search("http-client", "System · HTTP API Tester");
  await key("Enter");
  await page.fill("textarea[name=headers]", "{");
  await key("Control+Enter");
  await snack(/JSON|property name/i);
  await key("Control+k");
  await search("text-pdf", "Studio · Markdown / Text to PDF");
  await key("Enter");
  await page.fill("textarea[name=input]", "Test document");
  const download = page.waitForEvent("download");
  await key("Control+Enter");
  assert.equal((await download).suggestedFilename(), "document.pdf");
  await snack("Export started");
  await layout();
  await page.close();
  assert.deepEqual(errors, []);
  console.log(
    width,
    count,
    "commands, P4 passed with zero browser, request or CSP errors",
  );
}

withServer(async (base) => {
  const browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH,
  });
  try {
    for (const width of [1366, 390]) await exercise(browser, base, width);
  } finally {
    await browser.close();
  }
});
