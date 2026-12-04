# Architecture

## Processes and data paths

```mermaid
flowchart LR
    car["Car head unit"]

    subgraph system["System (root)"]
        usbd["linauto-usbd<br/>accessory mode (AOA),<br/>configfs gadget, FunctionFS"]
    end

    subgraph user["Graphical session of the user"]
        session["linauto-session<br/>protocol, TLS, channels,<br/>audio, microphone, sensors,<br/>org.linauto.Session1"]
        compositor["linauto-compositor<br/>Wayland (Smithay), GLES,<br/>linux-dmabuf, org.linauto.Car1"]
        ui["linauto-ui<br/>car user interface (Qt Quick),<br/>org.linauto.Host1"]
        app["Projected application<br/>(fallback, xdg-shell window)"]
        pw["PipeWire<br/>sinks linauto.media / guidance /<br/>system / telephony,<br/>source linauto.microphone"]
    end

    subgraph hw["Hardware"]
        gpu["GPU (render node)"]
        mdp["V4L2 converter<br/>XRGB8888 → NV12"]
        venc["V4L2 encoder<br/>H.264"]
    end

    car <-- "USB bulk endpoints" --> usbd
    usbd -- "endpoint FDs<br/>(SCM_RIGHTS)" --> session
    session <-- "IPC socket: configure,<br/>credits, touch, keys / pictures" --> compositor
    compositor -- "Wayland" --- ui
    compositor -- "Wayland" --- app
    ui -- "draws with" --> gpu
    app -- "draws with" --> gpu
    compositor -- "client buffer (direct)<br/>or composed picture" --> mdp
    mdp --> venc
    venc -- "H.264 units" --> compositor
    pw <-- "audio, microphone" --> session
```

- **Car connection.** `linauto-usbd` answers the accessory requests of the car (AOA) on the gadget of the
  system, binds an accessory gadget and passes its bulk endpoints to the session of the user. The session
  speaks the protocol (framing, TLS 1.2, control, video, audio, input, sensor and microphone channels).
- **Video.** The session configures the compositor with the video mode the car offers (picture size,
  margins the car crops, density). Clients render with the GPU into linear DMA-BUFs. If one surface covers
  the whole picture, its buffer goes to the converter as it is; otherwise the compositor composes with
  GLES into a linear buffer. The converter makes NV12 for the encoder; H.264 units go back to the session,
  which sends them within the credit the car grants. Without changes one picture per second is sent.
- **Input.** Touch from the car maps to the visible area; keys go to the focused surface. Car keys the
  compositor does not handle (phone, media, navigation) are published as `org.linauto.Car1.Key`.
- **Audio.** PipeWire sinks of the session carry media, guidance and system sounds to the car; the car
  microphone is a PipeWire source. While a car is connected, the car media sink is the default output.
- **Residency.** Session, compositor and user interface keep running between cars; only the encoder
  devices are opened per connection, and the data sources of the user interface are active only while a
  car is connected.

### The user interface surface

`linauto-ui` is a layer surface on the background layer. The compositor publishes the parts of the encoded
picture that lie outside its output (`org.linauto.Car1.PictureMargins`, e.g. 120 logical pixels above and
below at a 1920x1080 picture with 1920x720 visible); the user interface sets negative layer margins of that
size, so that its single surface covers the whole picture and is encoded without composition. It draws its
content into the visible area. A projected application window is shown in the output with a bar of its own
(a second layer surface); the compositor then composes.

## How applications appear in the car

```mermaid
flowchart TB
    subgraph apps["Applications on the phone"]
        player["Media players"]
        notifier["Applications sending<br/>notifications"]
        carapp["Applications with car templates"]
        desktop["Applications with<br/>X-Linauto-Car=true"]
    end
    subgraph ui["linauto-ui"]
        media["Media section"]
        messages["Messages section,<br/>notices"]
        templates["Template host"]
        appgrid["Apps section"]
    end
    player -- "MPRIS (org.mpris.MediaPlayer2.*)" --> media
    notifier -- "notifications via Plasma's watcher<br/>(org.kde.NotificationManager)" --> messages
    carapp -. "org.linauto.CarApp1 (planned)" .-> templates
    desktop -- "window projected by the compositor" --> appgrid
```

- **Media:** every MPRIS player; the car shows title, artist, cover (local files) and the controls.
- **Notifications:** Plasma's notification server passes every notification to registered watchers;
  `linauto-ui` registers only while a car is connected. Hints used: `desktop-entry` (privacy rule of the
  application), `x-kde-public-summary` (text shown at "sender only"), `x-kde-lock-screen-visibility`
  (`private` caps at sender only, `secret` hides), inline reply actions (answered from the car only if the
  server offers `InvokeReply`).
