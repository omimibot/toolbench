// Keep test vaults, preferences and downloads separate from the user's data.
const { spawn } = require("node:child_process");
const { once } = require("node:events");
const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");

module.exports = async function withServer(run) {
  const home = fs.mkdtempSync(path.join(os.tmpdir(), "toolbench-"));
  const server = spawn("target/debug/toolbench", ["--no-open"], {
    env: { ...process.env, HOME: home, XDG_CONFIG_HOME: home, AppData: home },
    stdio: ["ignore", "pipe", "inherit"],
  });
  try {
    const base = await new Promise((resolve, reject) => {
      server.once("error", reject);
      server.once("exit", () => reject(Error("Server exited before startup")));
      server.stdout.once("data", (data) => resolve(String(data).trim()));
    });
    await run(base);
  } finally {
    if (server.kill()) await once(server, "exit");
    fs.rmSync(home, { recursive: true, force: true });
  }
};
