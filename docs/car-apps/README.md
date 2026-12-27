# Applications in the car: org.linauto.CarApp1

An application shows itself in the car by describing **screens as data** on the session bus. The car user
interface (`linauto-ui`) asks for them when the user opens the application in the car, draws them in its
own style (day and night colours, sizes for the car display, the language of the car) and applies the
visibility settings of the phone before anything is shown. The application has no window in the car and
draws nothing itself.

The interface is not finished yet and can still change substantially, without compatibility to earlier
versions.

![Chats of the example application with a conversation beside the list, night colours](../images/carapp-chats-night.png)

| Document | Contents |
|---|---|
| [registration.md](registration.md) | desktop entry, D-Bus activation, one process for phone and car |
| [interface.md](interface.md) | methods, signal, errors, time limits, Hello and context, versions |
| [templates.md](templates.md) | the templates and their elements, results of actions, limits |
| [messaging.md](messaging.md) | conversations, notifications, privacy fields |
| [testing.md](testing.md) | simulator, `linauto-app-check`, `busctl` |
| [library.md](library.md) | `liblinauto-car` for Qt applications |
| [examples/notes.py](examples/notes.py) | a complete application in Python |
| [../../car/examples/demo](../../car/examples/demo/main.cpp) | the example application in C++ (`linauto-car-demo`) |

The machine-readable description of the interfaces is [data/dbus/org.linauto.CarApp1.xml](../../data/dbus/org.linauto.CarApp1.xml)
and [data/dbus/org.linauto.Host1.xml](../../data/dbus/org.linauto.Host1.xml) (installed under
`/usr/share/dbus-1/interfaces/` by `liblinauto-car-dev`).

## Principle

```mermaid
sequenceDiagram
    participant U as User in the car
    participant H as linauto-ui (host)
    participant B as D-Bus
    participant A as Application
    U->>H: opens the application
    H->>B: Hello(host) to the bus name of the desktop entry
    B-->>A: starts it if needed (D-Bus activation)
    A-->>H: app: root, features
    H->>A: GetScreen("/", context)
    A-->>H: template (a{sv})
    H->>H: check, apply visibility settings, draw
    U->>H: taps a row
    H->>A: GetScreen("/chat/7") (row pushes a path) or Activate(path, action, args)
    A-->>H: template or result (push, toast, input, ...)
    A--)H: Invalidated(["/chats"]) when data changes
    H->>A: GetScreen("/chats") if shown
    Note over H,A: car gone or 5 minutes unused
    H--)A: Goodbye()
```

- **Pull and invalidate.** The host asks for the template of a path when it shows it; the application only
  says which paths changed (`Invalidated`). The host fetches visible screens again, at most four times a
  second each, and others when they are shown next.
- **The host keeps the place in a list.** Send the whole template whenever something changed; which rows are new,
  gone or different, where the user has scrolled to and when to fetch more is up to the host. All it needs are
  row ids that stay the same for the same thing: an id made of the position makes a list jump.
- **The host keeps the stack.** Paths the user opened are a stack of at most five screens; Back pops one
  without asking the application. The application only learns `ScreenClosed(path)`.
- **Data, not pixels.** A template is an `a{sv}` with documented keys. The host chooses colours, sizes,
  fonts and animations; texts are plain text. Unknown keys are ignored; unknown template types show a
  "not supported" screen.
- **Privacy in the host.** The application marks private elements and separates the sender from the
  content ([messaging.md](messaging.md)); the visibility settings of the phone (Plasma's notification
  settings, "In the car") decide what is shown. The application never sees these settings.
- **Nothing runs without a car.** The host calls applications only while a car is connected and the user
  uses them. After `Goodbye` an application started only for the car should quit.

![Media library of the example application as a grid of covers](../images/carapp-library.png)

## What the host does for robustness

- Every call has a time limit (Hello 10 s including activation, everything else 5 s); after 1 s the host
  shows a loading indicator, after the limit an error with "Try again". An application that did not
  answer gets no automatic refreshes until it answers again.
- At most 8 calls per application are in flight; more fail at once.
- The first `Invalidated` after a quiet time counts at once, those that follow are merged over 250 ms; an application sending more than 50 a second is not listened to for
  10 s. Only signals from the current owner of the bus name count.
- Templates are checked before they reach the user interface: known keys only, texts without control and
  direction override characters and cut to their limits, at most the documented number of rows, actions,
  tabs and messages, icon names of the icon theme only, images only through `GetImage` or local files.
- Images are read from the file descriptor off the main thread (at most 8 MiB, 4096 px per side; a pipe
  must end within 2 s) and kept in a cache of 32 MiB.
- An application that leaves the bus (quits, crashes) keeps its last screens visible, marked as not up to
  date; the next use activates it again.
