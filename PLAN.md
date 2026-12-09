# Laminar Terrace — plan

A headless, tiny replacement for the Elgato Stream Deck app, for the sole job of
turning Stream Deck Pedal presses into keyboard events on macOS.

## 1. Talking to the pedal

Findings on this Mac:

| Property          | Value                                |
| ----------------- | ------------------------------------ |
| Product           | `Stream Deck Pedal`                  |
| Vendor ID         | `0x0fd9` (Elgato)                    |
| Product ID        | `0x0086`                             |
| Interface         | HID, usage page `0x0C`, usage `0x01` |
| Input report size | 8 bytes                              |

- The pedal is a plain HID device, so no driver is needed. We read it with
  `IOHIDManager`, matched on the vendor and product IDs so no other HID
  devices are enumerated. Plugging, unplugging and reports arrive as run loop
  callbacks, so nothing polls. The one exception: a pedal that is present but
  held by another app is retried every second until it opens.
- The Stream Deck app opens the device **exclusively**. While it runs, we get
  `exclusive access and device already open`. Quit it to test, and uninstall
  it or disable it at login when we switch over.
- **Verified** report layout, a single interface with 8-byte input reports:
  `[0x01, 0x00, 0x03, 0x00, left, center, right, 0x00]`. Each pedal byte is `1`
  when pressed and `0` when released. Reports are sent **only on state change**;
  holding a pedal sends nothing more until release. We diff each report against
  the previous one to get down and up edges. Byte 2 (`0x03`) is the key count.
  Captured sample (left, center, right, then center held for a few seconds):
  ```
  01 00 03 00 01 00 00 00   left down
  01 00 03 00 00 00 00 00   left up
  01 00 03 00 00 01 00 00   center down
  01 00 03 00 00 00 00 00   center up
  01 00 03 00 00 00 01 00   right down
  01 00 03 00 00 00 00 00   right up
  01 00 03 00 00 01 00 00   center down (held)
  01 00 03 00 00 00 00 00   center up
  ```
- Reading did not need the Input Monitoring permission when run from the
  terminal. Re-check this once the binary runs under launchd.
- Hot-plug: on a read error or disconnect, close the device and retry opening
  it with backoff. Release any held synthetic keys first so nothing stays stuck.

## 2. Emitting keystrokes

- We use `CGEventCreateKeyboardEvent` and `CGEventPost` (`objc2-core-graphics`)
  with a full physical sequence. Each modifier goes down in turn, with cumulative
  flags. The key goes down next, carrying its implicit flags (F-keys and arrows
  include `fn` and numpad). Release runs in reverse order. Apps that watch for
  hotkeys therefore see what a real keyboard would send.
- This requires the Accessibility permission for the binary, or for the
  terminal while developing.
- Holds send one key-down and one key-up, with no auto-repeat by default.

## 3. Configuration

Location: `~/.config/laminar-terrace/config.toml`

```toml
# Optional global default
hold_threshold_ms = 250

[pedal.left]
press = "cmd+shift+4" # fires once, on pedal down

[pedal.center]
hold = "shift+alt+d" # key down while pedal held (PTT dictation)

[pedal.right]
press = "cmd+z" # tap: fires on release if released before threshold
hold = "f13" # held: starts once threshold passes, ends on release
hold_threshold_ms = 300 # per-pedal override
```

Semantics per pedal:

| Config           | Pedal down  | Threshold elapses       | Pedal up                                         |
| ---------------- | ----------- | ----------------------- | ------------------------------------------------ |
| `press` only     | send combo  | —                       | —                                                |
| `hold` only      | key(s) down | —                       | key(s) up                                        |
| `press` + `hold` | start timer | key(s) down (hold mode) | before threshold: send `press`; after: key(s) up |

Per-app profiles override the base pedals when the frontmost app matches by
bundle ID or app name. A pedal missing from a profile falls back to the base config.

```toml
[[profile]]
apps = ["com.tinyspeck.slackmacgap"]
[profile.pedal.left]
press = "cmd+k"
```

The frontmost app is resolved at **pedal-down** time, and the resolved action
stays fixed until that pedal is released. This prevents a stuck key if focus
changes mid-hold.

The config is hot-reloaded on file change (via kqueue, debounced). An invalid
config logs an error and keeps the last good config. A reload never interrupts
an in-flight hold.

Actions are modeled as an enum (`Action::Keyboard { keys }`, with room for more
later), so `press` and `hold` can later accept non-keyboard actions such as
running a shell command or opening a URL.

## 4. Architecture

```
HID reader thread ──(PedalEvent{pedal, down/up})──▶ state machine ──▶ key emitter
                                 timer (threshold) ─┘
```

- Single binary with a small event loop that uses `std::sync::mpsc` and
  `recv_timeout` for thresholds. No async runtime is needed.
- Per-pedal state machine (`engine.rs`, pure with injected time): `Idle`,
  `Down`, `Pending(deadline)`, and `Holding`.
- Frontmost app: `NSWorkspace.frontmostApplication` only updates when the main
  run loop runs. We spin the main run loop once without blocking (about 0.3 ms)
  before reading it, and only when profiles exist.
- One kqueue thread watches the config file (following symlinks) and its
  directory, and receives SIGINT, SIGTERM and SIGHUP. It sleeps until one of
  them fires.
- On shutdown (SIGINT/SIGTERM/SIGHUP) or device loss, release all held keys.
- Run at login through a launchd LaunchAgent plist (`laminar-terrace install`).
  The agent runs a copy of the binary in `~/Applications/Laminar
  Terrace.app`: Login Items and the background-item notification name an
  agent after its executable's file name, and Accessibility lists apps by
  bundle name, so all three read "Laminar Terrace". Opening the app by hand
  exits immediately. When the build changes, `install` clears the old
  permission record with `tccutil`; otherwise macOS silently keeps refusing
  the new build under the same bundle ID instead of asking again.
- `run` re-executes itself with `MallocSpaceEfficient=1`. Posting the first
  keystroke makes Core Graphics load keyboard layout data and churn the heap;
  the space-efficient allocator leaves about 1 MB less of it resident.
- Command-line parsing is hand-written (`cli.rs`); clap made up about a third
  of the binary.
- Measured: about 2.5 MB physical footprint at startup, about 3.6 MB once
  keystrokes have been sent, 4 threads, a 922 KB binary, and no idle wakeups
  in release builds.

## 5. Milestones

1. ✅ Probe: confirm the report format.
2. ✅ Pedal reader with edge detection and auto-reconnect.
3. ✅ Config parsing (`serde` + `toml`) and key-combo parser.
4. ✅ Key emitter and the press/hold/tap-hold state machine.
5. ✅ Per-app profiles.
6. ✅ Config hot-reload.
7. ✅ `install`/`uninstall` LaunchAgent subcommands and logging.
8. ✅ `debug` TUI (dry run by default; `--send` or `s` to go live).
9. Switch over: install the binary, grant Accessibility, and disable the Stream
   Deck app at login.
10. Verify sleep/wake and unplug/replug against real hardware.

## Ideas for later

- More action types: shell command, open URL, or a key sequence.
- Configurable auto-repeat for holds.
- Double-tap bindings.