- **Projection:** applications whose desktop file has `X-Linauto-Car=true` (or that are listed in
  `~/.config/linauto/apps`) run as normal Wayland windows in the car compositor.
- **Templates:** a D-Bus interface through which applications describe screens for the car is planned and
  not part of linauto yet.

## Messages, calls and contacts

```mermaid
flowchart LR
    subgraph owners["Owners of the data (unchanged applications and services)"]
        spacebar["Spacebar service<br/>org.kde.spacebar.Daemon<br/>stores, sends, receives SMS"]
        mm["ModemManager<br/>modem, voice calls"]
        dialer["Plasma Mobile telephony service<br/>org.kde.telephony.CallHistoryDatabase"]
        kpeople["KPeople data sources<br/>(kpeoplevcard, contactstore)"]
    end

    subgraph adapters["linauto-ui: adapters (liblinauto-host)"]
        sms["SmsSource<br/>→ SpacebarSms"]
        tel["Telephony<br/>(ModemManager voice)"]
        hist["CallHistorySource<br/>→ DialerCallHistory"]
        con["ContactSource<br/>→ KPeopleContacts"]
    end

    host["Host<br/>privacy rules, do not disturb,<br/>numbers → names"]
    qml["Pages of the car user interface"]
    rules["~/.config/linauto/uirc<br/>(car and settings module)"]
    dnd["Session1.DoNotDisturb<br/>(Plasma notification inhibition)"]

    mm -- "received SMS" --> spacebar
    spacebar -- "chats, messages,<br/>messageAdded" --> sms
    sms -- "sendMessage, markChatAsRead" --> spacebar
    mm <-- "calls: state, number /<br/>CreateCall, Accept, Hangup" --> tel
    dialer -- "fetchCalls, callsChanged" --> hist
    kpeople -- "persons, numbers, photos" --> con
    sms --> host
    tel --> host
    hist --> host
    con --> host
    rules --> host
    dnd --> host
    host -- "only what may be shown" --> qml
```

- **One owner per kind of data.** SMS belong to the SMS service (Spacebar): it takes them from the modem
  into its database and sends them; the car reads its conversations and asks it to send. Calls are made
  and answered through ModemManager; the call audio stays with the phone. The call history belongs to the
  telephony service of Plasma Mobile. Contacts are read through KPeople, whose data source plugins hold
  the address books.
- **Adapters.** Each kind of data has a small interface (`SmsSource`, `CallHistorySource`,
  `ContactSource`) with one implementation per owner. Another owner (an SMS service of its own, a contact
  store read directly) is a second implementation of the same interface; nothing else changes.
  `VCardDirContacts` (a directory of vCard files, environment `LINAUTO_UI_CONTACTS_DIR`) serves the
  simulator and tests.
- **Rules in one place.** `Host` applies the privacy rules and "do not disturb" before anything reaches
  the pages: hidden content never enters QML. Without a car the sources are inactive and the lists empty.

## Privacy rules and "do not disturb"

| Rule | Show | Read aloud |
|---|---|---|
| Default for all applications | content, sender only, nothing | automatic, ask, never |
| Per application (desktop file id) | default, or one of the above | default, or one of the above |
| Phone calls | show caller, nothing | – |

- "Sender only": lists show sender and "new message" (or the public summary of a notification);
  conversations show no text. "Nothing": the application does not appear (calls: "Call" without name).
- In the car rules can only become stricter; the settings module on the phone (System Settings / Plasma
  Mobile settings, "Car") changes them freely. Both write `~/.config/linauto/uirc` and follow its changes.
- "Do not disturb" is the switch of the phone (Plasma's notification inhibition, the Plasma Mobile quick
  setting). While it is on, the car shows no messages, no notifications, no incoming calls and no contacts
  on the start screen, and no notification sounds reach the car. It can be switched in the car settings
  (not on the start screen).

## Interfaces

| Interface | Owner | Purpose |
|---|---|---|
| `org.linauto.Session1` (`org.linauto.Session`) | linauto-session | connection state, car name, night mode, driving status, `DoNotDisturb`, `Disconnect` |
| `org.linauto.Car1` (`org.linauto.Car`) | linauto-compositor | projected windows (`ShowHome`, `Back`, `Activate`, `ActiveApp`, `Apps`, `BackAvailable`), `PictureMargins`, signals `HomeRequested`, `Key` |
| `org.linauto.Host1` (`org.linauto.Host`) | linauto-ui | `ShowSection`, `Screenshot` (diagnostics) |
