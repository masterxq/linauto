# liblinauto-car for Qt applications

A small static library (Qt Core, Gui and DBus) with the application side of org.linauto.CarApp1: the
object on the bus with the caller check, delayed replies, merged `Invalidated`, images as memfd, and
builders for templates, elements and results. Package `liblinauto-car-dev`; nothing is needed at run time.

```cmake
find_package(LinautoCar 1 REQUIRED)
target_link_libraries(myapp PRIVATE Linauto::Car)
```

```cpp
#include <linauto-car/linauto-car.h>
using namespace Linauto;

class Car : public CarAppService
{
protected:
    QVariantMap screen(const QString &path, const QVariantMap &context) override
    {
        if (path == QLatin1String("/")) {
            ListTemplate list(tr("Chats"));
            for (const Chat &c : m_chats->recent())
                list.add(Row(c.id, c.name)
                             .text(c.preview)
                             .image(Image(QStringLiteral("avatar:") + c.id, c.avatarRev, QStringLiteral("avatar")))
                             .push(QStringLiteral("/chat/") + c.id)
                             .preview(QStringLiteral("/chat/") + c.id)
                             .count(c.unread)
                             .time(c.lastTime)
                             .privacy({c.name, tr("%n new message(s)", nullptr, c.unread), c.hidden}));
            return list;
        }
        fail(Error::NotFound, tr("Not available"));
        return {};
    }
    QVariantMap submitText(const QString &path, const QString &field, const QString &text) override
    {
        m_chats->send(path.mid(6), text);
        return Result::combine({Result::toast(tr("Sent")), Result::invalidate({path, QStringLiteral("/")})});
    }
    QImage image(const QString &id, int sizePx) override { return m_chats->avatar(id.mid(7)).scaled(sizePx, sizePx); }
    QString resolveConversation(const QString &id) override { return QStringLiteral("/chat/") + id; }
};

// at start, in the process that owns the data:
auto *car = new Car;
car->setFeatures({QStringLiteral("conversations")});
car->registerService(QStringLiteral("org.example.Chat.Car"));
// whenever data changes:
car->invalidate({QStringLiteral("/"), QStringLiteral("/chat/") + id});
```

| Class | |
|---|---|
| `CarAppService` | subclass it; `screen()` is required, `items()`, `activate()`, `submitText()`, `image()`, `resolveConversation()`, `screenClosed()`, `goodbye()`, `hello()`, for a navigation `mapSurface()`, `mapView()`, `mapZoom()` optional. `open(app, path)` asks the car to show a screen. Inside a handler `fail(error, message)` answers with an error, `defer()` returns a `Deferred` to answer later (`reply()`, `replyItems()`, `replyImage()`, `replyFd()`, `fail()`). `invalidate()` merges calls within 100 ms and sends nothing without a host. `hostConnected` is true between Hello and Goodbye. |
| `ListTemplate`, `MediaBrowseTemplate`, `SearchTemplate`, `GridTemplate`, `PaneTemplate`, `MessageTemplate`, `TabsTemplate`, `ConversationTemplate`, `MapTemplate` | templates ([templates.md](templates.md)) |
| `RouteTemplate`, `Shortcut` | the way ahead as a list whose rows can be moved (`ListTemplate::move`, `Row::role`, `Row::movable`), and the buttons beside it (`MapTemplate::trip`) |
| `Account`, `IndexEntry` | the accounts a list lets the driver choose from (`ListTemplate::accounts`; the choice comes back as `account` in the context of `screen()`), a letter to jump to in a long list (`ListTemplate::paged`) |
| `Row`, `Section`, `Action`, `Image`, `Message`, `Privacy` | elements |
| `completions()`, `Completion` | the value of the key `completions`: `search.set("completions", completions("typing", text, {{"Main Street", "Main Street ", "digits"}}))` ([templates.md](templates.md#completions)) |
| `Result::push`, `replace`, `pop`, `invalidate`, `toast`, `input`, `call`, `openOnPhone`, `combine` | results |
| `imageToFd()`, `bytesToFd()` | sealed memfds for `GetImage` |

Calls are answered only for the owner of `org.linauto.Host` (`LINAUTO_CAR_ANY_CALLER=1` lifts this for
development tools). The builders only fill `QVariantMap`s; any key can be set with `set()`.
