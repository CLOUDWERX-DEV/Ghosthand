// Finding things: the odd one out, something far down a list, and the right one of many buttons with the same name.
import { h, box } from "../dom.js";

function oddone(stage, { rng, level, hit, wrong, done }) {
  let left = 2 + level, odd;
  const grid = h("div", { class: "odd" });
  const deal = () => {
    const [same, other] = rng.pick([["O", "Q"], ["E", "F"], ["b", "d"], ["8", "3"], ["M", "N"], ["6", "9"]]), at = rng.int(0, 39);
    grid.replaceChildren(...Array.from({ length: 40 }, (_, i) => h("button", { onclick: () => { if (i !== at) return wrong(); hit(); if (--left) deal(); else done(true); } }, i === at ? other : same)));
    odd = grid.children[at];
  };
  stage.append(h("div", { class: "stack wide" }, h("p", { class: "ask" }, "Click the one that's different."), grid));
  deal();
  return { targets: () => [{ do: "click", box: box(odd) }] };
}

function scrollfind(stage, { rng, level, hit, wrong, done }) {
  const ids = rng.shuffle(Array.from({ length: 9000 }, (_, i) => 1000 + i)).slice(0, 60 + 60 * level);
  let left = 2, want = null;
  const ask = h("p", { class: "ask" }), list = h("div", { class: "long" }, ids.map(id => h("div", { class: "order", "data-id": id }, h("span", {}, `Order ${id}`), h("button", { onclick: () => { if (id !== want) return wrong(); hit(); if (--left) choose(); else done(true); } }, "Open"))));
  const choose = () => { want = rng.pick(ids.slice(Math.floor(ids.length / 3)).filter(i => i !== want)); ask.replaceChildren("Scroll to ", h("b", {}, `Order ${want}`), " and click its Open button."); };
  stage.append(h("div", { class: "stack wide tall" }, ask, list));
  choose();
  return { targets: () => {
    const b = box(list.querySelector(`[data-id="${want}"] button`)), l = box(list);
    if (b[1] >= l[1] && b[1] + b[3] <= l[1] + l[3]) return [{ do: "click", box: b }];
    const far = b[1] < l[1] ? b[1] - l[1] - 40 : b[1] + b[3] - l[1] - l[3] + 40;
    return [{ do: "scroll", box: l, by: far, at: Math.round(list.scrollTop) }];
  } };
}

function samename(stage, { rng, level, hit, wrong, done }) {
  const names = rng.shuffle(["Kitchen", "Garage", "Office", "Garden", "Attic", "Hall", "Cellar", "Porch"]).slice(0, 5 + level), acts = ["Turn on", "Turn off", "Edit"];
  let left = 2 + level, want;
  const ask = h("p", { class: "ask" }), cards = h("div", { class: "cards" });
  const choose = () => { want = [rng.pick(names), rng.pick(acts)]; ask.replaceChildren("Click ", h("b", {}, want[1]), " in ", h("b", {}, want[0])); };
  cards.append(...names.map(n => h("section", { class: "card", "data-name": n }, h("h3", {}, n), h("div", { class: "row" }, acts.map(a => h("button", { "data-act": a, onclick: () => {
    if (n !== want[0] || a !== want[1]) return wrong();
    hit();
    if (--left) choose(); else done(true);
  } }, a))))));
  stage.append(h("div", { class: "stack wide" }, ask, cards));
  choose();
  return { targets: () => [{ do: "click", box: box(cards.querySelector(`[data-name="${want[0]}"] [data-act="${want[1]}"]`)) }] };
}

export default [
  { id: "oddone", kind: "Finding", name: "Odd one out", about: "Find the one letter that isn't like the rest.", start: oddone },
  { id: "scrollfind", kind: "Finding", name: "Find it by scrolling", about: "Scroll a long list to the order it names and open it.", start: scrollfind },
  { id: "samename", kind: "Finding", name: "Same name buttons", about: "Many buttons share a name. Click the one in the right card.", start: samename }
];
