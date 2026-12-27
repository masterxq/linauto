# org.linauto.Navigation1: turns in the instrument cluster

Description: [org.linauto.Navigation1.xml](../../data/dbus/org.linauto.Navigation1.xml).

| Member | Purpose |
|---|---|
| property `ApiVersion` (u) | 1 |
| property `Cluster` (b) | the connected car takes turns |
| property `ActiveGuide` (s) | desktop entry of the application that guides, or empty |
| `Guide() → h` | the caller guides from now on |

Call `Guide` when the user starts a trip, not before, whether or not a car is connected. One application guides at a
time; the last one that starts counts.

## Application to linauto

```json
{"cmd":"guidance","to_next_m":420,"to_next_s":31,"remaining_m":12000,"remaining_s":900,"road":"Main Street",
 "maneuver":{"type":"turn_right","text":"Turn right into Harbour Road","road":"Harbour Road","ref":"B 3",
             "lanes":[{"arrows":["straight"],"use":false},{"arrows":["straight","right"],"use":true}]},
 "then":{"type":"roundabout","exit":2}}
{"cmd":"stop"}
```

`guidance` replaces the one before completely. Send it with every new position; linauto passes the newest one on
as often as the car accepts it (typically twice a second) and leaves out what did not change. `stop` is the same as
closing the socket.

| Field | Meaning |
|---|---|
| `maneuver` | the next manoeuvre |
| `then` | the one after it, if it follows closely |
| `to_next_m`, `to_next_s` | to the next manoeuvre; without `to_next_s` it is estimated from what remains |
| `remaining_m`, `remaining_s` | to the destination; the time of arrival is worked out from it |
| `traffic_old` | `true`: there has been no news of the traffic for a while; a small sign beside the time of arrival says so |
| `road` | the road the car is on |
| `destination` | name or address |
| `off_route` | `true`: the car shows that a new route is being looked for |
| `off_title`, `off_text` | with `off_route`: shown instead, in the language of the user, such as "No network" and what happens next |
| `units` | `metric` (default) or `imperial`: how distances are shown |
| `speed` | speed to show, in m/s |
| `limit` | `{"kmh": 50}`: the speed allowed here; `{"kmh": null}`: the end of all limits; null: not known, no sign |
| `next_limit` | `{"kmh": 30, "to_m": 180}`: the next lower one, once the driver should know |
| `too_fast` | `true`: the speed is shown in red |
| `traffic` | side of the road traffic drives on: `right` (default) or `left`; decides about roundabouts and u-turns |

A manoeuvre:

| Field | Meaning |
|---|---|
| `type` | see below; others are shown as unknown |
| `text` | what to do, in the language of the user |
| `road`, `ref` | name and number of the road it leads into |
| `toward` | destination on the sign; shown if the road has no name |
| `exit` | exit of a roundabout, counted from 1 |
| `angle` | way out of a roundabout in degrees |
| `side` | `left`, `right`: for `uturn`, `merge` and `arrive` |
| `ramp` | `on`, `off`: for `ramp_left` and `ramp_right`; without it an exit |
| `lanes` | from left to right: `arrows` painted on it and whether to `use` it |
| `lanes_text` | the lanes in words, in the language of the user, such as "2 left lanes": shown where there are no `lanes` |

Types: `depart`, `arrive`, `continue`, `straight`, `turn_left`, `turn_right`, `slight_left`, `slight_right`,
`sharp_left`, `sharp_right`, `uturn`, `merge`, `fork_left`, `fork_right`, `keep_left`, `keep_right`, `ramp_left`,
`ramp_right`, `roundabout`, `exit_roundabout`, `name_change`, `ferry`, `ferry_train`, `unknown`.

Arrows as in OSRM: `none`, `uturn`, `sharp right`, `right`, `slight right`, `straight`, `slight left`, `left`,
`sharp left`. Of a lane with several arrows the one that fits the manoeuvre is highlighted.

`speed`, `limit`, `next_limit` and `too_fast` are shown beside the map only, not in the instrument cluster.
Every field may be missing or null. Fields linauto does not know are ignored, so an application can send the
object it already has.

## linauto to application

```json
{"event":"car","connected":true,"cluster":true}
{"event":"stopped","reason":"replaced"}
{"event":"error","text":"invalid type: string \"far\", expected f64"}
```

- `car` comes first and on every change. `cluster` false: the car shows no turns. Go on sending; the next car may.
- `stopped` ends the guidance, the socket is closed: `replaced` (another application guides) or `car` (the driver
  started the navigation of the car). Stop announcing turns, do not call `Guide` again by yourself.
- `error`: the line was ignored.

## The car user interface

`Follow() → h`, since version 2 and only for the car user interface: one line
`{"event":"guidance","app":"…","guidance":{…}}` for every change of what the guiding application said, `guidance`
null when nobody guides. The turn over the map and in the other sections comes from there.

A notification of the application on the phone that it is guiding should have a low urgency
(`KNotification::LowUrgency`): the car lists notifications of low urgency, but neither shows them over the map nor
counts them.

## What the car gets

Cars know two generations of messages, an older one with one turn and its distance and a newer one with
steps, lanes and arrival. A car does not say which it shows, so it gets both (`[navigation] messages` in
`session.toml`). Clusters that want a picture for each turn get only the text. How it looks is up to the car.
