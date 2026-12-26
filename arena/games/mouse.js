// Mouse work: dragging, sliders, drawing along a path, hover menus and right click menus.
import { h, box, draggable, inside } from "../dom.js";

const COLORS = ["Red", "Green", "Blue", "Yellow", "Purple", "White"];

function drag(stage, { rng, level, hit, wrong, done }) {
  const names = rng.shuffle(COLORS).slice(0, 3 + level);
  const slots = Object.fromEntries(rng.shuffle(names).map(n => [n, h("div", { class: "slot" }, n)]));
  const chips = Object.fromEntries(names.map(n => [n, h("div", { class: `chip c-${n.toLowerCase()}` }, n)]));
  const left = new Set(names);
  stage.append(h("div", { class: "pads" }, h("div", { class: "col" }, Object.values(chips)), h("div", { class: "col" }, Object.values(slots))));
  for (const [name, chip] of Object.entries(chips)) {
    let from = null;
    draggable(chip, {
      move: (x, y) => { from ??= [x, y]; chip.style.transform = `translate(${x - from[0]}px, ${y - from[1]}px)`; },
      drop: (x, y) => {
        const over = Object.keys(slots).find(n => inside(box(slots[n]), x, y));
        chip.style.transform = "";
        from = null;
        if (over === undefined) return;
        if (over !== name) return wrong();
        slots[name].classList.add("full");
        chip.classList.add("gone");
        left.delete(name);
        hit();
        if (!left.size) done(true);
      }
    });
  }
  return { targets: () => [...left].slice(0, 1).map(n => ({ do: "drag", box: box(chips[n]), to: box(slots[n]) })) };
}

function slider(stage, { rng, level, hit, done }) {
  const rows = Array.from({ length: 2 + level }, (_, i) => {
    const want = rng.int(1, 19) * 5, thumb = h("div", { class: "thumb" }), track = h("div", { class: "track" }, thumb), now = h("output", {}, "0");
    const r = { want, value: 0, thumb, track, set: false };
    const show = () => { thumb.style.left = r.value + "%"; now.textContent = r.value; row.classList.toggle("right", r.value === want); };
    const row = h("div", { class: "slide" }, h("p", {}, `Slider ${i + 1}: set it to `, h("b", {}, String(want))), track, now);
    draggable(thumb, {
      move: x => { const [left, , w] = box(track); r.value = Math.max(0, Math.min(20, Math.round((x - left) / w * 20))) * 5; show(); },
      drop: () => {
        if (r.value === want && !r.set) { r.set = true; hit(); } else if (r.value !== want) r.set = false;
        if (rows.every(q => q.set)) done(true);
      }
    });
    r.row = row;
    show();
    return r;
  });
  stage.append(h("div", { class: "stack" }, rows.map(r => r.row)));
  const spot = r => { const [x, y, w, hh] = box(r.track); return [x + w * r.want / 100 - 2, y, 4, hh]; };
  return { targets: () => rows.filter(r => !r.set).slice(0, 1).map(r => ({ do: "drag", box: box(r.thumb), to: spot(r) })) };
}

function trace(stage, { rng, level, hit, wrong, done }) {
  const canvas = h("canvas", { class: "field" });
  stage.append(canvas);
  const w = canvas.width = canvas.clientWidth, hh = canvas.height = canvas.clientHeight, g = canvas.getContext("2d");
  const css = getComputedStyle(document.documentElement), width = 44 - level * 8, n = 4 + level;
  const points = Array.from({ length: n }, (_, i) => [w * (0.08 + 0.84 * i / (n - 1)), hh * (0.2 + 0.6 * rng.next())]);
  const line = (upTo, color, thick) => {
    g.strokeStyle = css.getPropertyValue(color); g.lineWidth = thick; g.lineJoin = g.lineCap = "round";
    g.beginPath(); g.moveTo(...points[0]);
    for (const p of points.slice(1, upTo)) g.lineTo(...p);
    g.stroke();
  };
  const dot = ([x, y], color) => { g.fillStyle = css.getPropertyValue(color); g.beginPath(); g.arc(x, y, width / 2, 0, 7); g.fill(); };
  const paint = () => { g.clearRect(0, 0, w, hh); line(n, "--line", width); dot(points[0], "--good"); dot(points[n - 1], "--accent"); };
  const near = (x, y) => points.slice(1).some(([bx, by], i) => {
    const [ax, ay] = points[i], len = (bx - ax) ** 2 + (by - ay) ** 2, t = Math.max(0, Math.min(1, ((x - ax) * (bx - ax) + (y - ay) * (by - ay)) / len));
    return Math.hypot(x - ax - t * (bx - ax), y - ay - t * (by - ay)) <= width / 2 + 2;
  });
  let on = false, corner = 0;
  const at = e => [e.offsetX, e.offsetY], close = (p, x, y) => Math.hypot(p[0] - x, p[1] - y) <= width;
  const fail = () => { on = false; wrong(); paint(); };
  canvas.addEventListener("pointerdown", e => { if (!close(points[0], ...at(e))) return wrong(); canvas.setPointerCapture(e.pointerId); on = true; corner = 1; });
  canvas.addEventListener("pointermove", e => {
    if (!on) return;
    const [x, y] = at(e);
    if (!near(x, y)) return fail();
    if (corner < n && close(points[corner], x, y)) corner++;
    g.fillStyle = css.getPropertyValue("--accent"); g.fillRect(x - 2, y - 2, 4, 4);
  });
  canvas.addEventListener("pointerup", () => { if (!on) return; if (corner < n) return fail(); on = false; hit(); done(true); });
  paint();
  return { targets: () => { const [x, y] = box(canvas); return [{ do: "path", points: points.map(p => [p[0] + x, p[1] + y]) }]; } };
}

