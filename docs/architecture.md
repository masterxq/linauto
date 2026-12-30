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
        mdp["V4L2 converter or GPU<br/>XRGB8888 → NV12"]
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
  GLES into a linear buffer. The converter makes NV12 for the encoder; without a V4L2 converter a GLES
  shader writes NV12 into buffers the encoder imports, and only without a GPU the CPU converts. H.264
  units go back to the session,
  which sends them within the credit the car grants. Without changes one picture per second is sent.
  The stream starts once the car shows the projection (projected video focus) and stops while the car
  shows its own screen; a car that grants focus only to a started stream gets the start after 1.5 s.
- **Input.** Touch from the car maps to the visible area; keys go to the focused surface. Car keys the
  compositor does not handle (phone, media, navigation) are published as `org.linauto.Car1.Key`.
- **Audio.** PipeWire sinks of the session carry media, guidance and system sounds to the car; the car
  microphone is a PipeWire source. While a car is connected, the car media sink is the default output.
- **Bluetooth.** Phone calls do not travel over the car connection: the car takes them as a Bluetooth
  hands-free unit. A car that offers its Bluetooth service gives its address; the session sends the
  address of the phone and asks to pair. If the car does not know the phone, the session starts the
  pairing through BlueZ and answers its questions with an agent of its own: the pairing is confirmed only
  for the address of the car and only if its number equals the one the car sends over the car connection
  (`bluetooth.pairing`). While a pairing may happen, that agent is the default agent of BlueZ, so that it
  is asked whichever side starts; requests of other devices are refused for that time. Then the hands-free
  service of the car is connected. That the car counts as connected is not enough: the link of a pairing
  does so as well and ends after some seconds if no service uses it. A car that is busy, refuses the link
  or drops it is tried again with growing pauses until the session ends; a connection the phone itself
  ends three times within a minute each stays closed. `HandsFree` on the bus tells the state, and after half a minute without
  it the car user interface says once that calls are on the phone. A pairing the car denies is tested with
  its key and, if the key is refused, removed and made again. Bluetooth that is switched off is switched
  on for a car on the cable and off again 20 seconds after the last connection ended
  (`bluetooth.switch_on`), so that a loose cable does not end a call; a state file makes up for it after a
  crash or a restart. If the user switches it off with a car connected, it stays off until that car has
  left. Without the setting nothing happens while it is off. An adapter that was switched on does not accept connections by itself
  on every system, so the session sets that as well.
- **Without a cable.** A car that can serve the phone over its own Wi-Fi offers a Bluetooth serial
  service. Whenever such a car is connected over Bluetooth, the session asks it for the channel of that
  service and connects it: the car asks for the version, the phone answers with its version and a name
  for itself and then sends a ping every second. Once the car wants the phone (by itself, or when
  somebody chooses it on the screen) it sends the address and port it listens on and, when asked, the
  name and key of its Wi-Fi. The session joins that network through
  NetworkManager for the time of the connection only (not saved, never the default route, on a Wi-Fi
  device that is not in use if there is one), connects the address, and from there on the connection is
  the same as over USB. The network is left when the connection ends (`wireless.enabled`). Wi-Fi that
  is switched off is switched on for that time and off again afterwards
  (`wireless.switch_wifi_on`). The car connects the phone over Bluetooth, so the adapter
  is made to accept connections while a car that offers the service is paired.
- **Cable and Wi-Fi.** A car is never served on both ways at once: a phone that answered the car on the
  cable while it is served over Wi-Fi would be a second device to it. Accessory requests are therefore
  not answered during a wireless connection. If the cable is to take over (the default,
  `wireless.preferred = false`), the session ends the wireless connection when the car asks on the
  cable, and the gadget service makes the car ask again; otherwise the cable only charges. A link to
  the serial service that was there while the cable was used does not start the car again, so it is
  left for that time. It is made anew once the cable is unplugged, not earlier: otherwise the two ways
  would take turns. A car that asks on the cable and then does not connect over it within 20 s is
  served over Wi-Fi again until the cable is unplugged. Switching the wireless way off ends a
  wireless connection. What the user chooses on the settings page (file `linauto/uirc`, group
  `Connection`) counts over the configuration and takes effect at once.
