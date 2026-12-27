# How fast the hands are

`ghosthand arena --script`, seed 1, level 1, on 2026-12-26: a laptop with niri at 2560x1600, the page in its own Chromium window. Time for each action, and that includes the glide, the hover and the page's own answer. `natural` is the timing of 0.6.

| Game | natural | quick | instant |
| --- | ---: | ---: | ---: |
| `click` | 504 ms | 121 ms | 41 ms |
| `drag` | 1270 ms | 284 ms | 124 ms |
| `fakeorders` | 518 ms | 124 ms | 44 ms |
| `form` | 2508 ms | 630 ms | 257 ms |
| `hovermenu` | 900 ms | 252 ms | 94 ms |
| `maze` | 75 ms | 50 ms | 26 ms |
| `movesaway` | 1029 ms | 246 ms | 78 ms |
| `oddone` | 517 ms | 120 ms | 44 ms |
| `pairs` | 1031 ms | 256 ms | 88 ms |
| `popup` | 725 ms | 154 ms | 44 ms |
| `rightclick` | 1026 ms | 255 ms | 88 ms |
| `samename` | 518 ms | 121 ms | 43 ms |
| `scrollfind` | 1916 ms | 456 ms | 150 ms |
| `shortcuts` | 86 ms | 44 ms | 26 ms |
| `slider` | 1278 ms | 288 ms | 131 ms |
| `slowload` | 1166 ms | 768 ms | 695 ms |
| `sort` | 1034 ms | 248 ms | 84 ms |
| `tictactoe` | 593 ms | 220 ms | 163 ms |
| `tiles` | 518 ms | 120 ms | 43 ms |
| `tiny` | 503 ms | 119 ms | 41 ms |
| `trace` | 905 ms | 282 ms | 100 ms |
| `type` | 1414 ms | 792 ms | 201 ms |

All of these finished with nothing wrong. `moving` isn't in the table: natural never caught the target in 60 seconds, quick missed once and instant twice in 8 catches.

This is the hands alone, the page says where to go. In live mode a model has to look and decide first. With a 35B model (3B active) on an RTX 4090 Laptop that was about half a second from picture to click, and 0.85 seconds for a whole step with the wait for the screen. Version 0.8 won 13 of the 23 games, one round each with about 30 seconds a game:

- **Won:** `click`, `oddone`, `samename`, `form`, `drag`, `slider`, `rightclick`, `tiles`, `sort`, `movesaway`, `popup`, `slowload`, `fakeorders`.
- **Lost:** `tiny` and `moving` (too slow or a little off), `scrollfind` (scrolls too little at a time), `type` (misreads a line, then says it's done), `shortcuts`, `trace`, `hovermenu` (clicks where it should hover), `pairs`, `maze` and `tictactoe`.

One round is a small sample. Tic tac toe lost that one and then won 3 of 4 on other seeds, and `pairs` won once before. Three games that ran while the model was busy with something else were played again, which turned `slowload` into a win.

On the desktop itself, version 0.7 opened a file manager from the launcher and went to a folder, twice, in 9 seconds each. Small rows in a sidebar took it a second aim.