const MENU = { File: { New: ["Window", "Tab", "Private tab"], Export: ["As PDF", "As image", "As text"] }, Edit: { Find: ["Next match", "Previous match", "Replace"], Case: ["Upper", "Lower", "Title"] },
  View: { Zoom: ["In", "Out", "Reset"], Panels: ["Left", "Right", "Bottom"] } };

function hovermenu(stage, { rng, level, hit, wrong, done }) {
  let left = 1 + level, want, open = [];
  const ask = h("p", { class: "ask" }), bar = h("div", { class: "menubar" });
  const choose = () => {
    const a = rng.pick(Object.keys(MENU)), b = rng.pick(Object.keys(MENU[a])), c = rng.pick(MENU[a][b]);
    want = [a, b, c]; open = []; ask.replaceChildren("Choose ", h("b", {}, want.join(" › "))); draw();
  };
  const click = path => {
    if (path.join() !== want.join()) return wrong();
    hit();
    if (--left) choose(); else done(true);
  };
  const draw = () => {
    bar.replaceChildren(...Object.keys(MENU).map(a => h("div", { class: "top" + (open[0] === a ? " on" : ""), "data-path": a, onpointerenter: () => { if (open[0] !== a) { open = [a]; draw(); } } }, a,
      open[0] === a && h("div", { class: "menu" }, Object.keys(MENU[a]).map(b => h("div", { class: "item more" + (open[1] === b ? " on" : ""), "data-path": `${a}/${b}`, onpointerenter: () => { if (open[1] !== b) { open = [a, b]; draw(); } } }, b,
        open[1] === b && h("div", { class: "menu side" }, MENU[a][b].map(c => h("button", { class: "item", "data-path": `${a}/${b}/${c}`, onclick: () => click([a, b, c]) }, c)))))))));
  };
  bar.addEventListener("pointerleave", () => { open = []; draw(); });
  stage.append(h("div", { class: "stack wide" }, ask, bar));
  choose();
  const find = n => bar.querySelector(`[data-path="${want.slice(0, n).join("/")}"]`);
  const spot = n => { const el = find(n), [x, y, w] = box(el); return [x, y, w, Math.min(box(el)[3], 40)]; };
  return { targets: () => open[0] !== want[0] ? [{ do: "hover", box: spot(1) }] : open[1] !== want[1] ? [{ do: "hover", box: spot(2) }] : [{ do: "click", box: spot(3) }] };
}

function rightclick(stage, { rng, level, hit, wrong, done }) {
  const names = rng.shuffle(["report.pdf", "holiday.jpg", "notes.txt", "budget.ods", "song.flac", "plan.md", "talk.odp", "scan.png"]).slice(0, 5 + level), actions = ["Open", "Rename", "Copy", "Move to trash"];
  let left = 2 + level, want, menu = null, on = null;
  const ask = h("p", { class: "ask" }), files = h("div", { class: "files" });
  const close = () => { menu?.remove(); menu = null; on = null; };
  const choose = () => { want = [rng.pick(names), rng.pick(actions)]; ask.replaceChildren("Right click ", h("b", {}, want[0]), " and choose ", h("b", {}, want[1])); };
  for (const name of names) {
    files.append(h("div", { class: "file", "data-name": name, oncontextmenu: e => {
      e.preventDefault(); close(); on = name;
      menu = h("div", { class: "menu free", style: { left: e.clientX + "px", top: e.clientY + "px" } }, actions.map(a => h("button", { class: "item", "data-act": a, onclick: () => {
        const right = on === want[0] && a === want[1];
        close();
        if (!right) return wrong();
        hit();
        if (--left) choose(); else done(true);
      } }, a)));
      document.body.append(menu);
      const [, y, , mh] = box(menu);
      if (y + mh > innerHeight) menu.style.top = innerHeight - mh - 4 + "px";
    } }, name));
  }
  const away = e => { if (menu && !menu.contains(e.target)) close(); };
  document.addEventListener("pointerdown", away);
  stage.append(h("div", { class: "stack wide" }, ask, files));
  choose();
  return { targets: () => on === want[0] ? [{ do: "click", box: box(menu.querySelector(`[data-act="${want[1]}"]`)) }] : [{ do: "rclick", box: box(files.querySelector(`[data-name="${want[0]}"]`)) }],
    stop: () => { close(); document.removeEventListener("pointerdown", away); } };
}

export default [
  { id: "drag", kind: "Mouse", name: "Drag and drop", about: "Drag each color onto the box with its name.", start: drag },
  { id: "slider", kind: "Mouse", name: "Sliders", about: "Drag every slider to the number it asks for.", start: slider },
  { id: "trace", kind: "Mouse", name: "Follow the line", about: "Press on the green end and draw along the band to the other end. Don't leave it.", start: trace },
  { id: "hovermenu", kind: "Mouse", name: "Nested menus", about: "Open menus by pointing at them and click the last one.", start: hovermenu },
  { id: "rightclick", kind: "Mouse", name: "Right click menus", about: "Right click the file it names and choose the action.", start: rightclick }
];
