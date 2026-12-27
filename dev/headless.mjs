// A browser nobody sees, for trying live mode out without a desktop: it opens a page, and takes pictures, clicks and keys over stdin and stdout.
// Used by the ignored test `live::bench`. The clicks only exist inside that browser.
//   node dev/headless.mjs GHOSTHAND GAME SEED LEVEL      then one JSON object a line: {"shot":FILE}  {"act":["click 1 2"]}  {"over":true}
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { writeFile } from "node:fs/promises";

const [ghosthand, game, seed, level] = process.argv.slice(2), dir = mkdtempSync(join(tmpdir(), "gh-bench-")), RATIO = 1.25;
const sleep = ms => new Promise(r => setTimeout(r, ms));
const line = (stream, find) => new Promise((ok, no) => { let all = ""; stream.on("data", d => { all += d; const m = all.match(find); if (m) ok(m[1]); }); stream.on("end", () => no(new Error(all))); });

const arena = spawn(ghosthand, ["arena", "--no-open", "--game", game, "--seed", seed, "--level", level, "--by", "bench"], { env: { ...process.env, XDG_DATA_HOME: dir }, stdio: ["ignore", "pipe", "inherit"] });
const url = await line(arena.stdout, /(http:\S+)/);
const browser = spawn("chromium", ["--headless=new", `--user-data-dir=${dir}/profile`, "--remote-debugging-port=0", "--no-first-run", "--disable-extensions", "about:blank"], { stdio: ["ignore", "ignore", "pipe"] });
const port = new URL(await line(browser.stderr, /listening on (ws:\S+)/)).port;
const page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t => t.type === "page");
const socket = new WebSocket(page.webSocketDebuggerUrl);
await new Promise(r => { socket.onopen = r; });
let count = 0; const waiting = new Map();
socket.onmessage = e => { const m = JSON.parse(e.data); if (m.id) { waiting.get(m.id)(m.result ?? {}); waiting.delete(m.id); } };
const cdp = (method, params = {}) => new Promise(r => { waiting.set(++count, r); socket.send(JSON.stringify({ id: count, method, params })); });
await cdp("Emulation.setDeviceMetricsOverride", { width: 2048, height: 1280, deviceScaleFactor: RATIO, mobile: false });
await cdp("Page.navigate", { url: url + "&limit=600" });
await sleep(700);

let at = [0, 0];
const mouse = (type, x, y, more = {}) => cdp("Input.dispatchMouseEvent", { type, x: x / RATIO, y: y / RATIO, ...more });
const press = async (type, [x, y], button = "left", clickCount = 1) => mouse(type, x, y, { button, clickCount, buttons: type === "mousePressed" ? 1 : 0 });
const move = async (x, y, buttons = 0) => { for (let i = 1; i <= 4; i++) await mouse("mouseMoved", at[0] + (x - at[0]) * i / 4, at[1] + (y - at[1]) * i / 4, { buttons, button: buttons ? "left" : "none" }); at = [x, y]; };
const CODES = { Return: ["Enter", 13, "\r"], Tab: ["Tab", 9], Escape: ["Escape", 27], BackSpace: ["Backspace", 8], Backspace: ["Backspace", 8], Up: ["ArrowUp", 38], Down: ["ArrowDown", 40], Left: ["ArrowLeft", 37], Right: ["ArrowRight", 39], space: [" ", 32, " "] };
const MODS = { alt: 1, ctrl: 2, super: 4, shift: 8 };
async function key(combo) {
  const parts = combo.split("+"), last = parts.pop(), modifiers = parts.reduce((n, m) => n | (MODS[m.toLowerCase()] ?? 0), 0);
  const [name, code, text] = CODES[last] ?? Object.values(CODES).find(c => c[0] === last) ?? [last, last.toUpperCase().charCodeAt(0), modifiers & 7 ? undefined : last];
  await cdp("Input.dispatchKeyEvent", { type: text ? "keyDown" : "rawKeyDown", key: name, windowsVirtualKeyCode: code, text, modifiers });
  await cdp("Input.dispatchKeyEvent", { type: "keyUp", key: name, windowsVirtualKeyCode: code, modifiers });
}
async function act(action) {
  const [verb, ...rest] = action.split(" "), n = rest.map(Number), button = verb === "rclick" ? "right" : "left";
  if (["click", "rclick", "dclick"].includes(verb)) { await move(n[0], n[1]); for (let c = 1; c <= (verb === "dclick" ? 2 : 1); c++) { await press("mousePressed", at, button, c); await press("mouseReleased", at, button, c); } }
  else if (verb === "move") await move(n[0], n[1]);
  else if (verb === "drag") { await move(n[0], n[1]); await press("mousePressed", at); await move(n[2], n[3], 1); await press("mouseReleased", at); }
  else if (verb === "scroll") { if (n.length > 1) await move(n[1], n[2]); await mouse("mouseWheel", ...at, { deltaX: 0, deltaY: n[0] * 100 }); }
  else if (verb === "type") await cdp("Input.insertText", { text: action.slice(5).replaceAll("\\\\", "\\") });
  else if (verb === "key") for (const k of rest) await key(k);
}
const over = async () => (await cdp("Runtime.evaluate", { expression: "[document.querySelector('#stage h1')?.textContent, document.querySelector('#stage .lead')?.textContent].join('|')" })).result?.value ?? "";

console.log("ready");
for await (const text of createInterface({ input: process.stdin })) {
  const ask = JSON.parse(text);
  if (ask.shot) await writeFile(ask.shot, Buffer.from((await cdp("Page.captureScreenshot", { format: "png", optimizeForSpeed: true })).data, "base64"));
  for (const a of ask.act ?? []) await act(a);
  console.log(ask.over ? await over() : "ok");
}
const gone = new Promise(r => browser.on("exit", r));
browser.kill(); arena.kill(); await gone; await sleep(200);
rmSync(dir, { recursive: true, force: true, maxRetries: 10 });
process.exit(0);
