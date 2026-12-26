const assert = require("node:assert/strict");
const { chromium } = require("playwright");
const withServer = require("./server.cjs");

async function exercise(browser, base, width) {
  const page = await browser.newPage({
    viewport: { width, height: width === 390 ? 844 : 900 },
    permissions: ["clipboard-read", "clipboard-write"],
  });
  page.setDefaultTimeout(6000);
  const errors = [];
  page.on("console", (m) => {
    if (["warning", "error"].includes(m.type())) errors.push(m.text());
  });
  page.on("pageerror", (e) => errors.push(e.stack));
  page.on("response", (r) => {
    if (r.status() >= 400) errors.push([r.url(), r.status()]);
  });
  page.on("requestfailed", (r) => errors.push([r.url(), r.failure()]));
  page.on("request", (r) => {
    if (
      /^https?:/.test(r.url()) &&
      new URL(r.url()).origin !== new URL(base).origin
    )
      errors.push(r.url());
  });
  await page.addInitScript(() =>
    document.addEventListener("securitypolicyviolation", (e) =>
      console.error(e.violatedDirective),
    ),
  );
  const text = (selector) => page.locator(selector).textContent();
  const click = (selector) => page.locator(selector).click();
  const key = (key) => page.keyboard.press(key);
  const layout = async () => {
    assert.deepEqual(
      await page.evaluate(() =>
        [
          ...document.querySelectorAll(
            "html,body,header,main,nav,dialog[open],#commands",
          ),
        ]
          .filter((el) => el.scrollWidth > el.clientWidth)
          .map((el) => el.id || el.tagName),
      ),
      [],
    );
    assert.equal(
      await page.locator("[style],style,script:not([src])").count(),
      0,
    );
  };
  await page.goto(base);
  await page.waitForSelector("#ram-bar[value]");
  assert.equal(await text("h1"), "Overview");
  await page.fill(".smart textarea", "https://example.org");
  await click("#language");
  assert.equal(await page.getAttribute("html", "lang"), "zh-CN");
  assert.equal(await text("h1"), "概览");
  assert.equal(await page.inputValue(".smart textarea"), "https://example.org");
  assert.equal(await text(".smart button"), "打开 清理与解析");
  assert.match(await text("#search"), /搜索命令/);
  assert.match(await text("nav"), /首页/);
  for (const label of [
    "收藏夹",
    "智能粘贴",
    "本机信息",
    "内存",
    "磁盘使用情况",
    "立即清理",
    "监听端口",
    "配套工具",
    "系统详情",
    "设置保险库",
  ])
    assert.ok((await text("main")).includes(label), label);
  await layout();
  await click("#theme");
  await layout();
  await click("#seed");
  assert.match(await text("#colors"), /主题色/);
  await key("Escape");
  if (width === 390) {
    await page.getByRole("button", { name: "更多" }).click();
    assert.match(await text("#drawer"), /分析/);
    await layout();
    await key("Escape");
  }
  await key("Control+k");
  assert.equal(
    await page.getAttribute("#palette input", "placeholder"),
    "搜索工具和命令",
  );
  await page.fill("#palette input", "不存在的工具");
  assert.equal(await text("#matches"), "未找到匹配的工具");
  await page.fill("#palette input", "jwt");
  assert.equal(
    await text("#commands [aria-selected=true]"),
    "工作室 · JWT 签名与验签",
  );
  await layout();
  await key("Escape");
  await key("?");
  await page.waitForSelector("#keys[open]");
  assert.equal(await text("#keys-title"), "键盘快捷键");
  assert.match(await text("#keys"), /快速搜索/);
  await layout();
  await key("Escape");
  await page.reload();
  await page.waitForSelector("#ram-bar[value]");
  assert.equal(await text("h1"), "概览");
  assert.equal(await page.evaluate(() => localStorage.language), "zh");
  await key("Control+k");
  await page.fill("#palette input", "jwt");
  await key("Enter");
  await click("#favorite");
  assert.match(await text("aside"), /已固定/);
  const token = "eyJhbGciOiJub25lIn0.eyJleHAiOjF9.";
  await page.fill("[name=input]", token);
  await key("Control+Enter");
  await page.locator(".error").filter({ hasText: "alg: none" }).waitFor();
  await click('[title="Copy result"]');
  await page.locator("aside").filter({ hasText: "已复制" }).waitFor();
  await layout();
  await click("#language");
  assert.equal(await page.inputValue("[name=input]"), token);
  assert.equal(await page.getAttribute("html", "lang"), "en");
  assert.equal(await text("h1"), "Studio");
  await click("nav button:first-child");
  await page.waitForSelector("#ram-bar[value]");
  assert.equal(await text("h1"), "Overview");
  assert.match(await text("main"), /Smart Paste/);
  assert.match(await text("#search"), /Search commands/);
  await layout();
  await page.close();
  assert.deepEqual(errors, []);
  console.log(
    width,
    "P8 bilingual UI passed with zero overflow, browser, HTTP or CSP errors",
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
