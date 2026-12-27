# Interface reference

Object `/org/linauto/CarApp`, interface `org.linauto.CarApp1`, on the bus name of the desktop entry.
Description: [org.linauto.CarApp1.xml](../../data/dbus/org.linauto.CarApp1.xml).

| Member | Signature | Time limit | Purpose |
|---|---|---|---|
| `Hello(host) → app` | `a{sv} → a{sv}` | 10 s (with activation) | first call, again after every `Goodbye` |
| `GetScreen(path, context) → template` | `sa{sv} → a{sv}` | 5 s, loading indicator after 1 s | the template of a screen |
| `GetItems(path, list, offset, count) → items` | `ssuu → aa{sv}` | 5 s | further rows of a paged list |
| `Activate(path, action, args) → result` | `ssa{sv} → a{sv}` | 5 s, indicator at the element after 300 ms | the user chose an action |
| `SubmitText(path, field, text) → result` | `sss → a{sv}` | 5 s | text the user entered |
| `GetImage(id, size_px) → (mime, fd)` | `su → sh` | 5 s | image data |
| `ResolveConversation(conversation_id) → path` | `s → s` | 5 s | screen of a conversation |
| `ScreenClosed(path)` | `s`, no reply | | the screen left the stack |
| `Goodbye()` | no reply | | the host stops using the application |
| signal `Invalidated(paths)` | `as` | | screens changed; empty list: all |
| property `ApiVersion` | `u` | | minor version implemented |

Answers should come within 200 ms. A handler that needs longer replies later (delayed reply); the host
waits up to the limit.

## Hello

The host sends:

| Key | Type | Meaning |
|---|---|---|
| `api` | u | minor version of the host |
| `host_version` | s | version of linauto-ui |
| `locale` | s | BCP 47 language of the car user interface; the application translates its texts itself |
| `templates` | as | template types the host draws |
| `features` | as | `paging`, `keyboard` (text input while the car allows it), `completions` ([completions](templates.md#completions) while typing), `trip` ([the card of the trip](templates.md#the-card-of-the-trip), `layout: "route"`, `move`) |
| `limits` | a{sv} | `list_rows` (rows per page), `rows`, `grid_items`, `actions` (per row), `tabs`, `pane_rows`, `messages`, `stack_depth` |
| `display` | a{sv} | `width_dp`, `height_dp`, `density`, `wide` (b) |

The application answers:

| Key | Type | Meaning |
|---|---|---|
| `api` | u | minor version of the application |
| `root` | s | path of the first screen (default `/`) |
| `features` | as | `conversations` (ResolveConversation works), `search` (has a search screen; a music application is then also searched by voice) |
| `search_path` | s | path of the search screen, if it is not `/search` |
| `mpris` | s | bus name of the application's own MPRIS player, if any |

## Context

Sent with every `GetScreen` and published as `org.linauto.Host1.Context`:

| Key | Type | Meaning |
|---|---|---|
| `night` | b | night colours are shown (use darker images if it matters) |
| `moving` | b | the car restricts interaction (until linauto reads vehicle data: any restriction bit) |
| `restrictions` | u | restrictions of the car: 1 no video, 2 no keyboard, 4 no voice input, 8 no settings, 16 limited message length |
| `locale` | s | as in Hello |
| `limits` | a{sv} | as in Hello |
| `width_class` | s | `wide` (main list and detail side by side) or `narrow` |
| `driver_side` | s | `left` or `right` |
| `account` | s | only in `GetScreen`: the account the user chose in this application ([templates.md](templates.md#accounts)); missing: all of them |

Speed, gear and position are not part of the context; an application that needs them subscribes to them
([../navigation-apps/vehicle.md](../navigation-apps/vehicle.md)).

## Paths

A path is any string of the application, at most 512 characters, without control characters (`/`,
`/chats`, `/chat/7f3a`). Rows push paths, tabs name paths, results push or replace paths.

## Errors

| Error | The host shows |
|---|---|
| `org.linauto.Error.NotFound` | the message of the error, or "Not available" |
| `org.linauto.Error.Unavailable` | the message (e.g. "No network"), or "Not available right now" |
| `org.linauto.Error.Denied` | "Not allowed" |
| `org.linauto.Error.InvalidArgs` | that the application did not understand the request |

Error messages are shown to the user: translate them, keep them short (160 characters are shown).
A screen without template shows the error and "Try again"; a failed action shows it as a notice.

## Versions

The major version is part of the interface name (`CarApp1`) and of `X-Linauto-Api`. The minor version is
`ApiVersion` and `api` in Hello. Until linauto is published, minor versions may change incompatibly; all
known applications move along. Additions are new keys, which older hosts ignore.

## org.linauto.Host1

The car user interface itself: bus name `org.linauto.Host`, object `/org/linauto/Host`. Description:
[org.linauto.Host1.xml](../../data/dbus/org.linauto.Host1.xml).

| Member | Purpose |
|---|---|
| property `ApiVersion` (u) | minor version |
| property `Connected` (b) | a car is connected |
| property `Context` (a{sv}) | the context above |
| signal `ContextChanged(a{sv})` | the context or the connection changed |
| `Open(app_id, path)` | asks to show a screen of an application: at once if the caller owns the application's bus name and the application is shown in the car, otherwise the car asks the user with a notice |
| `ResolveCaller(number) → a{sv}` | for linauto-session only: `name` of the caller as the visibility setting allows |
| `ShowSection(name)`, `Screenshot(path) → b` | diagnostics |

An application cannot bring itself to the front. To draw attention, send a notification
([messaging.md](messaging.md)).
