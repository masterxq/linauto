# Testing without a car

## linauto-app-check

`linauto-app-check` (package `liblinauto-car-dev`) uses an application as the car would: Hello, every screen
reachable from the root (tabs, `push`, `preview`), one page of each paged list and the images, then
`Goodbye`. It prints for each screen the answer time and what the host would drop or cut, and counts the
`Invalidated` signals of a while:

```sh
linauto-app-check org.example.CarNotes            # desktop entry id or bus name
linauto-app-check --path /chats --max 20 --watch 10 org.example.CarNotes
```

The tool takes the name `org.linauto.Host` if it is free. While linauto-ui runs, start the application with
`LINAUTO_CAR_ANY_CALLER=1` so that it answers other callers. The exit status is 1 if a call failed.

## The car user interface in a window

`linauto-ui` runs as a normal window with its data sources active and no car:

```sh
linauto-ui --window 1280x480 --simulate [--night] [--density 240] [--section apps]
```

`QT_SCALE_FACTOR=1.5` gives the picture of a 1920x720 car display; `--density` is the density a car would
state (the size of the user interface follows it, without it the display counts as 720 design pixels high). The Apps section lists every template
application found in the desktop entries; D-Bus activation starts it. `busctl` drives the host:

```sh
busctl --user call org.linauto.Host /org/linauto/Host org.linauto.Host1 ShowSection s apps
busctl --user call org.linauto.Host /org/linauto/Host org.linauto.Host1 Open ss org.example.CarNotes /note/1
busctl --user call org.linauto.Host /org/linauto/Host org.linauto.Host1 Screenshot s /tmp/car.png
busctl --user get-property org.linauto.Host /org/linauto/Host org.linauto.Host1 Context
```

`Open` from a shell shows a notice "wants to show something" in the car; only the application itself,
while it is shown, opens screens directly.

## Calling an application by hand

With `LINAUTO_CAR_ANY_CALLER=1` in the environment of the application:

```sh
busctl --user introspect org.example.CarNotes /org/linauto/CarApp
busctl --user call org.example.CarNotes /org/linauto/CarApp org.linauto.CarApp1 Hello 'a{sv}' 1 locale s de
busctl --user --json=pretty call org.example.CarNotes /org/linauto/CarApp org.linauto.CarApp1 GetScreen 'sa{sv}' / 0
busctl --user call org.example.CarNotes /org/linauto/CarApp org.linauto.CarApp1 Activate 'ssa{sv}' /note/1 delete 0
busctl --user monitor org.example.CarNotes    # Invalidated and the host's calls
```

`busctl emit` of `Invalidated` from a shell does not reach the host: it accepts the signal only from the
owner of the application's bus name.

## Example application

`linauto-car-demo` (package `linauto-car-demo`, source [car/examples/demo](../../car/examples/demo/main.cpp))
has chats, a media library with pages and covers, search and a tab "Tests" whose screens misbehave on
purpose: a slow answer (2 s), no answer, an error, an unknown template, oversized content, markup in texts,
a deep stack, a flood of `Invalidated` and a crash. One of its lists changes every second. "Simulate message" sends a notification with a
conversation id after 3 s.

## In the car's place: linauto-hu-sim

`linauto-hu-sim` plays the head unit against `linauto-session` (USB or TCP) and records the video; it shows
the car user interface with template applications as a car would, including touch input and night mode.
