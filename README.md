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
| `crates/linauto-session` | Session service of the user: transport (USB endpoints from `linauto-usbd`, TCP for development), video, audio, microphone, sensors, D-Bus interface `org.linauto.Session1` |
| `crates/linauto-usbd` | System service: answers the accessory mode requests of the car in the USB gadget of the system, binds the accessory gadget and hands its endpoints to the session |
| `crates/linauto-compositor` | Headless Wayland compositor that renders the car user interface and encodes it; D-Bus interface `org.linauto.Car1` |
| `crates/linauto-encode` | Video encoders (H.264 constrained baseline): V4L2 memory-to-memory hardware encoders, OpenH264; RGB to NV12 conversion on a V4L2 memory-to-memory converter or the CPU |
| `crates/linauto-ipc` | Messages between session, compositor and gadget service |
| `crates/linauto-hu-sim` | Simulated head unit on TCP or USB (host side of accessory mode), for development |
| `crates/linauto-ident` | Creates the certificate and key that identify the phone |
| `crates/linauto-capture` | Recording of car connections (`[capture]` in both configurations) and the tool `linauto-capture` that prints a recording (`dump`) or condenses it (`summary`) |
| `shell/` | Car user interface (QML, Kirigami) |

## Building

    cargo build --release
    cmake -S shell -B build-shell && cmake --build build-shell

Requirements: Rust 1.85, OpenSSL, PipeWire, pixman and libxkbcommon
development files, a C/C++ compiler (OpenH264 is built from source by the
`openh264` crate). The shell needs Qt 6 (Quick, DBus), Kirigami and
layer-shell-qt. `debian/build.sh` builds the Debian packages in a container.

Build option `moblix` (Cargo feature of `linauto-compositor`, CMake option
`MOBLIX` of the shell): the compositor offers `kde_back_navigation_v1`, so
that back from the car reaches applications that report where it has an
effect.

## System requirements

- Kernel: configfs USB gadget with FunctionFS (`CONFIG_USB_CONFIGFS_F_FS`)
  and a USB device controller; a configfs gadget of the system that
  `linauto-usbd` can extend (it unbinds and binds it once at start).
- Units: `linauto-usbd.service` (system), `linauto-session.service` (user,
  graphical session).
- Hardware video (optional, used when present): a V4L2 memory-to-memory
  H.264 encoder taking NV12 or NV12M. With a V4L2 memory-to-memory
  converter from XRGB8888 (`XR24`) to NV12M or NV12 next to it, the
  compositor draws into a DMA-BUF (system DMA heap, else a memfd through
  `/dev/udmabuf`) that the converter reads, and the encoder imports the
  converter's buffers: no conversion or copy on the CPU. Otherwise the CPU
  converts. The pictures use the Y'CbCr encoding the encoder signals in the
  stream (BT.601 limited range is requested).

## Configuration

`linauto-session` reads `/etc/linauto/session.toml` and
`~/.config/linauto/session.toml`; see `data/session.toml` for all keys.
The phone identity is created on first start. `linauto-usbd` reads
`/etc/linauto/usbd.toml` and `/etc/linauto/usbd.d/*.toml`; see
`data/usbd.toml`.

With `[capture] enabled = true` the session records every car connection
in a directory of its own (messages in plain text after decryption with
monotonic time stamps, the start of the video stream, the certificates of
the car) and `linauto-usbd` every control request of the car; nothing
leaves the phone. `linauto-capture summary <directory>` shows how far a
connection got, the car, its services and how it ended;
`linauto-capture dump <directory>` prints every message decoded.

## License

GPL-3.0-or-later, see `LICENSE`.

Parts of this project were written with the help of an AI assistant.
