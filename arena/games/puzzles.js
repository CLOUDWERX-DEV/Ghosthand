// Puzzles that take several right steps in a row.
import { h, box } from "../dom.js";

function tiles(stage, { rng, level, hit, wrong, done }) {
  // Made by sliding from the solved board, so it can always be solved: `back` holds the moves that undo it.
  const cells = [1, 2, 3, 4, 5, 6, 7, 8, 0], back = [], near = (a, b) => Math.abs(a % 3 - b % 3) + Math.abs(Math.floor(a / 3) - Math.floor(b / 3)) === 1;
  const slide = i => { const gap = cells.indexOf(0), t = cells[i]; cells[gap] = t; cells[i] = 0; if (back[back.length - 1] === t) back.pop(); else back.push(t); };
  for (let n = 4 + level * 4, last = 0; n > 0;) {
    const gap = cells.indexOf(0), i = rng.pick([...cells.keys()].filter(k => near(k, gap) && cells[k] !== last));
    last = cells[i]; slide(i); n--;
  }
  const solved = () => cells.every((c, i) => c === (i + 1) % 9), grid = h("div", { class: "tiles" });
  const draw = () => grid.replaceChildren(...cells.map((c, i) => c ? h("button", { "data-t": c, onclick: () => {
    if (!near(i, cells.indexOf(0))) return wrong();
    slide(i); hit(); draw();
    if (solved()) done(true);
  } }, String(c)) : h("div", { class: "gap" })));
  stage.append(h("div", { class: "stack" }, h("p", { class: "ask" }, "Slide the tiles into order, 1 to 8, with the gap last."), grid));
  draw();
  return { targets: () => back.length ? [{ do: "click", box: box(grid.querySelector(`[data-t="${back[back.length - 1]}"]`)) }] : [] };
}

function pairs(stage, { rng, level, hit, wrong, done }) {
  const marks = rng.shuffle(["◆", "●", "▲", "■", "★", "✚", "♥", "♣"]).slice(0, 3 + level), deck = rng.shuffle([...marks, ...marks]);
  const found = new Set(), seen = new Set();
  let open = [], busy = false, timer = 0;
  const grid = h("div", { class: "pairs" });
  const draw = () => [...grid.children].forEach((b, i) => { const up = found.has(i) || open.includes(i); b.textContent = up ? deck[i] : ""; b.className = found.has(i) ? "right" : up ? "up" : ""; });
  deck.forEach((mark, i) => grid.append(h("button", { "aria-label": `Card ${i + 1}`, onclick: () => {
    if (busy || found.has(i) || open.includes(i)) return;
    open.push(i); draw();
    if (open.length < 2) return void seen.add(i);
    const [a, b] = open;
    if (deck[a] === deck[b]) { found.add(a).add(b); open = []; hit(); draw(); if (found.size === deck.length) done(true); return; }
    // Turning over a card nobody has seen isn't a mistake. Missing a pair that was already shown is.
    if (seen.has(b) || [...seen].some(k => k !== a && deck[k] === deck[a])) wrong();
    seen.add(b); busy = true;
    timer = setTimeout(() => { open = []; busy = false; draw(); }, 700);
  } })));
  stage.append(h("div", { class: "stack" }, h("p", { class: "ask" }, "Find the pairs. Two cards at a time, and they turn back."), grid));
  draw();
  return { stop: () => clearTimeout(timer), targets: () => {
    if (busy) return [];
    const i = open.length ? deck.findIndex((m, k) => k !== open[0] && m === deck[open[0]]) : deck.findIndex((_, k) => !found.has(k));
    return i < 0 ? [] : [{ do: "click", box: box(grid.children[i]) }];
  } };
}

