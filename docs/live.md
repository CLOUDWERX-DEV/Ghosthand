# Live mode

`ghosthand live "open the printer page"` hands a whole task to a model that runs on your own computer. It looks at the screen, says what to do in one short line, and that line runs the moment it's complete. Then the screen settles and it looks again.

It's new and still rough. Short tasks with clear steps work well. Mazes and long plans don't, see [benchmarks.md](benchmarks.md). Try it on something harmless first.

```sh
ghosthand live check                       # is there a model, can it see, how fast is it
ghosthand live calibrate                   # which picture size suits it
ghosthand live "turn on dark mode in the settings window that's open"
ghosthand live --steps 15 --minutes 2 "close the welcome dialog"
```

## What you need

A model that can see, behind a server with an OpenAI style API: llama.cpp, LM Studio, Ollama, vLLM and so on. Ghosthand tries the usual ports (8080, 1234, 11434, 8000, 8123) and takes the first that answers. Set `live_url` if yours is somewhere else. Only plain `http://` works, so this is for your own computer or your own network.

How fast it goes is mostly up to the model. Ghosthand's own part, the picture and the click, is a small slice of each step. A small model with its picture reader on the graphics card, and thinking switched off, is what you want.

## How it stays quick

- The answer isn't JSON or an essay. It's lines like `click Save @ 500,250`, and each one runs without waiting for the rest.
- The picture is small (800 pixels wide by default). When something is too small to read, the model asks for `zoom`.
- There's no fixed pause after a click. It waits until the screen stops changing.
- It can leave itself a `note`, one line of reasoning that stays in its list. In puzzles, and when it has to count or compare, it writes one before each move. That costs a fraction of a second and makes a big difference.
- When it goes in circles it gets one longer think, which takes a few seconds, and then it carries on fast. A model that can't think just answers as before.
- Up to five lines from one look, so filling in a field and pressing Enter is one step.

## What keeps it in check

- It goes through the same gate as everything else. One card with the task, the model and its address, then the pill. The panic key (`ghosthand revoke`) stops it, and so does moving the mouse yourself for a moment ([your hand wins](configuration.md#your-hand-wins)).
- It stops after 40 steps or 5 minutes.
- If the spot it wants to click changed since it looked, it doesn't click. It looks again.
- It doesn't type until it clicked something, or a shortcut like super+space visibly opened something. Otherwise the text would go to whatever window is in front, and Return would send it.
- When a click changes nothing and it wants to do the same one again, it gets that spot enlarged and aims again. After three of those it stops.
- When it says it's done, it has to look once more and confirm.
- It won't look while KeePass, Bitwarden, 1Password, Proton Pass or Keywerx is in front. `live_avoid` changes that list. It only knows which app has the focus, so a password manager that's visible next to it is still in the picture.
- `"live_careful": true` stops it before it clicks something named like delete, send or pay. It goes by the name the model gives the button, so see it as a help and not a lock.

Text on the screen can try to talk a model into things. It's told to ignore that, but a small model may fall for it. Don't leave it alone with a mailbox.

## A conversation

`ghosthand live --talk` is for a program that has a microphone, or a text box. It says what the person said, and Ghosthand does it, answers, and listens while it works. It's one card at the start and one JSON object a line both ways.

In: `{"partial": "open the", "pause": false}` while somebody is talking, `{"heard": "Open the downloads folder."}` when the sentence is complete, and `{"do": "stop"}` with `stop`, `pause`, `resume`, `yes`, `no` or `end`. When stdin closes, it ends.

Out: `{"ready": MODEL}`, `{"state": "listening"}` (or `looking`, `working`, `asking`, `paused`), `{"say": TEXT}`, `{"step": TEXT}`, `{"ask": TEXT}`, `{"answered": true}`, `{"done": TEXT}`, `{"ignored": true}`, `{"error": TEXT}` and `{"context": TOKENS}`.

- **New words come first.** "No, the other one" is heard before the next step, not after the task. "Stop", "wait" and "go on" don't go to the model at all, they work right away.
- **`"pause": true`** on an unfinished sentence means the person stopped for a moment. The model starts on it already, but nothing is done or said until the finished sentence turns out to be the same.
- **It asks first.** Before a button named like delete, send or pay, before Return in a chat or a mail, on a command such as `rm` or `sudo`, and before closing something unsaved. Only a yes that comes in after the question counts, once, within 20 seconds. The model never sees the question, so it can't answer it. It goes by names and titles, so it's a help and not a lock. `--confirm never` switches it off, `--confirm changes` asks before everything that isn't just looking.
- **Your hand pauses it** instead of ending it. "Go on" carries on.
- **The context stays small.** A finished task is one line, and gone after ten minutes. Old steps and notes drop out. `--context` sets the limit in tokens (6000).
- **The words are at the ring**: what it heard, what it's doing, its answer or its question. They're on the screen, so the model sees them too and is told they're its own.

`{"about": TEXT}` tells it what else is open. It goes along with every question until the next one.

`--url` and `--model` choose the model, `--avoid a,b` the apps it doesn't look at, `--remember N` and `--forget SECONDS` how much of the past it keeps, and `--dry yes` is for practising: it says what it would do and does nothing.

`--rules FILE` adds your own words to the rules. `--tips DIR` holds files such as `firefox.md`, and one is read only while that app is in front. `--actions FILE` gives it named actions, which are quicker and surer than clicking:

```json
{"actions": [{"name": "workspace", "args": ["number"], "help": "go to workspace N", "run": ["niri", "msg", "action", "focus-workspace", "{1}"]}]}
```

An argument is a `number`, a `word`, a `text`, a `url` or a choice like `left|right`, with a `?` behind it when it's optional. They're checked and handed to the program as they are, never through a shell. `"ask": true` asks the person every time. Give it only what you'd let a stranger do, because text on a page may still talk the model into it.

## Settings

In `~/.config/ghosthand/config.json`, all optional:

| Key | Default | What it does |
| --- | --- | --- |
| `live_url` | tries the usual ports | The server, up to and including `/v1`. |
| `live_model` | the server's first | Which model to ask for. |
| `live_key_env` | none | The name of an environment variable that holds the key, if the server wants one. Never the key itself. |
| `live_width` | `800` | How wide the picture is that the model gets. |
| `live_coordinates` | `"1000"` | How the model counts: `"1000"` for 0 to 1000 both ways, `"pixels"` for pixels of the picture. `ghosthand live calibrate` finds out. |
| `live_extra` | `{"chat_template_kwargs": {"enable_thinking": false}}` | Extra fields for the request. |
| `live_steps` | `40` | The most looks for one task. |
| `live_minutes` | `5` | The most time for one task. |
| `live_careful` | `false` | Stop before names like delete, send or pay. |
| `live_avoid` | the five above | Apps it doesn't look at when they're in front. |
