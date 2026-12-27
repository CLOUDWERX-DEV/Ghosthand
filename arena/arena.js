// The arena: pick a game, play it, keep the score. ?game=ID or ?play=ID,ID starts by itself; ?script=1 also says what comes next, for the script player.
import { fill, h } from "./dom.js";
import { seeded } from "./rng.js";
import aim from "./games/aim.js";
import mouse from "./games/mouse.js";
import keys from "./games/keys.js";
import find from "./games/find.js";
import puzzles from "./games/puzzles.js";
import traps from "./games/traps.js";

const GAMES = [...aim, ...mouse, ...keys, ...find, ...puzzles, ...traps], KINDS = [...new Set(GAMES.map(g => g.kind))];
const query = new URLSearchParams(location.search), script = query.has("script"), LIMIT = Number(query.get("limit")) || 180;
const whole = (v, low, high, or) => { const n = Math.floor(Number(v)); return Number.isFinite(n) && v !== null && v !== "" ? Math.max(low, Math.min(high, n)) : or; };
const set = { seed: whole(query.get("seed"), 0, 4294967295, 1), level: whole(query.get("level"), 1, 3, 1), by: query.get("by") || "" };
const bar = document.getElementById("bar"), list = document.getElementById("list"), stage = document.getElementById("stage");
let run = null, queue = [], chosen = null, results = [];

const seconds = ms => (ms / 1000).toFixed(ms < 10000 ? 2 : 1) + " s", per = r => r.hits + r.wrong ? Math.round(r.ms / (r.hits + r.wrong)) + " ms" : "";

function header() {
  const g = run?.game;
  fill(bar, h("button", { class: "brand", onclick: home, title: "Back to the scores" }, "Ghosthand arena"),
    g ? h("p", { class: "now" }, h("b", {}, g.name), h("span", {}, `seed ${set.seed}, level ${set.level}`)) : h("span", { class: "now" }),
    run ? h("dl", { class: "score" }, h("dt", {}, "Time"), h("dd", { id: "clock" }, seconds(run.ms ?? 0)), h("dt", {}, "Right"), h("dd", {}, String(run.hits)), h("dt", {}, "Wrong"), h("dd", { class: run.wrong ? "bad" : "" }, String(run.wrong))) : null,
    run ? h("button", { onclick: home }, "Stop") : null);
}

function side() {
  document.body.classList.toggle("playing", !!run);
  list.replaceChildren(...KINDS.map(k => h("section", {}, h("h2", {}, k), GAMES.filter(g => g.kind === k).map(g => h("button", { class: g === chosen ? "on" : "", "aria-current": g === chosen ? "true" : false, onclick: () => intro(g) }, g.name)))));
}

function stop() {
  if (!run) return;
  cancelAnimationFrame(run.frame);
  run.live?.stop?.();
  run = null;
}

function options() {
  const field = (label, key, props) => h("label", {}, label, h("input", { value: set[key], autocomplete: "off", spellcheck: "false", ...props, onchange: e => { set[key] = key === "by" ? e.target.value.trim() : whole(e.target.value, Number(props.min), Number(props.max), set[key]); e.target.value = set[key]; } }));
  return h("div", { class: "options" }, field("Who is playing", "by", { type: "text", placeholder: "someone", maxlength: 60 }), field("Seed", "seed", { type: "number", min: 0, max: 4294967295 }), field("Level", "level", { type: "number", min: 1, max: 3 }));
}

async function home() {
  stop(); queue = []; chosen = null; header(); side();
  fill(stage, h("p", { class: "quiet" }, "Reading the scores…"));
  try { results = (await (await fetch("/api/results")).json()).results; } catch { results = null; }
  if (run || chosen) return;
  fill(stage, h("div", { class: "page" }, h("h1", {}, "23 small games that time a hand on a mouse and keyboard"),
    h("p", { class: "lead" }, "Pick one from the list, or play them all. The same seed gives the same game, so two players can be compared fairly."),
    options(), h("button", { class: "main", onclick: () => { queue = GAMES.map(g => g.id); next(); } }, "Play all"), scores()));
}

function scores() {
  if (!results) return h("p", { class: "quiet" }, "The scores couldn't be read. Is `ghosthand arena` still running?");
  if (!results.length) return h("p", { class: "quiet" }, "No scores yet. They're saved on this computer when a game ends.");
  const who = [...new Set(results.map(r => r.by))].slice(0, 5);
  // The latest run of each player at each game, newest first in `results`.
  const cell = (g, by) => { const r = results.find(x => x.game === g.id && x.by === by); return h("td", { class: r ? (r.ok ? "" : "bad") : "none", title: r ? `${r.ok ? "Finished" : "Not finished"} in ${seconds(r.ms)}, seed ${r.seed}, level ${r.level}, Ghosthand ${r.version}` : "Not played" }, r ? [h("b", {}, per(r)), ` ${r.hits} right` + (r.wrong ? `, ${r.wrong} wrong` : "")] : "–"); };
  return h("section", { class: "scores" }, h("h2", {}, "Latest scores"), h("p", { class: "quiet" }, "Time for each action. Red means it wasn't finished."),
    h("div", { class: "scroll" }, h("table", {}, h("thead", {}, h("tr", {}, h("th", {}, "Game"), who.map(w => h("th", {}, w)))), h("tbody", {}, GAMES.filter(g => results.some(r => r.game === g.id)).map(g => h("tr", {}, h("th", {}, g.name), who.map(w => cell(g, w))))))));
}