- **One name.** The car is told the host name on every way: as the name of the session, as the USB
  product name of the accessory device and of the normal gadget (`name_gadget` of the gadget service),
  and it sees it as the Bluetooth name. A car shows the name it saw first.
- **Residency.** Session, compositor and user interface keep running between cars; only the encoder
  devices are opened per connection, and the data sources of the user interface are active only while a
  car is connected.
- **Supervision of the user interface.** The compositor starts `linauto-ui` with the first car and starts
  it again whenever it ends, also during a connection: after 0.5 s, then after 2 s. A user interface that
  ended within a minute of its start three times in a row is started in safe mode
  (`LINAUTO_UI_SAFE_MODE=1`): a notice without data sources of other programs and a button to try again.
  The full user interface is tried again with every new car, when the safe-mode one quits (the button) and,
  during a connection, after 2, 5 and then every 10 minutes; a safe-mode user interface that keeps ending
  is started after growing pauses up to 5 minutes. While a car is connected the compositor checks every
  5 s that the user interface answers from its main loop (a SOCK_SEQPACKET socket pair in
  `LINAUTO_SHELL_FD`: `h` once at start, `p` answered with `p`); one that leaves a check unanswered for
  20 s is killed and started again. Other shell commands that never send `h` are not checked.

### The user interface surface

`linauto-ui` is a layer surface on the background layer. The compositor publishes the parts of the encoded
picture that lie outside its output (`org.linauto.Car1.PictureMargins`, e.g. 120 logical pixels above and
below at a 1920x1080 picture with 1920x720 visible); the user interface sets negative layer margins of that
size, so that its single surface covers the whole picture and is encoded without composition. It draws its
content into the visible area. A projected application window is shown in the output with a bar of its own
(a second layer surface); the compositor then composes.

Its size follows the density the car states for the picture (`org.linauto.Session1.Density`), not the
resolution: sizes are given in design pixels of two thirds of a density-independent pixel, so a 1920x720
display at 240 dpi shows 1920x720 of them, and a display that is larger by its density shows more instead of
larger elements. The visible height stays within 600 to 1200 design pixels. The user can change the size per
car, in the settings of the car user interface and in the settings module of the phone; it is stored under
the keys of the car (`Session1.CarKeys`: a hash of the identifier the car gives itself, and one of make,
model, year and head unit), so a car that was paired anew or reset is recognised by its model.

### The map of a navigation

The map of a navigation application lies below `linauto-ui`, which is transparent there. `linauto-ui` asks the
compositor for a Wayland connection (`Car1.MapConnection`) and hands it to the application
(`CarApp1.MapSurface`); the window on that connection is the map, whatever program made it. No protocol of its
own is needed, and no other client can pass itself off as the map. `Car1.ShowMap` says whether it is to be
seen; hidden, it gets no frame callbacks. `Car1.MapReady` falls when the map is gone, and `linauto-ui` starts
over with a new connection.

The input region of `linauto-ui` leaves out the free map: touches there go to the map. The compositor draws
nothing of `linauto-ui` there either, so the picture costs one composition of about its own size. While the map
is covered or there is none, the buffers of `linauto-ui` go to the encoder without composition as before.

Pictures come at an even pace: the period is a whole number of sixtieths of a second, longer while making a
picture takes most of it. Clients draw one picture per period, and its time stamp is the start of the period, not
the end of the encoding.

The rotary controller arrives as Tab and Enter. `linauto-ui` moves a frame through whatever takes a tap and taps
it at its place, so pages need nothing for it.

## How applications appear in the car

