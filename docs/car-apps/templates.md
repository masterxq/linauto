# Templates and elements

A template is an `a{sv}` with `type` and the keys of its type. Values are variants; lists of elements may be
`av` (each an `a{sv}`) or `aa{sv}`. Texts are plain text in the language of `locale`: markup is shown
as it is, line breaks only where noted, control and direction override characters are removed. Every text
has a length limit; longer texts are cut with "…". Times are `x` milliseconds since 1970 (UTC); the host
formats them in its language.

Limits of version 1 (also in `limits` of Hello):

| What | Limit |
|---|---|
| rows in a template | 200; more through pages of 50, up to 1000 in total |
| sections | 20 |
| actions per row / in the header / floating / buttons of pane and message / of a conversation | 2 / 2 / 2 / 2 / 4 |
| tabs | 4 |
| accounts | 30 |
| pane rows | 8 |
| messages of a conversation | the newest 50 |
| stack depth | 5 (a push beyond replaces the top screen) |
| titles / single lines / message texts / long texts | 200 / 300 / 4000 / 20000 characters |
| ids, paths, fields | 512 characters (longer: the element is dropped) |

## list

Rows in sections, as a list (or, for media, a grid).

| Key | Type | |
|---|---|---|
| `title` | s | title in the top bar |
| `rows` | rows | rows without heading |
| `sections` | `[{title, rows}]` | rows under headings |
| `actions` | actions | up to 2 in the top bar |
| `floating` | actions | up to 2 buttons over the list |
| `empty` | s | text while there are no rows |
| `paged` | `{list: s, count: u}` | more rows than the template holds: the host calls `GetItems(path, list, offset, 50)` while the user scrolls (`count` 0: unknown; fewer rows than asked end the list) |
| `paged.index` | `[{title: s, offset: u}]` | for long sorted lists: letters and the first row with each. The host shows the letters, jumps to them and fetches only the rows that are seen, by position; needs `count` and rows without sections, up to 100000 rows and 40 entries |
| `layout` | s | `route`: the way ahead, rows joined by a line through their icons, coloured by `role` |
| `move` | s | the user can put rows with `movable` in another order: this action says so, see below |
| `accounts` | `{entries, current}` | accounts to choose from, see below |

On wide displays rows with `preview` show the screen of that path beside the list (main list and detail,
e.g. chats and the chosen chat); on narrow displays tapping such a row opens the path.

### Moving rows

Rows with `movable` get a handle if there are at least two of them. While the user drags one the others make room;
rows without `movable` stay where they are and cannot be passed. With a rotary controller the handle is pressed, turned and
pressed again. Then `Activate(path, move, {row, before})` comes: `before` is the id of the row it stands before
now, empty at the end. The host keeps the new order on the display and fetches the template again after the
answer; after an error the old order returns and the error is shown. The ids of the rows must stay the same in
another order and must not occur twice.

This works in every `list` in rows, such as the queue of a player, also with `paged`; not in a grid and not
with an `index`. A row stays in its section: `before` is empty at the end of it, too.

### Accounts

A list that holds the content of several accounts (mailboxes, servers) offers them in `accounts`:
`entries` (`[{id: s, title: s, icon: s, count: u}]`, `count`: what is new) and `current`, the id of the one
shown. An entry with an empty id, the first one, stands for all accounts together. The host draws the choice:
side by side while they fit, else as a button that opens a list; with fewer than two accounts it draws nothing.
It remembers the choice and sends it as `account` in the context of every `GetScreen`; the path stays the same.
An application that does not know the account (any more) shows all of them and says so in `current`.
`GetItems` has no context: put the account into the name of a paged list. Use the name the user gave the
account rather than an address, others see the display too.

## media-browse

A `list` of a media tree: rows are `playable` (tapping calls `Activate`) or `browsable` (they push a path).
`layout: "grid"` shows covers in a grid. Playback runs in the application and is controlled through its
MPRIS player, which the host's media section shows.

## search

A `list` with a search field above: `query` (s, the current text), `hint` (s, placeholder), `field` (s,
default `query`). Tapping the field opens the host's text input; the text arrives as
`SubmitText(path, field, text)`. Answer with `invalidate` of the path and return the results in the next
template. Without the keyboard (the car forbids typing) the field offers nothing to type.
`typing` (s, optional): a second field name. During pauses in typing the text comes as
`SubmitText(path, typing, text)` too; the first three rows of the screen are shown above the keyboard as
suggestions and can be tapped there. An empty text means that everything was deleted.
`shortcuts`: up to 5 actions with icon and title below the field, for what is searched often.

