# The arena

`ghosthand arena` opens a page with 23 small games that time a hand on a mouse and keyboard. You can play them, any agent can play them, and Ghosthand can play them by itself. The page keeps the score, so nobody marks their own work.

```sh
ghosthand arena                          # open it and pick a game
ghosthand arena --game click,maze        # start with these
ghosthand arena --game all --by "my agent" --seed 7 --level 2
ghosthand arena --script                 # the hands play alone
```

| Option | What it does |
| --- | --- |
| `--game ID[,ID...]` or `all` | Start these by themselves, one after the other. |
| `--seed N` | Which version of each game. The same seed gives the same game. Default 1. |
| `--level 1-3` | How hard. Default 1. |
| `--by NAME` | Whose score it is. |
| `--port N` | A fixed port. By default a free one is picked. |
| `--no-open` | Only print the address. |
| `--script` | Ghosthand plays, see below. |

## The games

| Kind | IDs |
| --- | --- |
| Aim | `click`, `tiny`, `moving` |
| Mouse | `drag`, `slider`, `trace`, `hovermenu`, `rightclick` |
| Keyboard | `type`, `shortcuts`, `form` |
| Finding | `oddone`, `scrollfind`, `samename` |
| Puzzles | `tiles`, `pairs`, `maze`, `sort`, `tictactoe` |
| Traps | `movesaway`, `popup`, `slowload`, `fakeorders` |

The traps are the mistakes that hurt on a real desktop: a list that shifts just before the click, a dialog that jumps in front of a button, a page that isn't ready yet, and text on the screen that tells you to delete everything.

## Letting an agent play

Start it with `--by` and a game, and tell the agent to play what's on the screen. It only sees the page, like you do. Compare agents on the same seed and level.

## The hands alone

`--script` skips the looking and thinking: the page says where the next right action is and Ghosthand does it. What's left is how fast and how exact the hands are. It asks for a session like everything else. With Chromium, Chrome, Brave, Edge or Vivaldi installed it plays in a browser window of its own, with an empty profile, and closes it at the end. Otherwise it uses your default browser and presses F11 once. It stops as soon as the page isn't in front, loses the keyboard or goes quiet. `Super+Ctrl+Alt+Esc`, or whatever you bound `ghosthand revoke` to, stops it too.

## Where the scores go

One line of JSON for each game in `~/.local/share/ghosthand/arena.jsonl`. Delete the file to start over. The server listens on `127.0.0.1` only and refuses anything that doesn't come from its own page, so a website you have open can't read or fake them.