```mermaid
flowchart TB
    subgraph apps["Applications on the phone"]
        player["Media players"]
        notifier["Applications sending<br/>notifications"]
        carapp["Applications with car templates"]
        desktop["Applications with<br/>X-Linauto-Car=projection"]
    end
    subgraph ui["linauto-ui"]
        media["Media section"]
        messages["Messages section,<br/>notices"]
        templates["Template host"]
        appgrid["Apps section"]
    end
    player -- "MPRIS (org.mpris.MediaPlayer2.*)" --> media
    notifier -- "notifications via Plasma's watcher<br/>(org.kde.NotificationManager)" --> messages
    carapp -- "org.linauto.CarApp1<br/>(D-Bus activation on demand)" --> templates
    desktop -- "window projected by the compositor" --> appgrid
```

- **Media:** the media section shows the library of the chosen music application (category `media`) and the
  player; players without a library (a browser) are offered while they run. The session decides which player
  is meant (`org.linauto.Media1` on `/org/linauto/Session`), for the keys of the car and for the buttons:
  the one that plays, else the current one, else the application that played last, which it starts over
  D-Bus. The current player is the one heard last or chosen in the car; one that is no music application has
  to play for 10 s first. Nothing is started in advance: title and cover of what played last are kept in
  `$XDG_STATE_HOME/linauto`. "Play" in the first 10 s of a connection starts nothing, because some cars send
  it by themselves; `linauto/uirc`, group `Media`, `ResumeInCar=true` makes the music go on.
- **Notifications:** Plasma's notification server passes every notification to registered watchers;
  `linauto-ui` registers only while a car is connected. Hints used: `desktop-entry` and `x-kde-appname`
  (the entry of the application in the notification settings), `category` (only messages show a sender),
  `x-kde-public-summary` (shown instead of the summary at "only the sender"), `x-kde-lock-screen-visibility`
  (`full`, `sender`, `application`, `hidden`; limits the car as it limits the lock screen), inline reply
  actions (answered from the car only if the server offers `InvokeReply`).
- **Projection:** applications whose desktop file has `X-Linauto-Car=projection` (or that are listed in
  `~/.config/linauto/apps`) run as normal Wayland windows in the car compositor.
- **Templates:** applications whose desktop file has `X-Linauto-Car=template` describe screens as data over
  `org.linauto.CarApp1`; `linauto-ui` draws them (section below, developer documentation in
  [car-apps/](car-apps/README.md)).

## Applications with car templates

```mermaid
flowchart LR
    subgraph app["Application (its own process)"]
        service["org.linauto.CarApp1<br/>/org/linauto/CarApp<br/>(liblinauto-car or any D-Bus binding)"]
    end
    desktop["Desktop entry<br/>X-Linauto-Car=template<br/>X-Linauto-BusName, X-Linauto-Api"]
    subgraph host["linauto-ui: liblinauto-host"]
        apps["CarApps<br/>list of applications,<br/>one CarAppClient each"]
        client["CarAppClient<br/>activation, Hello, time limits,<br/>Invalidated merged and limited,<br/>Goodbye"]
        screen["CarScreen per open path<br/>loading, errors, pages"]
        check["CarTemplate<br/>keys, plain text, limits,<br/>visibility of private elements"]
        images["CarImages<br/>GetImage fd → decode off<br/>the main thread, cache"]
        rules["Host.appVisibility<br/>(notification settings,<br/>do not disturb)"]
    end
    qml["QML template views<br/>list, grid, pane, message,<br/>tabs, search, conversation"]
    desktop -- "scanned when a car connects" --> apps
    apps --> client
    client <-- "Hello, GetScreen, GetItems,<br/>Activate, SubmitText,<br/>ResolveConversation / Invalidated" --> service
    images <-- "GetImage → memfd" --> service
    client --> screen
    screen --> check
    rules --> check
    check -- "checked template" --> qml
    images -- "image://carapp" --> qml
```

