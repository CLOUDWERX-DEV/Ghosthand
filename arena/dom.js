// h("button", { class: "x", onclick }, "text", child...): an element. A function is a listener, true sets a bare attribute, false and null leave it out.
export function h(tag, props = {}, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (key.startsWith("on") && typeof value === "function") el.addEventListener(key.slice(2), value);
    else if (key === "style") Object.assign(el.style, value);
    else if (value === true) el.setAttribute(key, "");
    else if (value !== false && value !== null && value !== undefined) el.setAttribute(key, value);
  }
  el.append(...children.flat().filter(c => c !== null && c !== undefined && c !== false));
  return el;
}

// Put these children in an element in place of what it has. Null and false are left out, which replaceChildren would write as words.
export const fill = (el, ...children) => el.replaceChildren(...children.flat().filter(c => c !== null && c !== undefined && c !== false));

// Where an element is on the page, [x, y, width, height].
export function box(el) {
  const r = el.getBoundingClientRect();
  return [r.left, r.top, r.width, r.height];
}

export const inside = ([x, y, w, hh], px, py) => px >= x && py >= y && px <= x + w && py <= y + hh;

// Drag `el` with the pointer. `drop(x, y)` gets where it was let go; `move(x, y)` runs along the way.
export function draggable(el, { move, drop }) {
  el.addEventListener("pointerdown", e => {
    if (e.button !== 0) return;
    e.preventDefault();
    el.setPointerCapture(e.pointerId);
    el.classList.add("held");
    const onMove = ev => move?.(ev.clientX, ev.clientY);
    const end = ev => {
      el.removeEventListener("pointermove", onMove);
      el.removeEventListener("pointerup", end);
      el.removeEventListener("pointercancel", end);
      el.classList.remove("held");
      drop?.(ev.clientX, ev.clientY);
    };
    el.addEventListener("pointermove", onMove);
    el.addEventListener("pointerup", end);
    el.addEventListener("pointercancel", end);
  });
}
