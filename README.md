# typev

A small Vietnamese keyboard for Windows, written in Rust. It can switch itself
off completely in the apps you choose, such as games.

## Features

- Telex and VNI typing, with traditional (hòa) or modern (hoà) tone position
- An off list: typev removes its keyboard and mouse hooks while a listed app is
  in front, and restores them when you switch away
- Ctrl+Shift turns Vietnamese on and off
- Leaves words that cannot be Vietnamese, such as `windows` and `class`, alone
- Gives back English words such as `test` and `keep` when the word ends (can be
  turned off)
- Light and dark settings window
- Updates itself from GitHub releases (can be turned off)

## Install

Download `typev-setup.exe` from the
[latest release](https://github.com/hiphuctoday/typev/releases/latest) and run it. It installs for
your user only and does not need administrator rights.

The installer is not code-signed yet, so Windows SmartScreen may warn about it.

## Good to know

- Apps running as administrator only get Vietnamese if typev runs as
  administrator too. This is a Windows rule.
- Ctrl+Shift does nothing inside an app on the off list, because the hook is gone.
- typev makes no promise about how any game's anti-cheat reacts to it.
- Settings are stored in `%APPDATA%\typev\config.toml`.
- With automatic updates on, typev asks GitHub for the latest release every few
  hours. It sends nothing else, and it never records what you type.

## Build

```powershell
cargo build --release
```

The installer needs [Inno Setup 6](https://jrsoftware.org/isinfo.php):

```powershell
iscc installer\typev.iss
```

To release, set the version in `Cargo.toml`, then push a tag with the same
version, such as `v0.1.0`.

## Roadmap

See [ROADMAP.md](ROADMAP.md) for what is planned, and vote on the issues there.

## License

[MIT](LICENSE)
