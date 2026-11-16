import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright";

const root = new URL("..", import.meta.url).pathname;
const serverBinary = `${root}target/debug/server`;
const dist = `${root}dist`;
const serverUrl = "http://127.0.0.1:3000";
const staticUrl = "http://127.0.0.1:8000";
const children = [];
let browser;

function start(command, args, name) {
  const child = spawn(command, args, { stdio: ["ignore", "pipe", "pipe"] });
  children.push(child);
  child.stdout.on("data", (data) => process.stdout.write(`[${name}] ${data}`));
  child.stderr.on("data", (data) => process.stderr.write(`[${name}] ${data}`));
  return child;
}

async function waitFor(url, timeoutMs = 15000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const response = await fetch(url);
      if (response.ok) return;
    } catch {}
    await delay(100);
  }
  throw new Error(`timed out waiting for ${url}`);
}

async function stop() {
  if (browser) await browser.close().catch(() => {});
  for (const child of children) child.kill("SIGTERM");
  await delay(200);
}

async function joinPage(context, label) {
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("console", (message) => {
    if (message.type() === "error") errors.push(message.text());
  });
  const started = Date.now();
  await page.goto(`${staticUrl}/?server=ws://127.0.0.1:3000/ws`, {
    waitUntil: "load",
    timeout: 120000,
  });
  await page.waitForFunction(
    () => window.__cellgame?.state === "MainMenu",
    null,
    { timeout: 120000 },
  );
  const readyMs = Date.now() - started;
  await page.keyboard.press("Enter");
  await page.waitForFunction(
    () => window.__cellgame?.state === "Playing",
    null,
    { timeout: 30000 },
  );
  return { page, errors, readyMs, label };
}

try {
  if (!existsSync(serverBinary)) throw new Error(`missing ${serverBinary}; run cargo build -p server`);
  if (!existsSync(`${dist}/index.html`)) throw new Error(`missing ${dist}; run cargo xtask wasm-build`);

  start(serverBinary, [], "server");
  start("python3", ["-m", "http.server", "8000", "-d", dist], "http");
  await waitFor(`${serverUrl}/health`);
  await waitFor(`${staticUrl}/`);

  browser = await chromium.launch({
    headless: true,
    args: ["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
  });
  const context = await browser.newContext({ viewport: { width: 1280, height: 720 } });
  const first = await joinPage(context, "first");
  await first.page.waitForFunction(() => window.__cellgame?.cells >= 1);
  const second = await joinPage(context, "second");
  await second.page.waitForFunction(() => window.__cellgame?.cells >= 2);
  await first.page.waitForFunction(() => window.__cellgame?.cells >= 2);

  const before = await first.page.evaluate(() => ({
    x: window.__cellgame.x,
    y: window.__cellgame.y,
  }));
  await first.page.keyboard.down("KeyD");
  await delay(800);
  await first.page.keyboard.up("KeyD");
  await delay(250);
  const after = await first.page.evaluate(() => ({
    x: window.__cellgame.x,
    y: window.__cellgame.y,
  }));
  const moved = Math.hypot(after.x - before.x, after.y - before.y) > 1.0;
  if (!moved) throw new Error(`local cell did not move: ${JSON.stringify({ before, after })}`);

  const errors = [...first.errors, ...second.errors];
  if (errors.length > 0) throw new Error(`browser errors: ${errors.join(" | ")}`);

  await first.page.screenshot({ path: `${root}docs/reports/phase3-browser.png` });
  console.log(JSON.stringify({
    startup_ms: first.readyMs,
    second_startup_ms: second.readyMs,
    cells_seen: 2,
    moved,
    before,
    after,
  }, null, 2));
} finally {
  await stop();
}
