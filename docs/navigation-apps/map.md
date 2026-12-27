# The map in the car user interface

A navigation application draws its map and nothing else; the car user interface draws what lies on it: the
next turn, the rest of the trip, the buttons, the search, places and settings. The driver sees one user
interface, and the application needs no screens for displays it does not know.

## What the application needs

1. A desktop entry with `X-Linauto-Car=template`, `X-Linauto-Categories=navigation;` and a bus name that
   starts it ([../car-apps/registration.md](../car-apps/registration.md)).
2. Screens over `org.linauto.CarApp1`. The root is a `map`, the others are lists, a search, panes
   ([../car-apps/templates.md](../car-apps/templates.md)).
3. A program that draws the map in a window, started with the connection of `MapSurface`.
4. Guidance over [`org.linauto.Navigation1`](guidance.md): the turn and the trip are drawn from it, on the map,
   on the start page and as a bar in the other sections.
   With [`trip`](../car-apps/templates.md#the-card-of-the-trip) a tap on the rest of the trip opens the stops and
   whatever else belongs to the way, in the same card.

Of several navigation applications the first counts, or the one named in `linauto/uirc`, group `Navigation`,
key `Application`.

## The window

`MapSurface(connection, view)` hands over a Wayland connection to the display of the car. Whatever window opens
on it is the map: it gets the size of the display, lies below the user interface and is never listed as an
application. Start the drawing program with the connection as `WAYLAND_SOCKET`:

```python
def MapSurface(self, connection, view):
    fd = connection.take()
    subprocess.Popen(['my-map'], pass_fds=[fd], env={**os.environ, 'WAYLAND_SOCKET': str(fd)})
```

With liblinauto-car override `mapSurface()`, `mapView()` and `mapZoom()`.

- Draw into GPU buffers (any OpenGL ES or Vulkan toolkit does). They are composed once with the user interface
  on the GPU and go to the encoder without another copy.
- Draw one picture per frame callback, for the time of the callback. The rate follows what the encoder can
  take, the output says it; no callbacks come while the map is not seen.
- A new call replaces the connection: linauto-ui was started anew, or the map had ended. When the map or the
  application ends, linauto asks for it again; the bus starts the application.
- The application stays in use while the car is connected: `Goodbye` comes when the car leaves.

`view` says how to draw, `MapView(view)` what has changed:

| Key | Type | |
|---|---|---|
| `shown` | b | the map is seen |
| `seen` | ai | x, y, width, height of the part that is seen, in logical pixels |
| `free` | ai | the part of it that nothing covers: keep the vehicle, a route or a place in there |
| `covered` | ai | what lies on the free part all the same, buttons and a question: x, y, width, height of each, one after the other |
| `small` | b | a tile of the start page: fewer labels, no touches |
| `night` | b | night colours |

## Input

Touches on the free map reach the window of the map as they are, with all fingers; touches on anything the user
interface draws do not. An object that was tapped, or a point held longer, is best shown as a screen: call
`Host1.Open(app_id, path)`, which works at once while the map is shown.

A car may have no touch screen but a rotary controller. It selects everything the user interface draws, and on
the map itself it zooms: `MapZoom(steps)`. So nothing may be reachable by touching the map only; offer places as a
search or a list too.
