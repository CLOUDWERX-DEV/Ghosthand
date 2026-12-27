# Configuration

`~/.config/ghosthand/config.json`. `ghosthand setup` writes a default one. The overlay watches the file, so changes apply right away.

| Key | Default | Read by | What it does |
| --- | --- | --- | --- |
| `mode` | `"ask"` | overlay | `ask`: must be allowed, no answer is a no. `notify`: a countdown that goes ahead unless you deny. `off`: no card, the tag still shows. After a revoke it asks again until you resume it, see below. |
| `countdown` | `8` | overlay | Seconds the card waits, 2 to 60. A program can ask for a longer wait but never a shorter one. |
| `grant_minutes` | `10` | overlay | What "Allow for N min" grants, 1 to 240. |
| `accent` | `"#3de0ff"` | overlay | The accent colour. |
| `ring` | `true` | overlay | The ring around the pointer while an agent works. |
| `tag` | `true` | overlay | The "Agent Control" tag beside it. |
| `words` | `true` | overlay | The words at the ring in a [conversation](live.md#a-conversation). |
| `words_seconds` | `6` | overlay | How long an answer stays at least, 1 to 60. A long one stays longer. |
| `words_size` | `1.0` | overlay | The size of those words, 0.7 to 2. |
| `ui_scale` | `1.0` | overlay | Scales the card, the pill and the tag, 0.75 to 2. |
| `pill_position` | `"bottom"` | overlay | Where the session pill sits: `"bottom"` or `"top"`. |
| `gate` | `"auto"` | CLI | `auto`: the overlay if it answers, else a zenity, yad or kdialog dialog. Or force `overlay` or `dialog`. |
| `keyboard` | `true` | CLI | `false` switches every keyboard action off (they're refused up front). |
| `keyboard_layout` | detected | CLI | The xkb layout `type` should assume, like `us`, `de` or `fr`. Only the first of a list is used. |
| `keyboard_variant` | detected | CLI | A variant, like `dvorak` or `nodeadkeys`. |
| `keyboard_options` | none | CLI | xkb options, like `caps:escape`. |
| `type_delay_ms` | by `speed` | CLI | Milliseconds between typed characters, 0 to 500. Without it the speed decides: 1 for `instant`, 2 for `quick`, 8 for `natural`. Raise it for apps that drop fast input. |
| `paste_terminal` | `false` | CLI | `true` makes `paste` press Ctrl+Shift+V (terminals) instead of Ctrl+V. |
| `speed` | `"quick"` | CLI | How fast the mouse and keyboard work. `quick`: short glides you can still follow. `instant`: jumps, with only the few milliseconds an app needs to notice. `natural`: slow glides and long presses, how Ghosthand was up to 0.6. |
| `pointer` | `"auto"` | CLI | Which mouse to use. `auto`: the compositor's own virtual pointer where it has one (niri, Hyprland, sway, river), else a device on `/dev/uinput`. `"wayland"` or `"uinput"` forces one. The keyboard is always `/dev/uinput`. |
| `hand_wins` | `true` | CLI | Move the mouse yourself for a moment and what is running stops, see below. |
| `hand_seconds` | `0.6` | CLI | How long you have to keep moving it, 0.3 to 3. |
| `activity` | `true` | CLI | Keep a list of what agents did, see below. |
| `daemon` | `true` | CLI | Keep the virtual devices alive in a background process between runs (fast). `false` makes every run create its own. |
| `daemon_idle_seconds` | `120` | CLI | How long the daemon lingers with nobody connected. `0` keeps it running. |
| `screenshot` | none | CLI | A command that writes a PNG to `{file}`, to use your own tool. |
| `overlay` | `"ghosthand"` | CLI | The name of the Quickshell config to run and talk to. |
| `lock_check` | loginctl `LockedHint` | CLI | A shell command that prints `no` when the session is unlocked. Anything else, including no answer or an error, counts as locked. |
| `output` | none | CLI | The output name to use for the scale, if you have several. |

## Environment

- `GHOSTHAND_OUTPUT_SIZE` (`2560x1600`) and `GHOSTHAND_SCALE` (`1.25`): skip niri and use these.
- `XDG_RUNTIME_DIR`: where the stream file and the last position live (`$XDG_RUNTIME_DIR/ghosthand/`).

## Off, and the panic key

`off` lets every request and session straight in. `ghosthand revoke` still stops what is running, and it also pauses `off`: a file called `paused` appears in `$XDG_RUNTIME_DIR/ghosthand/` and every request shows the card again. Press "Resume" on the pill that appears, or "Resume always allow" on the card, to go back, or delete the file. No Ghosthand command or MCP tool does it for you, so an agent can't undo your panic key with one. The runtime directory is emptied when you log out, so a pause ends there at the latest. The lock screen check applies in every mode.

## Your hand wins

Move the mouse while an agent is using it, and after about half a second of moving it stops: held buttons are let go and the agent gets exit code 3. A nudge or a bumped desk doesn't count, and neither does one jump. Keep moving for `hand_seconds` and go some distance. An open session stays open. The agent hears that you moved the mouse, and it should stop and check with you.

It only watches while something runs, not while an agent thinks between two calls. A run of a few clicks is over before you could react, so this is mostly for live mode and longer runs. The panic key works everywhere.

There's no Wayland protocol that says where the pointer is, and Ghosthand doesn't read your input devices, because that would mean seeing every key you press. It takes a small picture with the pointer and one without, and compares them. So it needs a compositor with `wlr-screencopy` (niri, Hyprland, sway, river), it follows one screen, and a video under the pointer can hide it.

## What agents did

`ghosthand activity` lists who used the mouse and keyboard, when, why, and which actions. Typed and pasted text is never in it, only how many characters, and a letter pressed as a key shows as "(a character)". The reason an agent gives and the task you give live mode are kept as they are.

The list is `~/.local/state/ghosthand/activity.jsonl`. Only you can read it, and old entries go when it gets long. `ghosthand activity clear` empties it, `"activity": false` stops it.

## Live mode

The `live_*` keys choose the model and the limits of `ghosthand live`. They're listed in [live.md](live.md).

## Why the gate settings aren't an argument

On purpose. If a program could pass `mode: off` when it asks, the gate would be useless. The overlay reads its own config and nobody else.

## Theming the overlay

The card, the session pill, the ring and the tag take their colours from `~/.config/ghosthand/theme.json`. The file is optional: without it you get the built-in dark look, and a missing or broken file changes nothing. The overlay watches the file, so a change shows up at once with no restart.

```json
{
  "surface": "#0e121b",
  "raised": "#252c3d",
  "text": "#e6ecf7",
  "muted": "#a9b3c8",
  "text_on_accent": "#04121a",
  "danger": "#ff5c7a",
  "warn": "#ffb347",
  "hairline": "#33425a",
  "accent": "#3de0ff"
}
```

Every key is optional and takes `#rrggbb` (or `#aarrggbb`, or a colour name). `surface` is the card and pill background (drawn a little see-through), `raised` the buttons and the typed-text box, `hairline` the card border, `warn` the last minute of a session. `"accent"` in `config.json` still wins over the theme file's accent, so a colour you picked by hand stays yours. Anything that can write a JSON file (a desktop theme switcher, a script) can keep the overlay in step with the rest of your desktop; nothing in Ghosthand depends on any of them.
