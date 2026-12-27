# Navigation applications and linauto

linauto connects a navigation application with the car in both directions:

| | Interface | Documentation |
|---|---|---|
| Car → application | `org.linauto.Vehicle1`: position, speed, acceleration, rotation, gear, parking brake, lights, electric or not, and more | [vehicle.md](vehicle.md) |
| Application → car | `org.linauto.Navigation1`: the next turn, lanes, distances and time of arrival in the instrument cluster | [guidance.md](guidance.md) |
| The map | `org.linauto.CarApp1`: the map of the application below the car user interface | [map.md](map.md) |

The first two are on the session bus, name `org.linauto.Session`, object `/org/linauto/Session`. They are not made for
one application: a trip recorder or a parking reminder reads the car the same way.

## In common

Each interface has one method that returns a stream socket (`h`). Over it goes **one JSON object per line**,
UTF-8, in both directions where there are two.

- Closing the socket, also by the end of the program, ends the subscription or the guidance. There is nothing
  to sign off.
- It lasts over connections: when the car goes, an event says so; with the next car it goes on by itself.
- When linauto ends or starts anew (it does after an update, never with a car connected), the socket is closed.
  Watch the bus name `org.linauto.Session` and call the method again when it is back.
- Without linauto the name does not exist. An application needs no further check for a phone without it.
- Ignore events and fields you do not know. New ones raise `ApiVersion`.
- Units are SI: metres, seconds, m/s, m/s², rad/s; angles of a course are degrees from north, clockwise.
  Coordinates are WGS 84. Other units are part of the name of the field.

```python
service = dbus.SessionBus().get_object('org.linauto.Session', '/org/linauto/Session', introspect=False)
fd = service.Subscribe(dbus.Dictionary({'location': 0, 'speed': 200}, signature='su'),
                       dbus_interface='org.linauto.Vehicle1')
for line in socket.socket(fileno=fd.take()).makefile():
    print(json.loads(line))
```

[examples/car_navigation.py](examples/car_navigation.py) is a complete small application.

## Other ways to the car

- **Sound:** play announcements with the PipeWire property `media.role=Navigation` on the sink
  `linauto.guidance`; the car then lowers the music. Without a car they go to the default output, and by the
  role the sound server lowers music there if it has a policy for roles (tuxling has). Or let
  `org.linauto.Speech1` speak them: `Speak(text, language, {"sink": "linauto.guidance", "role": "Navigation"})`
  does both.
- **Picture:** the map as a part of the car user interface, see [map.md](map.md). Or `X-Linauto-Car=projection` in the desktop entry shows the window of the application in the car
  ([../architecture.md](../architecture.md)).

## Testing without a car

`linauto-hu-sim` plays the car. With `--drive` it drives round a block (at sea, unless `--drive-start` is given)
and sends sensors that belong together; what its instrument cluster shows goes to the log. The example
application guides along the same block.

```sh
linauto-hu-sim --cert car.crt --key car.key --listen 127.0.0.1:5000 --drive --tunnel --sensors 1,3,7,8,10,13,17,19,20,21
linauto-session --config test.toml        # transport tcp, address 127.0.0.1:5000
docs/navigation-apps/examples/car_navigation.py
```

`--fuel-types 10 --connectors 2,5` makes it an electric car with type 2 and CCS2; without them it does not say what it
runs on. `--at` plays single events: `--at 20:indicator:left`, `--at 30:sensor-error:3,3` (the speed sensor fails for
good), `--at 40:nav-focus:car` (the driver starts the navigation of the car). `--help` lists all of them. A
second bus (`dbus-run-session`) keeps a test apart from the linauto of the phone.

`cargo test -p linauto-session --test applications` runs session, bus, application and car together.
