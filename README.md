# Laminar Terrace

A tiny, headless replacement for the Elgato Stream Deck app, for one job:
turning [Stream Deck Pedal] presses into keystrokes on macOS.

The Stream Deck app uses 350 MB or more of RAM to do this. Laminar Terrace uses
about 4 MB and stays idle until a pedal moves.

Website: <https://markjaquith.github.io/laminar-terrace/>

[Stream Deck Pedal]: https://www.elgato.com/stream-deck-pedal

## Install

```sh
cargo install --path .
laminar-terrace install   # start now and at login (installs Laminar Terrace.app)
```

Then:

1. Uninstall the Stream Deck app. If the pedal is all you used it for, you
   don't need it anymore. It opens the pedal exclusively, so only one app can
   use the pedal at a time. If you keep it, at least quit it and turn off its
   launch at login.
2. Grant **Accessibility** permission to **Laminar Terrace** in System
   Settings → Privacy & Security → Accessibility. It needs this to send
   keystrokes.

`install` puts a copy of the binary in `~/Applications/Laminar Terrace.app`
and runs that at login, so macOS shows it as "Laminar Terrace" in Login Items
and Accessibility. After upgrading, run `laminar-terrace install` again to
update the copy. macOS ties the permission to the exact build, so when the
binary changed, `install` clears the old grant and macOS asks again.

Logs go to `~/Library/Logs/laminar-terrace.log`. Run
`laminar-terrace uninstall` to stop the agent and remove it and the app.

## Configure

Put your config at `~/.config/laminar-terrace/config.toml`. Changes are picked
up automatically. If an edit is invalid, the last good config stays in use.

```toml
# How long a pedal must stay down to count as a hold, when it has both
# `press` and `hold`. The default is 250.
hold_threshold_ms = 250

[pedal.center]
hold = "shift+alt+d" # held for as long as the pedal is down

[pedal.left]
press = "cmd+shift+4" # sent once, on pedal down

[pedal.right]
press = "cmd+z" # tap: sent once, on release
hold = "f13" # hold: starts once the threshold passes
hold_threshold_ms = 300

# Per-app overrides, matched by bundle ID or app name. A pedal the profile
# doesn't mention uses the base binding. An empty table disables the pedal.
[[profile]]
name = "Slack"
apps = ["com.tinyspeck.slackmacgap"]
[profile.pedal.left]
press = "cmd+k"
```

| Binding            | Pedal down     | Pedal up                                                                     |
| ------------------ | -------------- | ---------------------------------------------------------------------------- |
| `press`            | sends once     | nothing                                                                      |
| `hold`             | keys down      | keys up                                                                      |
| `press` and `hold` | starts a timer | before the threshold, sends `press` once; after it, releases the `hold` keys |

If the threshold passes while the pedal is still down, the `hold` keys go down.

The frontmost app is checked when a pedal goes down. That pedal's action
doesn't change until you release it.

**Key names:** use modifiers `cmd`, `ctrl`, `alt`/`opt`, `shift`, and `fn`,
joined with `+` to a key. Keys include `a`–`z`, `0`–`9`, `f1`–`f20`, `space`,
`return`, `tab`, `escape`, `delete`, `forward_delete`, arrow keys (`left`,
`right`, `up`, `down`), `home`, `end`, `page_up`, `page_down`, and punctuation
such as `minus` and `comma`. A combo of modifiers alone, such as `cmd`, also
works.

## Commands

| Command                     | What it does                                                                                                                       |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------------------------- |
| `laminar-terrace`           | Run the driver in the foreground (same as `run`).                                                                                  |
| `laminar-terrace debug`     | Live TUI: pedal state, resolved bindings, and every keystroke it would send. It's a dry run unless you pass `--send` or press `s`. |
| `laminar-terrace check`     | Validate the config and print the bindings.                                                                                        |
| `laminar-terrace probe`     | Dump raw HID reports from the pedal.                                                                                               |
| `laminar-terrace install`   | Install the app and start it now and at login.                                                                                     |
| `laminar-terrace uninstall` | Stop the agent and remove it and the app.                                                                                          |

Every command accepts `-c/--config <path>`.

Only one process can open the pedal at a time. Stop the agent
(`laminar-terrace uninstall`) before you run `debug` or `probe`.

## Development

Tooling is managed with [mise](https://mise.jdx.dev). Git hooks come from
[hk](https://hk.jdx.dev).

```sh
mise install
hk install        # pre-commit: format; pre-push: clippy, formatting, tests
hk check --all
cargo test
```
