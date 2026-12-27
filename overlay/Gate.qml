pragma Singleton

import QtQuick
import Quickshell
import Quickshell.Io

// Ghosthand's state: the gate and the cursor tag.
//
//   gate   a program asks (`ask`), a card on screen counts down, and nothing moves until you Allow (or the countdown ends, in "notify" mode).
//          Deny, `ghosthand revoke` (bind it to a key) or the overlay going away stops it. "Allow for N min" lets later requests straight in.
//   tag    while a program moves the pointer, an "Agent Control" tag and ring follow the cursor.
//
// Settings come from ~/.config/ghosthand/config.json and only from there (a program asking for the pointer can't change them):
// mode "ask" (default: must be allowed, no answer is a no) | "notify" (a countdown that goes ahead unless you deny) | "off" (no card, the tag
// still shows); countdown (seconds, 2 to 60); grant_minutes (1 to 240); accent (a colour); ui_scale; pill_position ("bottom" or "top").
// Programs talk to this over IPC (`qs -c ghosthand ipc call ghosthand ...`) and stream the pointer as lines in
// $XDG_RUNTIME_DIR/ghosthand/stream: "pos X Y OUTPUT", "begin WHO", "end" (logical pixels). A run that reads the screen in between adds
// "quiet" (the ring alone, calm, so nothing covers what it reads) and "here" (still going, though nothing moved). A conversation has words at
// the ring: "heard TEXT", "step TEXT", "say TEXT", "ask TEXT", "trouble TEXT", and "hush" to clear them.
Singleton {
    id: root

    FileView {
        id: file
        path: (Quickshell.env("XDG_CONFIG_HOME") || (Quickshell.env("HOME") + "/.config")) + "/ghosthand/config.json"
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        adapter: JsonAdapter {
            id: cfg
            property string mode: "ask"
            property int countdown: 8
            property int grant_minutes: 10
            property string accent: ""
            property real ui_scale: 1.0
            property string pill_position: "bottom"
            property bool ring: true
            property bool tag: true
            property bool words: true
            property real words_seconds: 6
            property real words_size: 1.0
        }
    }
    // Optional colours from ~/.config/ghosthand/theme.json: a desktop theme (or you) writes the file and the overlay follows it live, with no
    // restart. Every key is optional and a missing or broken file changes nothing. See docs/configuration.md.
    FileView {
        id: themeFile
        path: (Quickshell.env("XDG_CONFIG_HOME") || (Quickshell.env("HOME") + "/.config")) + "/ghosthand/theme.json"
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        onLoadFailed: error => root.clearTheme()
        adapter: JsonAdapter {
            id: thm
            property string surface: ""
            property string raised: ""
            property string text: ""
            property string muted: ""
            property string text_on_accent: ""
            property string danger: ""
            property string warn: ""
            property string hairline: ""
            property string accent: ""
        }
    }
    function clearTheme(): void { thm.surface = ""; thm.raised = ""; thm.text = ""; thm.muted = ""; thm.text_on_accent = ""; thm.danger = ""; thm.warn = ""; thm.hairline = ""; thm.accent = ""; }
    // A colour from the theme file, or `fallback` when it isn't there or isn't a colour ("#rrggbb", "#aarrggbb" or a name Qt knows).
    function themed(key: string, fallback: color): color {
        const v = thm[key];
        if (!v) return fallback;
        const c = Qt.color(v);
        return c.valid ? c : fallback;
    }
    readonly property bool hasSurface: thm.surface !== "" && Qt.color(thm.surface).valid

    // Empty until the directory is there (the process at the end of this file makes it): a file in a directory that doesn't exist yet can't be
    // watched, and an overlay started at login would never have noticed a session.
    property string runDir: ""

    // A session (`ghosthand session start`): one approval for a stretch of work. The file is written by the program and read here, only to
    // DISPLAY it (the pill with the time left). Whether runs skip the card is decided by the program that checks the same file and the clock.
    FileView {
        id: sessionFile
        path: root.runDir === "" ? "" : root.runDir + "/session.json"
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        // The file is deleted when a session ends (End button, `session end`, a revoke, time up). A FileView keeps what it last read when the
        // file goes away, so say it out loud: no file, no session. Without this the pill stayed up after End.
        onLoadFailed: error => root.clearSession()
        adapter: JsonAdapter {
            id: sess
            property string who: ""
            property string reason: ""
            property string scope: ""
            property real started: 0
            property real expires: 0
            property real idle: 0
            property real last: 0
        }
    }
    readonly property bool sessionOn: sess.expires > 0 && now / 1000 < sess.expires && now / 1000 - sess.last < sess.idle
    readonly property real sessionLeft: Math.max(0, sess.expires - now / 1000)
    readonly property string sessionClock: {
        const s = Math.floor(sessionLeft), h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
        return (h > 0 ? h + ":" + String(m).padStart(2, "0") : m) + ":" + String(r).padStart(2, "0");
    }
    readonly property bool isSessionAsk: detail.indexOf("session") === 0

    // the pill: a session, or the reminder that always allow is paused
    readonly property bool pillOn: sessionOn || paused
    readonly property bool pillWarns: sessionEnding || !sessionOn

    function sessionScope(): string { return sess.scope; }
    function sessionWho(): string { return sess.who; }
    // the last minute: the pill turns amber so the end of a session is never a surprise
    readonly property bool sessionEnding: sessionOn && sessionLeft < 60
    Process { id: endSession; command: ["ghosthand", "session", "end"] }
    function endTheSession(): void {
        clearSession();   // the pill goes at once; the file is removed a moment later by the program
        endSession.running = true;
    }
    function clearSession(): void { sess.who = ""; sess.reason = ""; sess.scope = ""; sess.started = 0; sess.expires = 0; sess.idle = 0; sess.last = 0; }

    // While the gate is off, a revoke writes this file: requests show the card again until you resume it (on the card, the pill, or by deleting
    // the file). Without that the next request would go straight back in. It is in the runtime directory, so it never outlives your login.
    FileView {
        id: pausedFile
        path: root.runDir === "" ? "" : root.runDir + "/paused"
        watchChanges: true
        printErrors: false
        onFileChanged: reload()
        onLoaded: root.pauseSeen = true
        onLoadFailed: error => root.pauseSeen = false
    }
    property bool pauseSeen: false
    // A watch can miss a file that comes and goes, so read it again when it matters: at every request, and while paused.
    function checkPause(): void { pausedFile.reload(); pausedFile.waitForJob(); }
    Timer { interval: 1500; repeat: true; running: root.paused; onTriggered: pausedFile.reload() }
    readonly property bool paused: configMode === "off" && pauseSeen
    Process { id: removePause; command: ["rm", "-f", pausedFile.path] }
    function resume(): void { pauseSeen = false; removePause.running = true; }
    // "Resume always allow" on the card: this request goes ahead too.
    function resumeAndAllow(): void { resume(); allow(0); }

    readonly property string configMode: cfg && ["ask", "notify", "off"].includes(cfg.mode) ? cfg.mode : "ask"
    readonly property string mode: paused ? "ask" : configMode
    readonly property int countdownSeconds: Math.max(2, Math.min(60, cfg ? cfg.countdown : 8))
    readonly property int grantMinutes: Math.max(1, Math.min(240, cfg ? cfg.grant_minutes : 10))
    // the accent: config.json (your explicit choice) wins, then the theme file, then the default
    readonly property color accent: cfg && cfg.accent ? cfg.accent : themed("accent", "#3de0ff")
    readonly property bool pillOnTop: cfg && cfg.pill_position === "top"
    readonly property real uiScale: cfg && cfg.ui_scale ? cfg.ui_scale : 1.0

    property string phase: "idle"     // idle | asking | active
    property string decision: ""      // "" while asking; then allowed | denied | timeout | revoked
    property string who: "Agent"
    property string reason: ""
    property string scope: "mouse"       // what is being asked for: "mouse", "keyboard" or "mouse and keyboard"
    property string detail: ""           // what the keyboard will do, shown on the card ("type: git status")
    property double deadline: 0
    property double countdownMs: 8000
    property double grantedUntil: 0       // a standing "Allow for N min" for the mouse
    property double grantedKeysUntil: 0   // and, separately, for the keyboard: allowing the mouse never lets anything type
    property double now: Date.now()
    property double lastSeen: 0
    property real cx: -1
    property real cy: -1
    property bool placed: false          // false until the first position of a run is drawn, so the ring appears there instead of flying in
    property string outputName: ""
    property double toastUntil: 0

    readonly property real secondsLeft: Math.max(0, (deadline - now) / 1000)
    readonly property real fraction: phase === "asking" ? Math.max(0, Math.min(1, (deadline - now) / Math.max(1, countdownMs))) : 0
    function covered(sc: string): bool {
        const t = Date.now();
        return (sc.indexOf("mouse") < 0 || t < grantedUntil) && (sc.indexOf("keyboard") < 0 || t < grantedKeysUntil);
    }
    // The tag shows while a program is driving and its last position is fresh (a program that died never leaves it behind).
    readonly property bool tagShown: phase === "active" && cx >= 0 && now - lastSeen < (quiet ? 10000 : 3500)
    property bool quiet: false
    readonly property bool ringOn: !cfg || cfg.ring
    readonly property bool tagOn: (!cfg || cfg.tag) && !quiet
    // The words at the ring, how long they stay (longer ones longer), and whether they're wanted.
    property string wordsKind: ""
    property string wordsText: ""
    property double wordsUntil: 0
    readonly property real wordsSize: Math.max(0.7, Math.min(2, cfg && cfg.words_size ? cfg.words_size : 1))
    readonly property bool wordsOn: (!cfg || cfg.words) && wordsText !== "" && now < wordsUntil
    function setWords(kind: string, text: string): void {
        // an answer stays up when it only goes on working or hears something short; a question stays until it's settled
        const kept = Date.now() < wordsUntil;
        if (kept && wordsKind === "ask" && kind !== "hush" && kind !== "say" && kind !== "trouble") return;
        if (kept && kind === "step" && (wordsKind === "say" || wordsKind === "trouble")) return;
        wordsKind = kind === "hush" ? "" : kind;
        wordsText = kind === "hush" ? "" : text.slice(0, 400);
        const least = Math.max(1, Math.min(60, cfg && cfg.words_seconds ? cfg.words_seconds : 6));
        now = Date.now();
        wordsUntil = now + 1000 * (kind === "ask" ? 60 : kind === "heard" || kind === "step" ? 3 : Math.max(least, Math.min(30, text.length * 0.07)));
    }
    readonly property bool cardShown: phase === "asking" || now < toastUntil

    Timer {
        interval: 100
        running: root.phase !== "idle" || root.toastUntil > root.now || root.sessionOn
        repeat: true
        onTriggered: {
            root.now = Date.now();
            if (root.phase === "asking" && root.now >= root.deadline) {
                // The countdown ended: "ask" mode takes silence for a no, "notify" mode goes ahead.
                if (root.mode === "notify") root.allow(0);
                else { root.decision = "timeout"; root.phase = "idle"; }
            }
        }
    }

    function reset(): void { placed = false; quiet = false; cx = -1; cy = -1; lastSeen = 0; wordsKind = ""; wordsText = ""; }

    // A program asks to take the pointer (and perhaps the keyboard: `sc`, with `what` it will type or press). Returns "allowed" (a standing grant, or the gate is off) or "asking" (poll `status`).
    // A client can ask for a longer wait than the setting, never a shorter one.
    function ask(name: string, why: string, seconds: int, sc: string, what: string): string {
        who = name || "Agent";
        reason = why || "";
        scope = sc || "mouse";
        detail = what || "";
        reset();
        if (configMode === "off") checkPause();
        if (mode === "off" || covered(scope)) {
            decision = "allowed";
            phase = "active";
            toastUntil = Date.now() + 2800;
            now = Date.now();
            return "allowed";
        }
        countdownMs = Math.max(countdownSeconds, Math.min(120, seconds)) * 1000;
        decision = "";
        phase = "asking";
        now = Date.now();
        deadline = now + countdownMs;
        return "asking";
    }

    // Allow: `minutes` > 0 also grants the next minutes, so the program isn't asked again.
    function allow(minutes: int): void {
        if (phase !== "asking") return;
        decision = "allowed";
        phase = "active";
        now = Date.now();
        if (minutes > 0) {
            if (scope.indexOf("mouse") >= 0) grantedUntil = now + minutes * 60000;
            if (scope.indexOf("keyboard") >= 0) grantedKeysUntil = now + minutes * 60000;
        }
    }

    function deny(): void {
        if (phase === "asking") { decision = "denied"; phase = "idle"; }
    }

    // Take the pointer back at any time: stops a running program (it sees "revoked"), ends a grant, closes the card.
    function revoke(): void {
        if (configMode === "off") pauseSeen = true; // the program writes the file; this is so nothing slips in before it is read
        if (phase === "idle" && grantedUntil === 0 && grantedKeysUntil === 0) return;
        decision = "revoked";
        phase = "idle";
        grantedUntil = 0;
        grantedKeysUntil = 0;
        toastUntil = 0;
        reset();
    }

    function begin(name: string): void {
        if (decision !== "allowed" && !sessionOn) return; // only after an allowed ask, or in a session
        who = name || who;
        phase = "active";
    }

    function end(): void {
        if (phase === "active") phase = "idle";
        toastUntil = Math.min(toastUntil, Date.now() + 600);
        reset();
    }

    function status(): string {
        if (phase === "asking") return "asking";
        if (phase === "active") return "active";
        return decision === "" ? "idle" : decision;
    }

    function line(text: string): void {
        const p = text.trim().split(" ");
        if (p[0] === "pos" && p.length >= 3) {
            cx = parseFloat(p[1]); cy = parseFloat(p[2]);
            if (p[3]) outputName = p[3];
            lastSeen = Date.now();
            now = lastSeen;
            if (!placed) Qt.callLater(() => { if (root.cx >= 0) root.placed = true; });
        } else if (p[0] === "begin") begin(p.slice(1).join(" "));
        else if (p[0] === "quiet") quiet = true;
        else if (p[0] === "here") lastSeen = Date.now();
        else if (["heard", "step", "say", "ask", "trouble", "hush"].includes(p[0])) setWords(p[0], p.slice(1).join(" "));
        else if (p[0] === "end") end();
    }

    // The position stream: a plain file we follow, so every pointer step costs the program one write.
    Process {
        running: true
        command: ["sh", "-c", "d=\"${XDG_RUNTIME_DIR:-/tmp}/ghosthand\"; mkdir -p \"$d\"; f=\"$d/stream\"; : >> \"$f\"; echo \"dir $d\"; exec tail -n0 -F \"$f\" 2>/dev/null"]
        stdout: SplitParser { onRead: data => data.startsWith("dir /") ? root.runDir = data.slice(4) : root.line(data) }
    }
}