function intro(g) {
  stop(); queue = []; chosen = g; header(); side();
  fill(stage, h("div", { class: "page" }, h("h1", {}, g.name), h("p", { class: "lead" }, g.about), options(), h("button", { class: "main", onclick: () => play(g) }, "Start")));
}

function play(g) {
  stop(); chosen = g; stage.replaceChildren();
  const me = run = { game: g, hits: 0, wrong: 0, began: 0, frame: 0, live: null, over: false };
  header(); side();
  const count = key => () => { if (me !== run || me.over) return; me[key]++; header(); if (key === "wrong") { stage.classList.remove("miss"); void stage.offsetWidth; stage.classList.add("miss"); } };
  me.began = performance.now();
  me.live = g.start(stage, { rng: seeded(set.seed), level: set.level, hit: count("hits"), wrong: count("wrong"), done: ok => finish(me, ok) }) || {};
  const tick = () => {
    if (me !== run || me.over) return;
    me.ms = performance.now() - me.began;
    const clock = document.getElementById("clock");
    if (clock) clock.textContent = seconds(me.ms);
    if (me.ms > LIMIT * 1000) return finish(me, false);
    if (script) tell(me);
    me.frame = requestAnimationFrame(tick);
  };
  me.frame = requestAnimationFrame(tick);
}

async function finish(me, ok) {
  if (me !== run || me.over) return;
  me.over = true; me.ms = performance.now() - me.began;
  cancelAnimationFrame(me.frame); me.live?.stop?.(); header();
  const r = { game: me.game.id, seed: set.seed, level: set.level, by: set.by, ok, ms: Math.round(me.ms), actions: me.hits + me.wrong, hits: me.hits, wrong: me.wrong };
  let saved = true;
  try { saved = (await post("/api/result", r)).ok; } catch { saved = false; }
  if (me !== run) return;
  if (queue.length) return void setTimeout(() => { if (me === run) next(); }, script ? 150 : 900);
  if (script) return post("/api/state", { finished: true }).then(home, home);
  fill(stage, h("div", { class: "page" }, h("h1", {}, ok ? "Done" : "Not finished"), h("p", { class: "lead" }, `${seconds(r.ms)}, ${r.hits} right, ${r.wrong} wrong` + (per(r) ? `, ${per(r)} for each action.` : ".")),
    saved ? null : h("p", { class: "bad" }, "This score couldn't be saved. Is `ghosthand arena` still running?"),
    h("div", { class: "row" }, h("button", { class: "main", onclick: () => play(me.game) }, "Play it again"), h("button", { onclick: home }, "All scores"))));
}

function next() {
  const id = queue.shift(), g = GAMES.find(x => x.id === id);
  if (g) play(g); else if (queue.length) next(); else home();
}

const post = (path, body) => fetch(path, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });

// Script player only: what the next right action is, sent when it changes and a few times a second anyway. The player only acts on a fresh word
// that this page is in front, so a page that gets covered, and stops talking, stops the player too.
let told = "", telling = false, spoke = 0, held = false;
// A button that is pressed moves a pixel, and that is not a new target: say nothing until it's let go.
if (script) for (const e of ["pointerdown", "pointerup", "pointercancel"]) addEventListener(e, () => { held = e === "pointerdown"; }, true);
function tell(me) {
  if (telling || held) return;
  const state = JSON.stringify({ game: me.game.id, hits: me.hits, wrong: me.wrong, targets: me.live.targets?.() ?? [], page: view() });
  if (state === told && performance.now() - spoke < 200) return;
  told = state; telling = true; spoke = performance.now();
  post("/api/state", JSON.parse(state)).catch(() => {}).finally(() => { telling = false; });
}
if (script) for (const e of ["blur", "visibilitychange", "pagehide"]) (e === "visibilitychange" ? document : window).addEventListener(e, () => {
  if (run && !run.over && (e !== "visibilitychange" || document.hidden)) navigator.sendBeacon("/api/state", new Blob([JSON.stringify({ gone: true })], { type: "application/json" }));
});
const view = () => ({ width: innerWidth, height: innerHeight, ratio: devicePixelRatio, focus: document.hasFocus() });

// A script waits for the whole screen first, or its clicks would land beside the page.
function ready() {
  fill(stage, h("div", { class: "page" }, h("h1", {}, "Getting ready"), h("p", { class: "lead" }, "The script needs this page to fill the screen. Press F11 if it doesn't by itself.")));
  const wait = setInterval(() => {
    const full = innerWidth >= screen.width - 1 && innerHeight >= screen.height - 1;
    post("/api/state", { waiting: true, page: view() }).catch(() => {});
    if (full && document.hasFocus()) { clearInterval(wait); setTimeout(next, 1200); }
  }, 200);
}

queue = (query.get("play") || query.get("game") || "").split(",").filter(id => GAMES.some(g => g.id === id));
if (query.get("play") === "all") queue = GAMES.map(g => g.id);
header(); side();
if (!queue.length) home(); else if (script) ready(); else next();