- **Lifecycle.** Applications are listed when a car connects and called only when the user opens one (or
  a notification with a conversation id of one): the first call activates it over D-Bus and says Hello.
  `Goodbye` goes out when the car leaves or after 5 minutes without use (not to the navigation, which stays); nothing is kept without a car.
- **The stack is the host's.** QML keeps up to five paths per application; each open path is a `CarScreen`
  that fetches its template, shows the last one at once when opened again, refreshes on `Invalidated`
  (only while shown, at most four times a second) and turns results of actions into pushes, notices and
  text input.
- **One place for privacy.** `CarTemplate` applies the level `Host` gives for the application (the stricter
  of its entries in the notification settings, "nothing" during "do not disturb") to rows, panes, messages
  and conversations marked as private, before QML sees them.
- **Robustness.** Time limits on every call, at most 8 calls in flight per application, limits on
  everything a template may contain, images read with size and time limits in a worker thread; a hanging
  or crashed application shows an error or its last screens, never a hanging user interface.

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

    host["Host<br/>visibility in the car, do not disturb,<br/>numbers → names"]
    qml["Pages of the car user interface"]
    rules["~/.config/plasmanotifyrc<br/>CarVisibility (notification settings)"]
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
- **SIMs.** A dual SIM modem has one ModemManager modem for each SIM; `Telephony` follows the calls of all
  of them, `Sims` knows which SIM is in which modem and slot. The icons and the default SIM are those of
  the phone (`simidentitiesrc`, shared with dialer, SMS and settings); without a choice the SIM in the
  first slot is the default one. A new call goes through the default SIM, a call back through the SIM of the
  call, a reply through the SIM of the latest received message. Holding instead of tapping calls through
  the other SIM. With one SIM nothing of this is shown.
- **Visibility in one place.** `Host` applies the visibility in the car and "do not disturb" before
  anything reaches the pages: hidden content never enters QML. Without a car the sources are inactive and
  the lists empty.

## Visibility in the car and "do not disturb"

```mermaid
flowchart LR
    kcm["Notification settings of Plasma<br/>(Privacy: In the car;<br/>per application: In the car)"]
    carset["Settings section in the car<br/>(only stricter)"]
    rc["~/.config/plasmanotifyrc<br/>[Notifications] CarVisibility<br/>[Applications][desktop entry] CarVisibility<br/>[Services][notifyrc name] CarVisibility"]
    hint["Notification hint<br/>x-kde-lock-screen-visibility"]
    host["Host: the strictest applies"]
    kcm -- "writes" --> rc
    carset -- "writes" --> rc
    rc -- "file watch" --> host
    hint --> host
```

The car is one more view of Plasma's notification privacy, next to the lock screen, popups and the
history. The levels are those of the lock screen:

| Level | Notifications | SMS | Calls |
|---|---|---|---|
| Everything | summary and text, replies | conversations with text | caller, call lists |
| Only the sender | sender (summary of messages or public summary), "new message"; opened: summary and text, replies | senders, "new message"; an opened conversation with text | caller, call lists |
| Only the application | name of the application, "new notification" | one entry "SMS" with the number of new messages | "Call" without caller, no call lists |
| Nothing | not shown | not shown, not counted | "Call" without caller, no call lists |

- A notification is put aside by swiping its row to a side or with "Hide", and when it led into the
  conversation of its application; looking at it in the notifications section leaves it where it is. The car asks the notification server to close it, so it leaves the
  phone's list as well. The message it announced stays unread in its application. An SMS conversation
  with unread messages behaves the same: put aside, it stays out of the notifications until another
  message arrives.
- "Only the sender" hides what appears by itself (lists, notices, the start screen). What the user opens
  in the car (an SMS conversation, a notification, a conversation of an application) is shown with its
  content, as unlocking the phone shows what the lock screen hid. The stricter levels offer nothing to open.
