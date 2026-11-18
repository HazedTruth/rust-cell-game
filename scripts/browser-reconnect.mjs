import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright";

const root = new URL("..", import.meta.url).pathname;
const serverBinary = `${root}target/debug/server`;
const gatewayBinary = `${root}target/debug/gateway`;
const dist = `${root}dist`;
const backendUrl = "http://127.0.0.1:3301";
const gatewayUrl = "http://127.0.0.1:3300";
const staticUrl = "http://127.0.0.1:8310";
const children = [];
let gateway;
let browser;

function start(command, args, name, env = {}) {
  const child = spawn(command, args, {
    stdio: ["ignore", "pipe", "pipe"],
    env: { ...process.env, ...env },
  });
  children.push(child);
  child.stdout.on("data", (data) => process.stdout.write(`[${name}] ${data}`));
  child.stderr.on("data", (data) => process.stderr.write(`[${name}] ${data}`));
  return child;
}

function startGateway() {
  return start(
    gatewayBinary,
    [],
    "gateway",
    {
      CELLGAME_GATEWAY_BIND: "127.0.0.1:3300",
      CELLGAME_BACKENDS: "ws://127.0.0.1:3301/ws",
    },
  );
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

async function waitForState(page, states, timeoutMs) {
  await page.waitForFunction(
    (wanted) => wanted.includes(window.__cellgame?.state),
    states,
    { timeout: timeoutMs },
  );
}

async function stop() {
  if (browser) await browser.close().catch(() => {});
  for (const child of children) child.kill("SIGTERM");
  await delay(200);
}

try {
  for (const binary of [serverBinary, gatewayBinary]) {
    if (!existsSync(binary)) throw new Error(`missing ${binary}; run cargo build -p server`);
  }
  if (!existsSync(`${dist}/index.html`)) throw new Error(`missing ${dist}; run cargo xtask wasm-build`);

  start(serverBinary, [], "backend", { CELLGAME_BIND: "127.0.0.1:3301" });
  gateway = startGateway();
  start("python3", ["-m", "http.server", "8310", "-d", dist], "http");
  await waitFor(`${backendUrl}/health`);
  await waitFor(`${gatewayUrl}/health`);
  await waitFor(`${staticUrl}/`);

  browser = await chromium.launch({
    headless: true,
    args: ["--enable-unsafe-swiftshader", "--use-angle=swiftshader"],
  });
  const context = await browser.newContext({ viewport: { width: 1280, height: 720 } });
  const page = await context.newPage();
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  await page.goto(`${staticUrl}/?server=ws://127.0.0.1:3300/ws`, {
    waitUntil: "load",
    timeout: 120000,
  });
  await waitForState(page, ["MainMenu"], 120000);
  await page.keyboard.press("Enter");
  await waitForState(page, ["Playing"], 30000);
  await page.waitForFunction(() => window.__cellgame?.cells >= 1, null, { timeout: 30000 });

  gateway.kill("SIGTERM");
  await waitForState(page, ["Reconnecting", "Connecting"], 15000);
  gateway = startGateway();
  await waitFor(`${gatewayUrl}/health`);
  await waitForState(page, ["Playing"], 30000);
  await page.waitForFunction(() => window.__cellgame?.cells >= 1, null, { timeout: 30000 });

  if (errors.length > 0) throw new Error(`browser errors: ${errors.join(" | ")}`);
  await page.screenshot({ path: `${root}docs/reports/phase7-reconnect.png` });
  console.log(JSON.stringify({ reconnect: "ok", cells: await page.evaluate(() => window.__cellgame.cells) }, null, 2));
} finally {
  await stop();
}
