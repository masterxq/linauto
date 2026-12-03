# linauto

Phone side of the projection protocol used by car head units that are
compatible with Android Auto, for Linux phones. The phone connects to the
car, shows a dedicated car user interface on the car display, receives touch
and key input from the car and exchanges audio with it.

linauto is not affiliated with or endorsed by Google. Android Auto is a
trademark of Google LLC. Head units that only accept phones with a
certificate issued by Google are not supported; the phone identity is a
configurable certificate and key.

## Components

| Crate / directory | Purpose |
|---|---|
| `crates/linauto-protocol` | Protocol core without I/O: framing, TLS over memory buffers, control channel, media, input and sensor channels; a simulated head unit for tests |
| `crates/linauto-session` | Session daemon: transport (USB FunctionFS endpoints or TCP for development), video, audio, microphone, sensors, D-Bus interface `org.linauto.Session1` |
| `crates/linauto-compositor` | Headless Wayland compositor that renders the car user interface and encodes it |
| `crates/linauto-encode` | Video encoders (H.264 constrained baseline); software encoder based on OpenH264 |
| `crates/linauto-ipc` | Messages between session and compositor |
| `crates/linauto-hu-sim` | Simulated head unit listening on TCP, for development |
| `crates/linauto-ident` | Creates the certificate and key that identify the phone |
| `shell/` | Car user interface (QML, Kirigami) |

## Building

    cargo build --release

Requirements: Rust 1.85, OpenSSL, PipeWire and libxkbcommon development
files, a C/C++ compiler (OpenH264 is built from source by the `openh264`
crate). The shell needs Qt 6 (Quick, DBus), Kirigami and layer-shell-qt.

## Configuration

`linauto-session` reads `/etc/linauto/session.toml` and
`~/.config/linauto/session.toml`; see `data/session.toml` for all keys.

## License

GPL-3.0-or-later, see `LICENSE`.

Parts of this project were written with the help of an AI assistant.
