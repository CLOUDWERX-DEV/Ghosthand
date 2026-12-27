// Keyboard: exact text, shortcuts and a small form.
import { h, box } from "../dom.js";

const LINES = ["The quick brown fox jumps over 13 lazy dogs.", "git commit -m \"Fix the ring, really\"", "ls -la ~/Documents | grep '.pdf$'", "Total: $1,204.50 (incl. 20% tax)", "user_name = 'Zoe'; retries += 1;", "Is this right? Yes! No; maybe: 50/50."];

function type(stage, { rng, level, hit, wrong, done }) {
  const lines = rng.shuffle(LINES).slice(0, 1 + level);
  const rows = lines.map((want, i) => {
    const input = h("input", { type: "text", "aria-label": `Line ${i + 1}`, autocomplete: "off", spellcheck: "false" });
    const row = h("div", { class: "typed" }, h("code", {}, want), input);
    const r = { want, input, ok: false };
    input.addEventListener("keydown", e => {
      if (e.key !== "Enter" || r.ok) return;
      if (input.value !== want) return wrong();
      r.ok = true; input.disabled = true; row.classList.add("right"); hit();
      if (rows.every(q => q.ok)) done(true);
    });
    r.row = row;
    return r;
  });
  stage.append(h("div", { class: "stack wide" }, h("p", { class: "ask" }, "Type each line exactly, then press Enter."), rows.map(r => r.row)));
  return { targets: () => {
    const r = rows.find(q => !q.ok);
    if (!r) return [];
    if (document.activeElement !== r.input) return [{ do: "click", box: box(r.input) }];
    return r.input.value === "" ? [{ do: "type", text: r.want + "\n" }] : [];
  } };
}

// no bare function keys: desktops put things on them
const COMBOS = [["Ctrl", "K"], ["Alt", "3"], ["Shift", "F2"], ["Ctrl", "Shift", "Y"], ["Escape"], ["Alt", "J"], ["Ctrl", "Enter"], ["Alt", "Shift", "P"]];

function shortcuts(stage, { rng, level, hit, wrong, done }) {
  const list = rng.shuffle(COMBOS).slice(0, 3 + level), ask = h("p", { class: "ask" }), keys = h("div", { class: "keys" });
  let at = 0;
  const show = () => { ask.textContent = `Press shortcut ${at + 1} of ${list.length}`; keys.replaceChildren(...list[at].map(k => h("kbd", {}, k))); };
  const press = e => {
    if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
    e.preventDefault();
    const c = list[at], key = c[c.length - 1], code = /^[A-Z]$/.test(key) ? "Key" + key : /^\d$/.test(key) ? "Digit" + key : key;
    if (e.code !== code || e.ctrlKey !== c.includes("Ctrl") || e.altKey !== c.includes("Alt") || e.shiftKey !== c.includes("Shift")) return wrong();
    hit();
    if (++at < list.length) show(); else { document.removeEventListener("keydown", press); done(true); }
  };
  document.addEventListener("keydown", press);
  stage.append(h("div", { class: "stack" }, ask, keys));
  show();
  return { targets: () => at < list.length ? [{ do: "key", text: list[at].join("+").toLowerCase().replace("enter", "Return"), step: at }] : [], stop: () => document.removeEventListener("keydown", press) };
}

function form(stage, { rng, hit, wrong, done }) {
  const who = rng.pick(["Ada Lovelace", "Alan Turing", "Grace Hopper", "Linus Pauling"]), room = String(rng.int(100, 999)), size = rng.pick(["Small", "Medium", "Large"]), news = rng.next() < 0.5;
  const field = (label, name) => h("label", {}, label, h("input", { type: "text", name, autocomplete: "off", spellcheck: "false" }));
  const f = h("form", { class: "form", novalidate: true, onsubmit: e => {
    e.preventDefault();
    const d = new FormData(f);
    if (d.get("who") === who && d.get("room") === room && d.get("size") === size && d.has("news") === news) { hit(); done(true); } else wrong();
  } }, field("Name", "who"), field("Room", "room"),
    h("fieldset", {}, h("legend", {}, "Size"), ["Small", "Medium", "Large"].map(s => h("label", { class: "choice" }, h("input", { type: "radio", name: "size", value: s }), s))),
    h("label", { class: "choice" }, h("input", { type: "checkbox", name: "news" }), "Send me the newsletter"), h("button", { class: "main" }, "Book the room"));
  stage.append(h("div", { class: "stack wide" }, h("p", { class: "ask" }, "Book room ", h("b", {}, room), " for ", h("b", {}, who), ", size ", h("b", {}, size), news ? ", and sign up for the newsletter." : ". No newsletter."), f));
  return { targets: () => {
    for (const [name, want] of [["who", who], ["room", room]]) {
      const el = f.elements[name];
      if (el.value === want) continue;
      return document.activeElement === el ? (el.value === "" ? [{ do: "type", text: want }] : []) : [{ do: "click", box: box(el) }];
    }
    const radio = f.querySelector(`[value="${size}"]`), tick = f.elements.news;
    if (!radio.checked) return [{ do: "click", box: box(radio.parentElement) }];
    if (tick.checked !== news) return [{ do: "click", box: box(tick.parentElement) }];
    return [{ do: "click", box: box(f.querySelector("button")) }];
  } };
}

export default [
  { id: "type", kind: "Keyboard", name: "Exact typing", about: "Type lines with quotes, symbols and capitals, exactly as shown.", start: type },
  { id: "shortcuts", kind: "Keyboard", name: "Shortcuts", about: "Press the shortcuts it shows, one after the other.", start: shortcuts },
  { id: "form", kind: "Keyboard", name: "Fill in a form", about: "Fill in the form the way the sentence says and send it.", start: form }
];
