// With Playwright and Chromium installed, run against a fresh server using
// node tests/workspaces.cjs http://127.0.0.1:PORT
const { chromium } = require("playwright");
async function run(url) {
  if (!/^http:\/\/127\.0\.0\.1:\d+\/?$/.test(url))
    throw Error("Pass the loopback URL of a fresh Toolbench server");
  const b = await chromium.launch({
    executablePath: process.env.CHROMIUM_PATH,
  });
  try {
    for (const width of [1366, 390]) {
      const p = await b.newPage({
        viewport: { width, height: width === 390 ? 844 : 900 },
      });
      p.setDefaultTimeout(5000);
      const errors = [];
      await p.addInitScript(() =>
        document.addEventListener("securitypolicyviolation", (e) =>
          console.error(e.violatedDirective),
        ),
      );
      p.on("console", (m) => {
        if (["error", "warning"].includes(m.type())) errors.push(m.text());
      });
      p.on("pageerror", (e) => errors.push(e.stack));
      await p.goto(url);
      await p.waitForSelector("#view article");
      const ws = await p.evaluate(
        async () => (await import("/js/registry.js")).workspaces,
      );
      let count = 0;
      for (const w of ws) {
        for (const t of w.tools.length ? w.tools : [{ id: "" }]) {
          const route = "#/" + w.id + "/" + t.id;
          await p.evaluate(
            (route) =>
              new Promise((r) => {
                addEventListener(
                  "hashchange",
                  () => requestAnimationFrame(() => r()),
                  { once: true },
                );
                location.hash = route;
              }),
            route,
          );
          await p.waitForSelector("#view > :not(progress)", {
            state: "attached",
          });
          const click = (s) => p.locator(s).click();
          const submit = () => click("#view form button.primary");
          switch (t.id || w.id) {
            case "overview":
              await click("#refresh");
              await p.waitForSelector("#view article");
              await p.keyboard.press("Control+k");
              await p.waitForSelector("#palette[open] input:focus");
              await p.keyboard.press("Escape");
              break;
            case "memory":
              await click("#mem-live");
              await p.waitForSelector('#mem-live[aria-pressed="false"]');
              break;
            case "vault":
              await p.waitForSelector("#gate");
              await p.locator("#gate input").first().fill("dummy");
              break;
            case "clean":
              await p.fill("#shared", "https://example.org/?utm_source=test");
              await click("#parse");
              await p.waitForSelector("#copy");
              break;
            case "csv-explore":
              await p.setInputFiles("#view input[type=file]", {
                name: "example.csv",
                mimeType: "text/csv",
                buffer: Buffer.from("Name,Score\nAda,42"),
              });
              await p.waitForFunction(() =>
                document.querySelector("#view textarea").value.includes("Ada"),
              );
              await submit();
              await p.waitForSelector("#view td:text('Ada')");
              break;
            case "entities":
              await p.fill("#view textarea", "example@example.org");
              await submit();
              await p.waitForSelector("#result :text('example@example.org')");
              break;
          }
          if (w.id === "share") {
            await p.waitForSelector("#iface option", { state: "attached" });
            await click("#allow");
            await p.waitForSelector("#receive");
            await click("#allow");
            await p.fill("#path", "/test/path");
            await click("#add");
            await p.waitForSelector("#manifest td:text('path')");
          }

          const issues = await p.evaluate(() => ({
            overflow: document.documentElement.scrollWidth > innerWidth,
            inline: document.querySelectorAll("[style],script:not([src])")
              .length,
            unlabeled: [
              ...document.querySelectorAll("input,textarea,select,button"),
            ]
              .filter(
                (e) =>
                  e.getClientRects().length &&
                  !e.labels?.length &&
                  !e.textContent.trim() &&
                  !e.hasAttribute("aria-label") &&
                  !e.hasAttribute("aria-labelledby") &&
                  !e.title,
              )
              .map((e) => e.outerHTML.slice(0, 80)),
          }));
          if (issues.overflow || issues.inline || issues.unlabeled.length)
            errors.push({ route, issues });
          count++;
        }
      }
      console.log(width, count, errors);
      if (errors.length) process.exitCode = 1;
      await p.close();
    }
  } finally {
    await b.close();
  }
}
if (process.argv[2]) run(process.argv[2]);
else require("./server.cjs")(run);