Whole words while typing: [completions](#completions).

## completions

Texts the driver can take over while typing instead of writing them out, in any template whose text input
names a `typing` field: `search`, the `input` of an action and the `input` of a result. Taking one over only
changes the text in the field. It chooses nothing, sends nothing off and leaves the input open. The host
knows nothing about the words of the application; which ones fit is up to the application. The host may fill
free places with suggestions of its own, so a text taken over need not be one of `entries`.

`completions` (a{sv}, a key of the template beside `type`):

| Key | Type | |
|---|---|---|
| `field` | s | the `typing` field they are for |
| `for` | s | the typed text these completions were made for, exactly as `SubmitText` brought it, spaces included |
| `entries` | `[{title: s, text: s, next: s}]` | up to 6, the most important first; 3 are shown |

An entry: `title` is the label (missing: `text`). `text` is the whole text of the field afterwards; it need not begin
with what was typed ("lise 12" → "Lise-Meitner-Straße 12 ") and may end with a space; at most 300 characters,
longer ones are dropped. `next` (optional) is a wish for the keyboard once the entry is taken: `digits` or
`letters`. After `digits` the letters come back with the next space; the driver can switch at any time.

How it goes:

1. Send `completions` from the first template on, with empty `entries` if there is nothing yet. That keeps the
   place for them, so that nothing moves later, and makes the host send spaces at the end of the text, which it
   otherwise removes.
2. After a pause in typing (300 ms) `SubmitText(path, typing, text)` comes. Answer with `invalidate` of the path;
   the host then fetches the template at once.
3. What is found later follows with `Invalidated` and a template with all completions known by now. For the same
   `for`, an entry (known by its `text`) that is still in the list keeps its place, new ones fill the free places
   in order.
4. Entries can be taken only while `for` is the text in the field. While the driver types on, the old ones stay
   where they are, pale, until the answer for the new text; without anything for it, answer with empty `entries`.
5. When one is taken, `SubmitText` with the new text follows at once, without the pause.
   The text sent off in the end has no spaces around it.

The first three rows of a `search` are still shown, as suggestions that are chosen when tapped. On a display too low for
everything they give way to the keys and the completions. While the car forbids typing there are none. With
several inputs on a screen, give each its own `typing` name and send the completions of the one asked last.

Hosts that know completions say so in the `features` of Hello; others ignore the key.

## grid

Tiles in sections: `title`, `rows` or `sections` (tiles are rows; `image`, `title`, the first `text`
line, `badge`/`count`/`progress`), `actions`, `empty`.

## pane

Up to 8 lines of label and value with an image and up to two buttons: `title`, `subtitle` (s, a line below it), `rows` (`[{title, text}]`),
`image`, `actions`, `privacy` (the whole pane is content: hidden from "only the application" on).

## map

The root screen of an application of the category `navigation`, drawn over its map
([../navigation-apps/map.md](../navigation-apps/map.md)). Its other screens stand in a panel beside the free map;
a list with `preview` rows takes the whole page.

| Key | Type | |
|---|---|---|
| `search` | action | button at the top |
| `stop` | action | ends the guidance, beside the rest of the trip |
| `trip` | a{sv} | what a tap on the rest of the trip opens, see [below](#the-card-of-the-trip) |
| `buttons` | actions | up to 5 round buttons at the edge, only their icons; `style: "primary"` for one that stands out |
| `note` | s | a short line over the map ("Looking for the position") |
| `alert` | `{icon, title, text, actions}` | a question that needs an answer soon, with two buttons; `icon` and `text` optional; gone when the template comes without it |
| `attribution` | s | who made the map |

### The card of the trip

While somebody guides, the host shows arrival, time and distance in a card. With `trip` a tap on it opens a screen of the
application in this card, which grows upwards; the values stay where they are. Every other screen of the application then
stands in it too, below the shortcuts.

| Key | Type | |
|---|---|---|
| `trip.path` | s | the screen that is opened, best a `list` with `layout: "route"` |
| `trip.shortcuts` | `[{id, title, icon, path}]` | up to 5 buttons, only their icons (`title` is read out); they open their screen, or lead back to `trip.path` when it is open. The host marks the one that is open |

A result with `push` or `replace` of `trip.path` leads back to it instead of opening it again. The host closes the
screens when the guidance ends. How high the card is, where the turn goes meanwhile and what a small display leaves out
is up to the host. Hosts that can do this name `trip` in the `features` of Hello; others ignore the keys.

## message, long-message

`message`: `title`, `text` (two lines, line breaks kept), `icon` or `image`, `loading` (b, a progress
indicator), `actions` (2). `long-message`: `title`, `text` (scrolling, line breaks kept), `actions` (2).
Both take `privacy` like a pane.

## tabs

Two to four tabs, each the path of another screen: `tabs` (`[{title, path, icon}]`), `current` (path of the
selected tab). The screens of the tabs are fetched as the user selects them; their header actions appear
beside the tabs.

## conversation

| Key | Type | |
|---|---|---|
| `id` | s | the conversation id (as in `x-kde-conversation-id`) |
| `title` | s | name of the chat or person; counts as the sender |
| `image` | image | avatar |
| `group` | b | show the sender of each message |
| `messages` | `[{id, sender, text, time, mine, attachment, failed, sim}]` | oldest first; `text` keeps line breaks; `attachment` is a placeholder text ("Photo"); `sim` as below |
| `sim` | s | SMS: identifier (ICCID) of the SIM a reply goes through |
| `unread` | u | |
| `actions` | actions | up to 4, e.g. `reply` (with `input`), `mark-read`, `call` |
| `privacy` | privacy | optional; a conversation is always private (hidden from "only the application" on) |

Everything except the title is content. See [messaging.md](messaging.md).

## Elements

### Row

| Key | Type | |
|---|---|---|
| `id` | s | required; passed as `row` in `Activate` |
| `title` | s | |
| `text` | s or as | up to two lines |
| `icon` | s | icon name of the icon theme, drawn in one colour |
| `image` | image | instead of the icon |
| `push` | s | tapping opens this path |
| `action` | s | tapping calls `Activate(path, action, {row})` (if no `push`) |
| `preview` | s | path shown beside the list on wide displays |
| `actions` | actions | up to 2 buttons at the end of the row: the icon, or without one the title |
| `role` | s | with `layout: "route"`: `start`, `stop` or `end`, for the colour of the icon; without it the icon is grey |
| `movable` | b | the user can move the row (`move` of the list) |
| `trailing` | a{sv} | one of `toggle` (b), `radio` (b), `badge` (s), `count` (u), `progress` (d, 0-1), `value` (s, a short text) |
| `time` | x | shown at the end |
| `sim` | s | SMS and calls: identifier (ICCID) of the SIM; its icon is shown if the phone has several |
| `enabled` | b | default true |
| `playable`, `browsable` | b | media trees |
| `privacy` | privacy | marks the row as private ([messaging.md](messaging.md)) |

Tapping a row with `toggle` or `radio` calls `Activate(path, action, {row, value})` with the new value.

### Action

| Key | Type | |
|---|---|---|
| `id` | s | required |
| `title` | s | up to 60 characters; title or icon required |
| `icon` | s | icon name |
| `style` | s | `primary`, `normal`, `destructive` |
| `kind` | s | `reply`, `call`, `navigate`, `play`, `mark-read`, `open-on-phone`: lets the host treat equal actions equally. `mark-read` on a conversation or message is not a button: the host activates it when it shows the content |
| `enabled` | b | |
| `input` | `{field, prompt, confirm, typing}` | the host asks for text first and calls `SubmitText(path, field, text)` instead of `Activate`; `confirm` (default true) shows the text again with "Send"; `typing` as in [search](#search) |

### Image

`{id: s, rev: u, kind: s, aspect: d}`: the host calls `GetImage(id, size_px)` with the pixel size it draws
and keeps the image until `rev` changes. `kind`: `avatar` (round), `cover`, `photo`, `icon`. Alternatively
`{url: "file:///…", kind}` for a local file. Remote URLs are not loaded.

`GetImage` returns the MIME type and a file descriptor with PNG, JPEG or SVG data: a sealed memfd (read
from offset 0, the size is known) is best; a file works the same; a pipe is read until it ends, at most
2 s. At most 8 MiB and 4096 pixels per side. Answer images about the asked size.

## Results

`Activate` and `SubmitText` return an `a{sv}` the host carries out:

| Key | Type | |
|---|---|---|
| `push` | s | open a path |
| `replace` | s | replace the shown screen |
| `pop` | u | close screens (at most to the root) |
| `invalidate` | as | fetch these paths again (empty list: all screens of the application) |
| `toast` | s | a short notice |
| `input` | `{field, prompt, confirm, typing, suggestions}` | ask for text; `typing` as in [search](#search); `suggestions` (up to 6) are offered beside the prepared replies |
| `call` | s | call this number with the phone function of the car |
| `open-on-phone` | b | tell the user to continue on the phone |

An empty result does nothing.
