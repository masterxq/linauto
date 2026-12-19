# Conversations, notifications and privacy

## Notifications

Every notification of the phone reaches the car through Plasma's notification server. Messengers set the
same hints as for the lock screen:

| Hint | Use in the car |
|---|---|
| `desktop-entry` | the application; with a template application the notification leads into its screens |
| `x-kde-appname` | entry in the notification settings (notifyrc) |
| `category` | `im.received` and other `im`, `email`, `call` categories show a sender |
| `x-kde-conversation-id` | the conversation: tapping the notification in the car asks the application `ResolveConversation(id)` and opens the returned path above its root; without it (or if the application answers `NotFound`) the car shows the notification itself |
| `x-kde-public-summary` | shown at "only the sender" instead of the summary |
| `x-kde-lock-screen-visibility` | `full`, `sender`, `application`, `hidden`: limits the car like the lock screen |
| inline reply action | replies from the car's notification list (needs a notification server that offers `InvokeReply`) |

Replies inside a template application go directly to the application (`SubmitText`), with or without
notification server support.

## Privacy fields

The visibility setting for the car (notification settings of Plasma, "In the car", for all applications and
per application, only stricter) is applied by the host to everything an application shows:

| Level | Private rows | Conversation | Pane, message with `privacy` |
|---|---|---|---|
| Everything | as sent | messages | as sent |
| Only the sender | title (or `privacy.sender`), text `privacy.public` or "Content hidden" | title (or `privacy.sender`), `privacy.public`, number of received messages | title only |
| Only the application | left out; the list says how many are hidden | "Content hidden" | "Content hidden" |
| Nothing | left out | "Content hidden" | "Content hidden" |

"Do not disturb" of the phone counts as "Nothing" for private elements, and applications of the category
`messaging` ([registration.md](registration.md)) are not offered while it is on.

A row is private when it has `privacy` (even an empty map). `privacy` is
`{sender: s, public: s, sensitive: b}`:

- `sender`: what remains at "only the sender" (the chat or person), if the title is not that already.
- `public`: replacement text like `x-kde-public-summary` ("2 new messages").
- `sensitive`: the element shows at most the sender, whatever the setting (hidden chats, locked folders).

Rows without `privacy` (menus, settings, folders) are shown as they are. Mark every row whose title or
text shows a message, a name from the address book or other personal data. A conversation is always
private; its title counts as the sender. The application never learns the setting; it cannot loosen it.

## A messenger in short

0. `X-Linauto-Categories=messaging;` in the desktop entry.
1. Notifications with `desktop-entry`, `category: im.received`, `x-kde-conversation-id` and an inline reply.
2. `Hello` answers `features: ["conversations"]`.
3. `/` (or `/chats`): a `list` of chats, newest first, rows with `push` and `preview` to `/chat/<id>`,
   `privacy.sender` = chat name, `privacy.public` = "N new messages", `count` of unread messages, `time`.
4. `/chat/<id>`: a `conversation` with the newest messages, actions `reply` (with
   `input: {field: "reply", confirm: true}`), `mark-read` while unread, `call` if the application can call.
5. `SubmitText("/chat/<id>", "reply", text)` sends, returns `{toast: "Sent"}` and invalidates `/chat/<id>`
   and the list.
6. `ResolveConversation(id)` returns `/chat/<id>`.
7. `Invalidated` for the list and the open chat when messages arrive.
