# linauto

Phone side of the projection protocol used by car head units that are
compatible with Android Auto, for Linux phones. The phone connects to the
car, shows a dedicated car user interface on the car display, receives touch
and key input from the car and exchanges audio with it.

linauto is not affiliated with or endorsed by Google. Android Auto is a
trademark of Google LLC. The phone identifies itself with a self-signed
identity that linauto creates on the phone. Head units that only accept
phones with a certificate issued by Google are not supported.

## Status and disclaimer

linauto is highly experimental. So far it has been tried with two cars:
one accepts the self-signed identity, the other does not.

The interfaces are not finished: the application interface
`org.linauto.CarApp1` with `liblinauto-car`, the other D-Bus interfaces and
the configuration keys can still change substantially, without
compatibility to earlier versions.

It is not known whether linauto can harm a head unit, a car or a phone in
any way. Any use is entirely at your own risk. Do not let the phone or the
car display distract you while driving. linauto comes without any warranty
and without any liability of its authors, as far as the law permits; see
sections 15 and 16 of the GPL (`LICENSE`).

## Components

| Crate / directory | Purpose |
|---|---|
| `crates/linauto-protocol` | Protocol core without I/O: framing, TLS over memory buffers, control channel, media, input and sensor channels; a simulated head unit for tests |
| `crates/linauto-session` | Session service of the user: transport (USB endpoints from `linauto-usbd`, the Wi-Fi of a car without a cable, TCP for development, a local TCP port for a relay), video, audio, microphone, sensors, turns in the instrument cluster, calls on displays of the car, D-Bus interfaces `org.linauto.Session1`, `org.linauto.Vehicle1` and `org.linauto.Navigation1` |
| `crates/linauto-usbd` | System service: answers the accessory mode requests of the car in the USB gadget of the system, binds the accessory gadget and hands its endpoints to the session |
| `crates/linauto-compositor` | Headless Wayland compositor that renders the car user interface and encodes it; D-Bus interface `org.linauto.Car1` |
| `crates/linauto-encode` | Video encoders (H.264 constrained baseline): V4L2 memory-to-memory hardware encoders, OpenH264; RGB to NV12 conversion on a V4L2 memory-to-memory converter or the CPU |
| `crates/linauto-ipc` | Messages between session, compositor and gadget service |
| `crates/linauto-hu-sim` | Simulated head unit on TCP or USB (host side of accessory mode), for development |
| `crates/linauto-ident` | Creates the certificate and key that identify the phone |
| `crates/linauto-capture` | Recording of car connections (`[capture]` in both configurations) and the tool `linauto-capture` that prints a recording (`dump`) or condenses it (`summary`) |
| `ui/` | `linauto-ui`, the car user interface (Qt Quick, KDE Frameworks), its data sources, the settings module "Car" for Plasma, and `linauto-app-check` |
| `speech/` | Speech output: service `org.linauto.Speech1` that speaks with voices installed on the phone |
| `car/` | `liblinauto-car`, the application side of `org.linauto.CarApp1` for Qt applications, and the example application `linauto-car-demo` |
| `data/dbus/` | D-Bus descriptions of the interfaces for applications |

## Building

    cargo build --release
    cmake -S ui -B build-ui && cmake --build build-ui

Requirements: Rust 1.85, OpenSSL, PipeWire, pixman, GBM and libxkbcommon
development files, a C/C++ compiler (OpenH264 is built from source by the
`openh264` crate). The user interface needs Qt 6.6 (Quick, DBus), KDE
Frameworks 6.8 (I18n, Config, People, KCMUtils, CoreAddons, Kirigami at run
time), extra-cmake-modules and layer-shell-qt. `debian/build.sh` builds the
Debian packages in a container.

Systems whose sound server is PulseAudio: build `linauto-session` with
`--no-default-features --features pulseaudio`. PipeWire is then not needed;
`pactl` and `parec` are needed at run time. The car gets the audio channels,
but no microphone.

Build option `tuxling` (Cargo feature of `linauto-compositor`, CMake option
`TUXLING` of the user interface): the compositor offers
`kde_back_navigation_v1`, so that back from the car reaches applications
that report where it has an effect.

## Car user interface

![Start screen](docs/images/ui-home.png)

`linauto-ui` shows a start screen (what is playing, notifications, frequent
contacts), phone (recent calls, frequent contacts, contacts, keypad; calls
through ModemManager, the call audio stays on the phone), messages (one
place for the messenger the user chose: SMS of the Spacebar service or a
messaging application, the others one tap away; replies with prepared
texts), notifications of applications, media (MPRIS players) and settings (colours
following the car's night mode or fixed, language, "do not disturb",
reading aloud, what the car display shows). What the car display shows of
notifications, messages and calls is part of Plasma's notification settings
(globally and per application, as for the lock screen). With the packages
for speech installed it takes voice commands and dictation in German and
English and reads messages aloud, all on the phone; a page in the settings
module "Car" practises the commands. Applications show
their own screens in the car through `org.linauto.CarApp1`: they describe
lists, grids, panes, conversations and search as data, and `linauto-ui`
draws them (developer documentation: [docs/car-apps/](docs/car-apps/README.md)).
Other applications enabled for the car can be shown by projecting their
window. How it works: [docs/architecture.md](docs/architecture.md).