function maze(stage, { rng, level, hit, wrong, done }) {
  // Carved depth first: exactly one way between any two cells.
  const n = 5 + level * 2, open = Array.from({ length: n * n }, () => new Set()), steps = { up: -n, down: n, left: -1, right: 1 }, seen = new Set([0]), trail = [0];
  const ways = i => Object.entries(steps).filter(([d, s]) => (d === "up" ? i >= n : d === "down" ? i < n * (n - 1) : d === "left" ? i % n > 0 : i % n < n - 1) && i + s >= 0);
  const other = { up: "down", down: "up", left: "right", right: "left" };
  while (trail.length) {
    const i = trail[trail.length - 1], next = ways(i).filter(([, s]) => !seen.has(i + s));
    if (!next.length) { trail.pop(); continue; }
    const [d, s] = rng.pick(next);
    open[i].add(d); open[i + s].add(other[d]); seen.add(i + s); trail.push(i + s);
  }
  let at = 0;
  const grid = h("div", { class: "maze", style: { gridTemplateColumns: `repeat(${n}, 1fr)` } }, open.map((o, i) => h("i", { class: Object.keys(steps).filter(d => !o.has(d)).map(d => "w-" + d).join(" ") + (i === n * n - 1 ? " goal" : "") })));
  const draw = () => { grid.querySelector(".me")?.classList.remove("me"); grid.children[at].classList.add("me"); };
  const key = e => {
    const d = { ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" }[e.key];
    if (!d) return;
    e.preventDefault();
    if (!open[at].has(d)) return wrong();
    at += steps[d]; hit(); draw();
    if (at === n * n - 1) { document.removeEventListener("keydown", key); done(true); }
  };
  document.addEventListener("keydown", key);
  stage.append(h("div", { class: "stack" }, h("p", { class: "ask" }, "Use the arrow keys to take the dot to the square in the far corner."), grid));
  draw();
  const next = () => {
    const from = new Map([[n * n - 1, null]]), queue = [n * n - 1];
    while (queue.length) { const i = queue.shift(); if (i === at) break; for (const d of open[i]) if (!from.has(i + steps[d])) { from.set(i + steps[d], other[d]); queue.push(i + steps[d]); } }
    return from.get(at);
  };
  return { targets: () => at === n * n - 1 ? [] : [{ do: "key", text: next(), step: at }], stop: () => document.removeEventListener("keydown", key) };
}

function sort(stage, { rng, level, hit, wrong, done }) {
  const list = rng.shuffle(rng.shuffle(Array.from({ length: 90 }, (_, i) => i + 10)).slice(0, 4 + level)), right = [...list].sort((a, b) => a - b);
  if (list.join() === right.join()) list.reverse();
  let held = -1;
  const row = h("div", { class: "sort" }), off = () => list.filter((v, i) => v !== right[i]).length;
  const draw = () => row.replaceChildren(...list.map((v, i) => h("button", { class: held === i ? "up" : "", onclick: () => {
    if (held < 0) { held = i; return draw(); }
    const before = off();
    [list[held], list[i]] = [list[i], list[held]];
    const same = held === i;
    held = -1; draw();
    if (same) return;
    if (off() < before) hit(); else wrong();
    if (!off()) done(true);
  } }, String(v))));
  stage.append(h("div", { class: "stack wide" }, h("p", { class: "ask" }, "Put the numbers in order, smallest on the left. Click two to swap them."), row));
  draw();
  return { targets: () => {
    const i = list.findIndex((v, k) => v !== right[k]);
    if (i < 0) return [];
    const j = list.indexOf(right[i]);
    return [{ do: "click", box: box(row.children[held < 0 ? i : held === i ? j : i]) }];
  } };
}

function tictactoe(stage, { rng, hit, wrong, done }) {
  const LINES = [[0, 1, 2], [3, 4, 5], [6, 7, 8], [0, 3, 6], [1, 4, 7], [2, 5, 8], [0, 4, 8], [2, 4, 6]], b = Array(9).fill("");
  const won = p => LINES.some(l => l.every(i => b[i] === p)), free = () => [...b.keys()].filter(i => !b[i]);
  const best = p => {
    if (won("X")) return [1, -1];
    if (won("O")) return [-1, -1];
    if (!free().length) return [0, -1];
    let top = [p === "X" ? -2 : 2, -1];
    for (const i of free()) { b[i] = p; const s = best(p === "X" ? "O" : "X")[0]; b[i] = ""; if (p === "X" ? s > top[0] : s < top[0]) top = [s, i]; }
    return top;
  };
  const grid = h("div", { class: "ttt" }), draw = () => [...grid.children].forEach((c, i) => { c.textContent = b[i]; });
  const over = () => { if (won("X") || (!free().length && !won("O"))) return done(true), true; if (won("O")) return wrong(), done(false), true; return false; };
  for (let i = 0; i < 9; i++) grid.append(h("button", { "aria-label": `Square ${i + 1}`, onclick: () => {
    if (b[i]) return wrong();
    b[i] = "X"; hit(); draw();
    if (over()) return;
    b[rng.next() < 0.35 ? rng.pick(free()) : best("O")[1]] = "O"; draw(); over();
  } }));
  stage.append(h("div", { class: "stack" }, h("p", { class: "ask" }, "You are X. Win, or at least don't lose."), grid));
  return { targets: () => { const i = best("X")[1]; return i < 0 ? [] : [{ do: "click", box: box(grid.children[i]) }]; } };
}

export default [
  { id: "tiles", kind: "Puzzles", name: "Sliding tiles", about: "Slide 8 tiles into order.", start: tiles },
  { id: "pairs", kind: "Puzzles", name: "Memory pairs", about: "Turn over cards and remember where the pairs are.", start: pairs },
  { id: "maze", kind: "Puzzles", name: "Maze", about: "Walk out of a maze with the arrow keys. There's one way through.", start: maze },
  { id: "sort", kind: "Puzzles", name: "Sort a list", about: "Swap numbers until they're in order.", start: sort },
  { id: "tictactoe", kind: "Puzzles", name: "Tic tac toe", about: "Play a decent opponent and don't lose.", start: tictactoe }
];