- The setting for all applications (default: only the sender) and the one of the application (only
  stricter) are set in the notification settings of the phone. An application is configured where the
  notification settings list it: under its notifyrc name if its notifyrc file names no desktop entry
  (calls: `plasma-dialer`, SMS: `spacebar`), otherwise under its desktop entry; the stricter of both
  applies. A notification can limit itself with `x-kde-lock-screen-visibility`. Notifications that are not
  messages (categories `im`, `email`, `call`) and have no public summary show at most the application.
- In the car settings can only become stricter; loosening them is possible only on the phone.
- Reading aloud (automatic, ask, never) is one setting for all messages in `~/.config/linauto/uirc`
  (settings module "Car" and the car settings); only what the car display shows of a message is read.
- "Do not disturb" is the switch of the phone (Plasma's notification inhibition, the Plasma Mobile quick
  setting). While it is on, the car shows no messages, no notifications, no incoming calls and no contacts
  on the start screen, and no notification sounds reach the car; the messages place and the notifications
  card are not shown at all. It can be switched in the car settings (not on the start screen).
- The messages place of the rail opens the standard messenger: the SMS section or an application of the
  category `messaging` ([car-apps/registration.md](car-apps/registration.md)). With one messenger that is
  the standard; with several the car asks once and keeps the answer (`Messenger` in
  `~/.config/linauto/uirc`, also in the settings module "Car" and the car settings). It never changes by
  itself. Beside a messenger the top bar offers the others with the number of what waits there.

## Voice

```mermaid
flowchart LR
    car["Car<br/>voice button, microphone"]
    subgraph ui["linauto-ui"]
        carvoice["CarVoice<br/>music, calls, reading aloud"]
        voice["Voice<br/>steps of a voice command"]
        commands["VoiceCommands<br/>fixed sentences"]
        names["NameIndex, VoiceMemory<br/>which contact was meant"]
    end
    rec["io.github.masterxq.Speech<br/>recogniser of Keyloom"]
    say["org.linauto.Speech<br/>speech output, voices"]

    car -- "Car1.Key" --> carvoice
    car -- "linauto.microphone" --> rec
    carvoice --> voice
    voice --> commands
    voice --> names
    voice -- "Start, Cancel" --> rec
    rec -- "Partial, Final, Finished" --> voice
    voice -- "Speak, Chime" --> say
    say -- "linauto.guidance" --> car
```

- **On the phone.** Speech is recognised and spoken by two services on the phone; neither uses the
  network and neither records. Both are started by D-Bus when they are needed and end by themselves
  when they are not. Without the recogniser there is no microphone button, without speech output
  everything is only shown.
- **Only on request.** There is no wake word. The microphone is open after the voice button of the car
  or the microphone on the display was pressed, until the sentence ends. Voice input is blocked during
  calls and while the car forbids it (restriction 4).
- **Fixed commands.** `VoiceCommands` knows a small set of sentences in German and English (call,
  message, read aloud, play, pause, next, previous, resume, help). What is not one of them is answered
  with "not understood", never with a guess.
- **Names.** A recogniser writes unusual names as other words. `NameIndex` therefore compares letters
  and sounds, knows spelled initials ("A B", "Anton Berta") and always gives a numbered list; a number,
  a name of the list, more letters or a tap choose. `VoiceMemory` (`~/.local/share/linauto/names.json`,
  readable by the user only) keeps other names given to contacts and how a contact was heard before.
- **Nothing leaves without a choice.** A call needs the choice from the list, a message is sent only
  after "Send", spoken or tapped.
- **Reading aloud** speaks only what the car display may show of a message ("Visibility in the car").
- **Practising.** The settings module "Car" has a page that goes through the commands with the same
  classes; there nothing is called, sent or played.
- **Music** goes to the application of the music place: it is asked through its search screen
  ([car-apps/interface.md](car-apps/interface.md), `search_path`), its results become the numbered list.