Navigation applications read what the car measures (position, speed, gear,
lights and more, as far as the car offers it) and show their turns in its
instrument cluster: [docs/navigation-apps/](docs/navigation-apps/README.md).

![SMS at night](docs/images/ui-messages-night.png)

## System requirements

- Kernel: configfs USB gadget with FunctionFS (`CONFIG_USB_CONFIGFS_F_FS`)
  and a USB device controller; a configfs gadget of the system that
  `linauto-usbd` can extend (it unbinds and binds it once at start).
- Units: `linauto-usbd.service` (system), `linauto-session.service` (user,
  graphical session).
- Rendering: with a DRM render node and EGL/GLES (Mesa), the compositor
  renders with GLES and offers clients linux-dmabuf with linear 8-bit
  buffers, so that applications draw with the GPU; a buffer takes effect
  once the client's rendering into it has finished. Without a render node
  (or with `--renderer pixman`) it renders with Pixman and clients render
  in software.
- Hardware video (optional, used when present): a V4L2 memory-to-memory
  H.264 encoder taking NV12 or NV12M. With a V4L2 memory-to-memory
  converter from XRGB8888 (`XR24`) to NV12M or NV12 next to it, the
  converter reads the rendered picture as a DMA-BUF (GPU: a linear GBM
  buffer; Pixman: the system DMA heap, else a memfd through `/dev/udmabuf`)
  and the encoder imports the converter's buffers: no conversion or copy on
  the CPU. A client buffer (XRGB8888 or ARGB8888) that alone covers the
  whole picture goes to the converter without composition. Without such a
  converter and with GLES rendering, the GPU converts the rendered picture
  into NV12 buffers (linear GBM buffers in the encoder's layout) that the
  encoder imports. Otherwise the CPU converts (the GPU picture is read back
  first). The pictures use the
  Y'CbCr encoding the encoder signals in the stream (BT.601 limited range is
  requested).
- The compositor and its clients stay running between cars
  (`video.resident`); the encoder devices are only open during a car
  session. The compositor starts the car user interface again when it
  ends or stops answering, and in safe mode after repeated crashes
  ([docs/architecture.md](docs/architecture.md)).
- A car that sends nothing for 10 s ends the session and the phone leaves
  accessory mode, so that the car enumerates it again. After two
  connections in a row that ended before the car described its services (a
  head unit whose Android Auto software has stopped and stays silent, or one
  with a protocol version the phone does not speak), the phone stays
  connected until the car speaks or closes the connection (restart of the
  head unit, unplugging) instead of leaving accessory mode again. Sleep is
  only blocked once the car has sent something.

- Phone calls: BlueZ with a hands-free audio gateway (for example the
  one of PipeWire). The session pairs and connects the Bluetooth of a car
  that offers it over the car connection; without it, pair the car by hand.
- Cars without a cable: BlueZ and NetworkManager. The car has to be
  paired over Bluetooth (a first connection over USB does that); the
  session then joins the Wi-Fi of the car while it is connected. A phone
  with one Wi-Fi interface leaves its own network for that time.

## Configuration

`linauto-session` reads `/etc/linauto/session.toml` and
`~/.config/linauto/session.toml`; see `data/session.toml` for all keys.
The phone identity is created on first start. At each connection, a complete
system identity (`phone.crt` and `phone.key` in `/usr/share/linauto/identity/`)
takes precedence over the configured pair. Removing it restores the configured
identity on the next connection. `linauto-usbd` reads
`/etc/linauto/usbd.toml` and `/etc/linauto/usbd.d/*.toml`; see
`data/usbd.toml`.

Reporting a problem: `~/.local/state/linauto/history.log` (and
`history.log.1`) keeps what the session and the compositor log from info
level up, also long after the journal has dropped it (about 4 MiB, which
is some 60 hours with a car, and one predecessor): each car, the video
mode, how the pictures are made, every error and fallback, and a summary
per car. It names the cars the phone was connected to; nothing leaves the
phone. `[history]` in the configuration switches it off or moves it.

With `[capture] enabled = true` the session records every car connection
in a directory of its own (messages in plain text after decryption with
monotonic time stamps, the start and the end of the video stream, the
certificates of the car, and callers the car was told) and `linauto-usbd` every control request of the car; nothing
leaves the phone. `linauto-capture summary <directory>` shows how far a
connection got, the car, its services and how it ended;
`linauto-capture dump <directory>` prints every message decoded.

## License

GPL-3.0-or-later (`LICENSE`), with these exceptions:

- `car/` and `data/dbus/`: LGPL-2.1-or-later (`car/COPYING.LGPL`), so that
  applications of any license can use `liblinauto-car` and the interface
  descriptions.
- `car/examples/` and `docs/car-apps/examples/`: CC0-1.0.
- `crates/linauto-compositor/protocols/kde-back-navigation-v1.xml`: MIT (in
  the file).
- `third_party/smithay/`: MIT (`third_party/smithay/LICENSE.txt`).

Parts of this project were written with the help of an AI assistant.
