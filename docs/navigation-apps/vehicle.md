# org.linauto.Vehicle1: what the car measures

Description: [org.linauto.Vehicle1.xml](../../data/dbus/org.linauto.Vehicle1.xml).

| Member | Purpose |
|---|---|
| property `ApiVersion` (u) | 3 |
| property `Sensors` (as) | sensors the connected car offers; empty without a car |
| `Subscribe(a{su}) → h` | sensors with the shortest time between two values in milliseconds, 0 for every value |
| `ShowPermission(s activation_token)` | since 2: opens the settings where the user switches which applications read position and movement |

Ask for what you need: the car is asked for most sensors only when an application wants them.

## Events

```json
{"event":"car","connected":true,"location_source":["dead_reckoned"],"fuel_types":["electric"],"connectors":["type2","ccs2"]}
{"event":"status","sensor":"lights","status":"absent"}
{"event":"value","sensor":"speed","time_ms":1767225600123,"monotonic_us":81234567890,"speed":13.9}
```

**`car`** comes first and whenever a car comes or goes. `location_source` tells what the car makes its position
from, as far as it says: `satellites_only`, `dead_reckoned` (goes on without satellites), `gyroscope`,
`accelerometer`, `compass`, `wheel_speed`, `steering_angle`, `car_speed`, `prior_locations`. Since 3 it has
`fuel_types` and `connectors`, see [below](#what-the-car-runs-on).

**`status`** comes for every sensor at the start and on every change:

| Status | Meaning | What to do |
|---|---|---|
| `ok` | values come | |
| `waiting` | the car offers it, no value yet; some never send one | do not rely on it |
| `silent` | no value for 5 s from a sensor that sends all the time | the last value is old |
| `absent` | this car does not have it, or it is broken | use another source |
| `no_car` | no car connected | |
| `denied` | the user switched it off | go on without, say so where it matters, with a button that calls `ShowPermission` |
| `unknown` | this version of linauto does not know the name | |

**`value`** carries the time and the fields of the sensor. A field the car does not send is missing; it is
never filled with a zero.

## Time

`time_ms` is milliseconds since 1970, `monotonic_us` the clock `CLOCK_MONOTONIC`, for differences. Both tell when the
value reached the phone. The protocol has no usable time of measurement: the field exists for the position but
is out of use, and the cars tried so far send 0. The value is older by the time it took inside the car, which
is unknown. Several values that arrived together have the same time, in the order the car sent them.

## Sensors

| Sensor | Can be switched off | Fields | Kind |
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

## What the car runs on

Since 3 the event `car` tells it, as far as the car does. It says nothing about the position, so it comes with
any subscription and cannot be switched off.

- `fuel_types`: `electric`, `unleaded`, `leaded`, `diesel_1`, `diesel_2`, `biodiesel`, `e85`, `lpg`, `cng`, `lng`,
  `hydrogen`, `other`
- `connectors`, the charging inlets: `type1`, `type2`, `ccs1`, `ccs2`, `chademo`, `nacs`, `gbt`, `tesla_roadster`,
  `tesla_hpwc`, `tesla_supercharger`, `other`

Both may contain `unknown` beside other names: the car lists something linauto has no name for. A field is missing
if the car says nothing, or nothing with a name.

| `fuel_types` | Meaning |
|---|---|
| only `electric` | electric car: offer charging stations, no fuel stations |
| `electric` and others | most likely a plug-in hybrid: offer both |
| `electric` and `unknown` | can be charged; do not rule out a second fuel |
| others, neither `electric` nor `unknown` | cannot be charged: offer stations for these fuels |
| missing | **not known**. Some electric cars say nothing. Ask the user, do not assume a combustion engine |

Treat it as a default the user can change: cars can be wrong about themselves. How much charge is left is not part
of it; that is the sensor `fuel`, which not every car offers.

To filter charging stations by `connectors`:

- `ccs2` includes `type2`, and `ccs1` includes `type1`: the inlet for the combined plug takes the plug for
  alternating current as well. Some cars list only the combined one, others both. A filter that takes the list
  literally would hide most of the slower stations.
- Not the other way round: a car with `type2` alone may be unable to charge at `ccs2`.
- Do not filter if `connectors` is missing or contains `unknown` or `other`.
- The car does not tell its charging power, nor which adapters are on board.

## Who may read

Every application may, without a question and without anything to declare. The settings of the phone ("Car",
"Position of the car") list the applications that have read position or movement, with a switch for each and one
for all. A switch counts at once: the sensors of the table above become `denied`, or start again. The choices
are in `~/.config/linauto/vehicle-access.toml`, also changed by `linauto-session --vehicle-access`; `[vehicle]
location` in `session.toml` counts while the user has chosen nothing for all.

This is an overview and a switch, not a protection from malicious programs: a program that runs unconfined as
the same user can change that file or take the name of another application. The name comes from the systemd unit
(`app-<desktop entry>-….scope`, as launchers of desktops create it); a program outside any application is listed
by the name of its executable. Sandboxed applications (Flatpak) reach linauto only if their sandbox lets them talk
to `org.linauto.Session`.

## Reading too slowly

Values are not kept for an application that does not read. One that lets several hundred values pile up, or
blocks for more than 5 s, is disconnected and has to subscribe again.

## GeoClue

linauto does not feed the position into GeoClue. Applications that only want to know where the phone is should
keep using GeoClue; one that navigates should read both and decide itself: GeoClue does not tell which source
a position came from, passes no speed of the wheels or rotation, and changes between sources by their stated
accuracy, which cars state too well.