## Vehicle values and guidance

```mermaid
flowchart LR
    car["Car<br/>sensors, instrument cluster"]
    subgraph session["linauto-session"]
        vehicle["Vehicle<br/>last values, subscriptions,<br/>switches of the user"]
        navigation["Navigation<br/>who guides, last guidance"]
        cluster["Cluster<br/>what this car was told"]
    end
    app["Navigation application"]
    phone["User<br/>notification on the phone"]
    car -- "sensor channel" --> vehicle
    vehicle -- "socket, JSON lines" --> app
    vehicle -- "asks for a sensor<br/>when somebody wants it" --> car
    phone -- "allow, deny" --> vehicle
    app -- "socket, JSON lines" --> navigation
    navigation --> cluster
    cluster -- "navigation channel" --> car
```

- **Sockets instead of signals.** `Subscribe` and `Guide` return a socket. A signal of the session bus
  reaches everybody who listens, which a position must not, and passes through the bus daemon each time,
  with up to a hundred values a second. A socket belongs to one application, its end ends the
  subscription without further bookkeeping, and an application that does not read holds up nobody.
- **Only what is wanted.** Night mode, driving status, fuel and the position (for day and night, if the
  car does not report it) are asked for at the start, every other sensor when the first application wants
  it. The protocol has no message to end a sensor again; it goes on until the car disconnects.
- **They outlive the car.** Subscriptions and the guidance last over connections: the application is told
  that the car went, and the next car gets the current guidance at once.
- **A switch, no question.** Applications may read position and movement; the settings list those that did, with
  a switch for each and one for all. The application is known by its systemd unit. That is an overview, no
  protection: a malicious program that runs unconfined as the same user can start other programs and change files.
  Sandboxed applications reach linauto only if their sandbox lets them talk to `org.linauto.Session`.

## Interfaces

| Interface | Owner | Purpose |
|---|---|---|
| `org.linauto.Session1` (`org.linauto.Session`) | linauto-session | connection state, car name, `CarKeys` (keys to recognise the car by), `Density`, night mode, driving status, `DoNotDisturb`, `HandsFree` (whether calls reach the car), `Disconnect` |
| `org.linauto.Vehicle1` (`org.linauto.Session`) | linauto-session | `Sensors`, `Subscribe`, `ShowPermission`: what the car measures ([navigation-apps/vehicle.md](navigation-apps/vehicle.md)) |
| `org.linauto.Navigation1` (`org.linauto.Session`) | linauto-session | `ActiveGuide`, `Cluster`, `Guide`: turns in the instrument cluster ([navigation-apps/guidance.md](navigation-apps/guidance.md)) |
| `org.linauto.Car1` (`org.linauto.Car`) | linauto-compositor | projected windows (`ShowHome`, `Back`, `Activate`, `ActiveApp`, `Apps`, `BackAvailable`), `PictureMargins`, the map (`MapConnection`, `ShowMap`, `MapReady`), signals `HomeRequested`, `Key` |
| `org.linauto.Host1` (`org.linauto.Host`) | linauto-ui | `Connected`, `Context`, `ContextChanged`, `Open` (screen of an application), `ResolveCaller` (for the session), `ShowSection`, `Screenshot` (diagnostics) |
| `org.linauto.CarApp1` (bus name of the desktop entry) | applications | templates of screens for the car ([car-apps/interface.md](car-apps/interface.md)) |
| `org.linauto.Speech1` (`org.linauto.Speech`) | linauto speech output | `Speak`, `Chime`, `Stop`, `Languages`, signal `Finished` |
| `io.github.masterxq.Speech1` (`io.github.masterxq.Speech`) | Keyloom (keyboard) | `Start`, `Stop`, `Cancel`, `Languages`, signals `StateChanged`, `Level`, `Partial`, `Final`, `Finished` |
