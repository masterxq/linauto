# org.linauto.Vehicle1: what the car measures

Description: [org.linauto.Vehicle1.xml](../../data/dbus/org.linauto.Vehicle1.xml).

| Member | Purpose |
|---|---|
| property `ApiVersion` (u) | 1 |
| property `Sensors` (as) | sensors the connected car offers; empty without a car |
| `Subscribe(a{su}) → h` | sensors with the shortest time between two values in milliseconds, 0 for every value |

Ask for what you need: the car is asked for most sensors only when an application wants them.

## Events

```json
{"event":"car","connected":true,"location_source":["dead_reckoned"]}
{"event":"status","sensor":"lights","status":"absent"}
{"event":"value","sensor":"speed","time_ms":1767225600123,"monotonic_us":81234567890,"speed":13.9}
```

**`car`** comes first and whenever a car comes or goes. `location_source` tells what the car makes its position
from, as far as it says: `satellites_only`, `dead_reckoned` (goes on without satellites), `gyroscope`,
`accelerometer`, `compass`, `wheel_speed`, `steering_angle`, `car_speed`, `prior_locations`.

**`status`** comes for every sensor at the start and on every change:

| Status | Meaning | What to do |
|---|---|---|
| `ok` | values come | |
| `waiting` | the car offers it, no value yet; some never send one | do not rely on it |
| `silent` | no value for 5 s from a sensor that sends all the time | the last value is old |
| `absent` | this car does not have it, or it is broken | use another source |
| `no_car` | no car connected | |
| `asking` | the user is being asked for the permission | go on without |
| `denied` | the user does not allow it | go on without |
| `unknown` | this version of linauto does not know the name | |

**`value`** carries the time and the fields of the sensor. A field the car does not send is missing; it is
never filled with a zero.

## Time

`time_ms` is milliseconds since 1970, `monotonic_us` the clock `CLOCK_MONOTONIC`, for differences. Both tell when the
value reached the phone. The protocol has no usable time of measurement: the field exists for the position but
is out of use, and the cars tried so far send 0. The value is older by the time it took inside the car, which
is unknown. Several values that arrived together have the same time, in the order the car sent them.

## Sensors

| Sensor | Permission | Fields | Kind |
|---|---|---|---|
| `location` | yes | `lat`, `lon`, `accuracy` (m), `altitude` (m), `speed`, `course` | stream |
| `speed` | yes | `speed`; negative in reverse if the car does so | stream |
| `acceleration` | yes | `x`, `y`, `z` (m/s²) | stream |
| `rotation` | yes | `x`, `y`, `z` (rad/s) | stream |
| `compass` | yes | `course`, `pitch`, `roll` (degrees) | stream |
| `wheels` | yes | `steering_angle` (degrees), `speeds` (list, one per wheel or axle) | stream |
| `satellites` | yes | `in_use`, `in_view` | stream |
| `odometer` | yes | `total_km`, `trip_km` | state |
| `gear` | no | `gear`: `park`, `reverse`, `neutral`, `drive`, or `1` to `10` | state |
| `parking_brake` | no | `on` | state |
| `lights` | no | `indicator`: `none`, `left`, `right`; `hazard`; `head`: `off`, `on`, `high` | state |
| `night` | no | `on`, as the car reports it | state |
| `driving_status` | no | `forbidden`: list of `video`, `keyboard`, `voice`, `settings`, `long_messages` | state |
| `fuel` | no | `level_percent`, `range_km`, `low`; the charge of an electric car | state |
| `temperature` | no | `celsius` outside | state |

- A **state** is passed on when it changes, at once, whatever interval was asked for. The current value comes with
  the subscription.
- A **stream** is thinned out to about the interval: values in between are dropped, not averaged. Take 0 for
  `rotation` and `acceleration` when integrating them.
- `accuracy` is what the car says. Some receivers put a dilution factor there (values below 1 m while parked are
  a sign of it). Use it with a lower bound of your own.
- The axes of `acceleration` and `rotation` follow the car (x to the right, y forward, z up) as far as the car
  keeps to that; determine them from the movement rather than trusting them.
- For the colours of a user interface take `NightMode` of `org.linauto.Session1`: it falls back on the height of
  the sun if the car does not report the night.

What cars offer differs. The two cars tried so far offer position (once a second), speed (2 and 10 times a
second), gear, night, driving status, acceleration, rotation and satellites, one of them the parking brake as
well. Neither offers lights, compass, wheels, odometer or fuel, and one does not send the gear it offers.
An application has to work with the position alone, and with none.

## Permission

Position and everything a way can be worked out from need the permission of the user. linauto asks once per
application with a notification on the phone; the subscription is valid meanwhile and the values start when
the user allows them. Without an answer within five minutes the status becomes `denied`; the next
subscription asks again. The answers are in `~/.config/linauto/vehicle-access.toml`; a change counts from the next
subscription on. `[vehicle] location` in `session.toml` answers for everybody.

The application is known by the systemd unit it runs in (`app-<desktop entry>-….scope`, as launchers of desktops
create it). A program started from a shell counts as the terminal, one outside any application is not allowed.

## Reading too slowly

Values are not kept for an application that does not read. One that lets several hundred values pile up, or
blocks for more than 5 s, is disconnected and has to subscribe again.

## GeoClue

linauto does not feed the position into GeoClue. Applications that only want to know where the phone is should
keep using GeoClue; one that navigates should read both and decide itself: GeoClue does not tell which source
a position came from, passes no speed of the wheels or rotation, and changes between sources by their stated
accuracy, which cars state too well.
