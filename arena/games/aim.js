// Aim: click what appears. One target at a time, and a click beside it counts as wrong.
import { h, box } from "../dom.js";

function aim({ count, size, speed }) {
  return (stage, { rng, level, hit, wrong, done }) => {
    const field = h("div", { class: "field" });
    stage.append(field);
    let left = count, target = null, frame = 0;
    const place = () => {
      const side = Math.max(6, Math.round(size / (1 + (level - 1) * 0.35))), w = field.clientWidth - side, hh = field.clientHeight - side;
      let x = rng.next() * w, y = rng.next() * hh, angle = rng.next() * Math.PI * 2, last = performance.now();
      target?.remove();
      target = h("button", { class: "target", "aria-label": "Target", style: { width: side + "px", height: side + "px", left: x + "px", top: y + "px" } });
      field.append(target);
      cancelAnimationFrame(frame);
      if (!speed) return;
      let dx = Math.cos(angle) * speed * level, dy = Math.sin(angle) * speed * level;
      const step = now => {
        const dt = Math.min(0.05, (now - last) / 1000);
        last = now;
        x += dx * dt; y += dy * dt;
        if (x < 0 || x > w) { dx = -dx; x = Math.max(0, Math.min(w, x)); }
        if (y < 0 || y > hh) { dy = -dy; y = Math.max(0, Math.min(hh, y)); }
        target.style.left = x + "px"; target.style.top = y + "px";
        frame = requestAnimationFrame(step);
      };
      frame = requestAnimationFrame(step);
    };
    field.addEventListener("pointerdown", e => {
      if (e.target !== target) return wrong();
      hit();
      if (--left) place(); else { cancelAnimationFrame(frame); done(true); }
    });
    place();
    return { targets: () => target ? [{ do: "click", box: box(target) }] : [], stop: () => cancelAnimationFrame(frame) };
  };
}

export default [
  { id: "click", kind: "Aim", name: "Click targets", about: "Click the 10 circles as they appear.", start: aim({ count: 10, size: 72, speed: 0 }) },
  { id: "tiny", kind: "Aim", name: "Tiny targets", about: "Click 10 very small circles.", start: aim({ count: 10, size: 14, speed: 0 }) },
  { id: "moving", kind: "Aim", name: "Moving targets", about: "Click 8 circles that never sit still.", start: aim({ count: 8, size: 72, speed: 110 }) }
];
