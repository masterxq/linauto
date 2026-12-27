// SPDX-License-Identifier: CC0-1.0
// linauto-car-demo: example of org.linauto.CarApp1 with liblinauto-car.
//
// Started by D-Bus activation when the car opens it; it has no window and
// quits a while after the host's Goodbye. All names and messages are test
// data. The screens under /test misbehave on purpose (slow, hanging,
// failing, flooding, crashing) to exercise the host.

#include <linauto-car/linauto-car.h>

#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QGuiApplication>
#include <QPainter>
#include <QRegularExpression>
#include <QTimer>

using namespace Linauto;

namespace
{

struct Msg {
    QString id;
    QString sender;
    QString text;
    QDateTime time;
    bool mine = false;
};

struct Chat {
    QString id;
    QString name;
    QColor colour;
    bool group = false;
    int unread = 0;
    QList<Msg> messages;
};

class Demo : public CarAppService
{
public:
    Demo()
    {
        setFeatures({QStringLiteral("conversations"), QStringLiteral("search")});
        const QDateTime now = QDateTime::currentDateTime();
        m_chats = {
            {QStringLiteral("c1"), QStringLiteral("Alice Example"), QColor(0x29, 0x80, 0xb9), false, 2,
             {{QStringLiteral("m1"), QStringLiteral("Alice Example"), QStringLiteral("Are we still meeting at noon?"), now.addSecs(-3600), false},
              {QStringLiteral("m2"), QString(), QStringLiteral("Yes, see you there."), now.addSecs(-3500), true},
              {QStringLiteral("m3"), QStringLiteral("Alice Example"), QStringLiteral("I am running ten minutes late."), now.addSecs(-300), false},
              {QStringLiteral("m4"), QStringLiteral("Alice Example"), QStringLiteral("Parking is on the north side."), now.addSecs(-240), false}}},
            {QStringLiteral("c2"), QStringLiteral("Test Group"), QColor(0x16, 0xa0, 0x85), true, 0,
             {{QStringLiteral("m1"), QStringLiteral("Bob Test"), QStringLiteral("Photos from the trip are online."), now.addDays(-1), false},
              {QStringLiteral("m2"), QStringLiteral("Carol Sample"), QStringLiteral("Thanks!"), now.addDays(-1).addSecs(60), false}}},
            {QStringLiteral("c3"), QStringLiteral("Dave Placeholder"), QColor(0xd3, 0x54, 0x00), false, 0,
             {{QStringLiteral("m1"), QString(), QStringLiteral("Call me when you arrive."), now.addDays(-3), true}}},
        };
        for (int i = 1; i <= 120; ++i)
            m_episodes << QStringLiteral("Episode %1").arg(i);
        m_quit.setSingleShot(true);
        m_quit.setInterval(30000);
        connect(&m_quit, &QTimer::timeout, qApp, &QCoreApplication::quit);
        connect(this, &CarAppService::hostConnectedChanged, this, [this] {
            if (hostConnected())
                m_quit.stop();
            else
                m_quit.start();
        });
        // Started for the car: quits if no host says Hello.
        m_quit.start();
    }

protected:
    QVariantMap hello(const QVariantMap &host) override
    {
        m_locale = host.value(QStringLiteral("locale")).toString();
        return CarAppService::hello(host);
    }

    QVariantMap screen(const QString &path, const QVariantMap &context) override
    {
        m_locale = context.value(QStringLiteral("locale"), m_locale).toString();
        if (path == QLatin1String("/"))
            return TabsTemplate()
                .add(t("Chats", "Chats"), QStringLiteral("/chats"), QStringLiteral("mail-message"))
                .add(t("Library", "Mediathek"), QStringLiteral("/library"), QStringLiteral("view-media-track"))
                .add(t("Tests", "Tests"), QStringLiteral("/test"), QStringLiteral("tools-report-bug"));
        if (path == QLatin1String("/chats"))
            return chats();
        if (path.startsWith(QLatin1String("/chat/")))
            return chat(path.mid(6));
        if (path == QLatin1String("/library"))
            return MediaBrowseTemplate(t("Library", "Mediathek"), true)
                .add(Row(QStringLiteral("new"), t("New episodes", "Neue Folgen")).image(Image(QStringLiteral("cover:new"), 1, QStringLiteral("cover"))).push(QStringLiteral("/episodes")).browsable())
                .add(Row(QStringLiteral("info"), t("About", "Über")).icon(QStringLiteral("help-about")).push(QStringLiteral("/about")))
                .add(Row(QStringLiteral("search"), t("Search", "Suchen")).icon(QStringLiteral("search")).push(QStringLiteral("/search")));
        if (path == QLatin1String("/episodes")) {
            MediaBrowseTemplate list(t("New episodes", "Neue Folgen"));
            for (int i = 0; i < 20; ++i)
                list.add(episode(i));
            list.paged(QStringLiteral("episodes"), uint(m_episodes.size()));
            return list;
        }
        if (path == QLatin1String("/about"))
            return PaneTemplate(t("About this demo", "Über diese Demo"))
                .add(t("Version", "Version"), QStringLiteral("1.0"))
                .add(t("Interface", "Schnittstelle"), QStringLiteral("org.linauto.CarApp1 %1.%2").arg(ApiMajor).arg(ApiMinor))
                .add(t("Data", "Daten"), t("Test data only", "Nur Testdaten"))
                .image(Image(QStringLiteral("cover:new"), 1, QStringLiteral("cover")))
                .addAction(Action(QStringLiteral("phone"), t("Open on phone", "Am Telefon öffnen")).kind(QStringLiteral("open-on-phone")));
        if (path == QLatin1String("/search")) {
            SearchTemplate s(t("Search episodes", "Folgen suchen"));
            s.query(m_query).hint(t("Episode number", "Nummer der Folge"));
            if (!m_query.isEmpty()) {
                for (int i = 0; i < m_episodes.size(); ++i)
                    if (m_episodes.at(i).contains(m_query, Qt::CaseInsensitive))
                        s.add(episode(i));
                s.empty(t("Nothing found", "Nichts gefunden"));
            }
            return s;
        }
        if (path.startsWith(QLatin1String("/test")))
            return test(path);
        fail(Error::NotFound, t("No such screen", "Diese Ansicht gibt es nicht"));
        return {};
    }

    QVariantList items(const QString &, const QString &list, uint offset, uint count) override
    {
        if (list != QLatin1String("episodes")) {
            fail(Error::NotFound, QStringLiteral("no such list"));
            return {};
        }
        QVariantList out;
        for (uint i = offset; i < offset + count && i < uint(m_episodes.size()); ++i)
            out << episode(int(i)).map();
        return out;
    }

    QVariantMap activate(const QString &path, const QString &action, const QVariantMap &args) override
    {
        const QString row = args.value(QStringLiteral("row")).toString();
        if (action == QLatin1String("play"))
            return Result::toast(t("Playing %1", "Spiele %1").arg(row));
        if (action == QLatin1String("mark-read") && path.startsWith(QLatin1String("/chat/"))) {
            if (Chat *c = find(path.mid(6)))
                c->unread = 0;
            invalidate({QStringLiteral("/chats"), path});
            return Result::invalidate({QStringLiteral("/chats"), path});
        }
        if (action == QLatin1String("call"))
            return Result::call(QStringLiteral("+15550100"));
        if (action == QLatin1String("phone"))
            return Result::openOnPhone();
        if (action == QLatin1String("incoming")) {
            QTimer::singleShot(3000, this, [this] { incoming(); });
            return Result::toast(t("A message arrives in 3 s", "In 3 s kommt eine Nachricht"));
        }
        if (action == QLatin1String("toggle")) {
            m_toggle = args.value(QStringLiteral("value"), !m_toggle).toBool();
            return Result::invalidate({path});
        }
        if (action == QLatin1String("flood")) {
            // 200 invalidations a second for 5 seconds.
            auto *timer = new QTimer(this);
            auto left = std::make_shared<int>(1000);
            connect(timer, &QTimer::timeout, this, [this, timer, left] {
                Q_EMIT Invalidated({QStringLiteral("/test")});
                if (--*left == 0)
                    timer->deleteLater();
            });
            timer->start(5);
            return Result::toast(QStringLiteral("flooding"));
        }
        if (action == QLatin1String("crash"))
            std::abort();
        if (action == QLatin1String("deep"))
            return Result::push(QStringLiteral("/test/deep/%1").arg(path.section(QLatin1Char('/'), 3).toInt() + 1));
        fail(Error::NotFound, QStringLiteral("no such action"));
        return {};
    }

    QVariantMap submitText(const QString &path, const QString &field, const QString &text) override
    {
        if (path == QLatin1String("/search") && field == QLatin1String("query")) {
            m_query = text.left(40);
            return Result::invalidate({path});
        }
        if (path.startsWith(QLatin1String("/chat/")) && field == QLatin1String("typing")) {
            m_reply = text;
            return Result::invalidate({path});
        }
        if (path == QLatin1String("/test/completions")) {
            m_address = text;
            m_townsKnown = false;
            QTimer::singleShot(700, this, [this, path, text] {
                if (m_address != text)
                    return;
                m_townsKnown = true;
                invalidate({path});
            });
            return Result::invalidate({path});
        }
        if (path.startsWith(QLatin1String("/chat/")) && field == QLatin1String("reply")) {
            Chat *c = find(path.mid(6));
            if (!c) {
                fail(Error::NotFound, QStringLiteral("no such chat"));
                return {};
            }
            c->messages << Msg{QStringLiteral("r%1").arg(c->messages.size()), QString(), text, QDateTime::currentDateTime(), true};
            c->unread = 0;
            invalidate({QStringLiteral("/chats"), path});
            return Result::toast(t("Sent", "Gesendet"));
        }
        fail(Error::NotFound, QStringLiteral("no such field"));
        return {};
    }

    QImage image(const QString &id, int sizePx) override
    {
        const int size = qBound(16, sizePx, 1024);
        QImage img(size, size, QImage::Format_ARGB32_Premultiplied);
        img.fill(Qt::transparent);
        QPainter p(&img);
        p.setRenderHint(QPainter::Antialiasing);
        if (id.startsWith(QLatin1String("avatar:"))) {
            const Chat *c = find(id.mid(7));
            if (!c)
                return {};
            p.setBrush(c->colour);
            p.setPen(Qt::NoPen);
            p.drawEllipse(img.rect());
            p.setPen(Qt::white);
            QFont f;
            f.setPixelSize(size * 2 / 5);
            f.setBold(true);
            p.setFont(f);
            p.drawText(img.rect(), Qt::AlignCenter, c->name.left(1));
            return img;
        }
        if (id.startsWith(QLatin1String("cover:"))) {
            QLinearGradient g(0, 0, size, size);
            g.setColorAt(0, QColor(0x3d, 0xae, 0xe9));
            g.setColorAt(1, QColor(0x8e, 0x44, 0xad));
            p.fillRect(img.rect(), g);
            p.setPen(Qt::white);
            QFont f;
            f.setPixelSize(size / 6);
            f.setBold(true);
            p.setFont(f);
            p.drawText(img.rect(), Qt::AlignCenter, id.mid(6));
            return img;
        }
        return {};
    }

    QString resolveConversation(const QString &id) override
    {
        return find(id) ? QStringLiteral("/chat/") + id : QString();
    }

private:
    QString t(const char *en, const char *de) const
    {
        return QString::fromUtf8(m_locale.startsWith(QLatin1String("de")) ? de : en);
    }

    Chat *find(const QString &id)
    {
        for (Chat &c : m_chats)
            if (c.id == id)
                return &c;
        return nullptr;
    }

    Row episode(int i) const
    {
        return Row(QString::number(i), m_episodes.at(i))
            .text(t("Demo podcast · 42 min", "Demo-Podcast · 42 min"))
            .image(Image(QStringLiteral("cover:%1").arg(i + 1), 1, QStringLiteral("cover")))
            .progress(i % 3 == 0 ? 0.4 : 0.0)
            .action(QStringLiteral("play"))
            .playable();
    }

    QVariantMap chats()
    {
        ListTemplate list(t("Chats", "Chats"));
        list.empty(t("No chats", "Keine Chats"));
        QList<const Chat *> order;
        for (const Chat &c : m_chats)
            order << &c;
        std::sort(order.begin(), order.end(), [](const Chat *a, const Chat *b) { return a->messages.last().time > b->messages.last().time; });
        for (const Chat *c : std::as_const(order)) {
            const Msg &last = c->messages.last();
            Row row(c->id, c->name);
            row.text(last.mine ? t("You: %1", "Du: %1").arg(last.text) : c->group ? last.sender + QStringLiteral(": ") + last.text : last.text)
                .image(Image(QStringLiteral("avatar:") + c->id, 1, QStringLiteral("avatar")))
                .time(last.time)
                .push(QStringLiteral("/chat/") + c->id)
                .preview(QStringLiteral("/chat/") + c->id)
                .privacy({c->name, c->unread ? t("New message", "Neue Nachricht") : QString(), false});
            if (c->unread)
                row.count(uint(c->unread));
            list.add(row);
        }
        list.addAction(Action(QStringLiteral("incoming"), t("Simulate message", "Nachricht simulieren")).icon(QStringLiteral("mail-receive")));
        return list;
    }

    QVariantMap chat(const QString &id)
    {
        Chat *c = find(id);
        if (!c) {
            fail(Error::NotFound, t("No such chat", "Diesen Chat gibt es nicht"));
            return {};
        }
        ConversationTemplate conv(c->id, c->name);
        conv.image(Image(QStringLiteral("avatar:") + c->id, 1, QStringLiteral("avatar"))).group(c->group).unread(uint(c->unread));
        for (const Msg &m : std::as_const(c->messages))
            conv.add(Message(m.id, m.mine ? QString() : m.sender, m.text, m.time, m.mine));
        conv.addAction(Action(QStringLiteral("reply"), t("Reply", "Antworten"))
                           .kind(QStringLiteral("reply"))
                           .icon(QStringLiteral("mail-reply-sender"))
                           .style(QStringLiteral("primary"))
                           .input(QStringLiteral("reply"), t("Reply to %1", "Antwort an %1").arg(c->name), true, QStringLiteral("typing")));
        if (c->unread)
            conv.addAction(Action(QStringLiteral("mark-read"), t("Mark read", "Gelesen")).kind(QStringLiteral("mark-read")).icon(QStringLiteral("dialog-ok")));
        if (!c->group)
            conv.addAction(Action(QStringLiteral("call"), t("Call", "Anrufen")).kind(QStringLiteral("call")).icon(QStringLiteral("call-start")));
        conv.set(QStringLiteral("completions"), words());
        return conv;
    }

    void incoming()
    {
        Chat *c = find(QStringLiteral("c1"));
        c->messages << Msg{QStringLiteral("n%1").arg(c->messages.size()), c->name, t("Here is a new test message.", "Hier ist eine neue Testnachricht."),
                           QDateTime::currentDateTime(), false};
        ++c->unread;
        invalidate({QStringLiteral("/chats"), QStringLiteral("/chat/c1")});
        // A notification as messengers send it: the conversation id lets the
        // car open the chat.
        QDBusMessage notify = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.Notifications"), QStringLiteral("/org/freedesktop/Notifications"),
                                                             QStringLiteral("org.freedesktop.Notifications"), QStringLiteral("Notify"));
        const QVariantMap hints{{QStringLiteral("desktop-entry"), QStringLiteral("org.linauto.CarDemo")},
                                {QStringLiteral("category"), QStringLiteral("im.received")},
                                {QStringLiteral("x-kde-conversation-id"), c->id},
                                {QStringLiteral("x-kde-public-summary"), c->name}};
        notify << QStringLiteral("Car Demo") << 0u << QStringLiteral("applications-development") << c->name << c->messages.last().text
               << QStringList{QStringLiteral("default"), QStringLiteral("Open")} << hints << -1;
        QDBusConnection::sessionBus().asyncCall(notify);
    }

    /// The last word of a reply.
    QVariantMap words() const
    {
        const qsizetype start = m_reply.lastIndexOf(QLatin1Char(' ')) + 1;
        const QString begun = m_reply.mid(start);
        QList<Completion> list;
        const QStringList known = t("tomorrow today traffic thanks later", "morgen Mittag heute danke später").split(QLatin1Char(' '));
        for (const QString &word : known)
            if (!begun.isEmpty() && word.startsWith(begun, Qt::CaseInsensitive))
                list << Completion{word, m_reply.left(start) + word + QLatin1Char(' '), QString()};
        return completions(QStringLiteral("typing"), m_reply, list);
    }

    /// Addresses: streets are known at once, towns come later, as from the network.
    QVariantMap addresses()
    {
        static const QStringList streets{QStringLiteral("Lindenstraße"), QStringLiteral("Lise-Meitner-Straße"), QStringLiteral("Lilienweg"), QStringLiteral("Friedrich-Ebert-Straße")};
        static const QStringList towns{QStringLiteral("Flensburg"), QStringLiteral("Frankfurt am Main"), QStringLiteral("Freiburg im Breisgau"), QStringLiteral("Lindau")};
        SearchTemplate s(QStringLiteral("Search with completions"), QStringLiteral("text"));
        s.query(m_address).hint(QStringLiteral("Address")).typing(QStringLiteral("typing"));
        // Street, number and the start of the town.
        static const QRegularExpression parts(QStringLiteral("^(\\D*?)(?:\\s+(\\d+\\w?))?(?:\\s+(\\D*))?$"));
        const QRegularExpressionMatch match = parts.match(m_address);
        const QString street = match.captured(1).trimmed();
        const QString number = match.captured(2);
        const QString town = match.captured(3);
        QList<Completion> list;
        if (!street.isEmpty()) {
            for (const QString &name : streets) {
                if (!name.startsWith(street, Qt::CaseInsensitive))
                    continue;
                if (name != street)
                    list << Completion{name, name + QLatin1Char(' ') + (number.isEmpty() ? QString() : number + QLatin1Char(' ')),
                                       number.isEmpty() ? QStringLiteral("digits") : QStringLiteral("letters")};
                if (!number.isEmpty())
                    s.add(Row(name, name + QLatin1Char(' ') + number).text(towns.first()).icon(QStringLiteral("mark-location")).action(QStringLiteral("play")));
            }
            if (m_townsKnown && !number.isEmpty() && !town.isEmpty())
                for (const QString &name : towns)
                    if (name != town.trimmed() && name.startsWith(town, Qt::CaseInsensitive))
                        list << Completion{name, street + QLatin1Char(' ') + number + QLatin1Char(' ') + name + QLatin1Char(' '), QString()};
        }
        s.set(QStringLiteral("completions"), completions(QStringLiteral("typing"), m_address, list));
        return s;
    }

    QVariantMap test(const QString &path)
    {
        if (path == QLatin1String("/test"))
            return ListTemplate(QStringLiteral("Tests"))
                .add(Section(QStringLiteral("Host robustness"))
                         .add(Row(QStringLiteral("slow"), QStringLiteral("Slow screen (2 s)")).push(QStringLiteral("/test/slow")))
                         .add(Row(QStringLiteral("hang"), QStringLiteral("Screen without answer")).push(QStringLiteral("/test/hang")))
                         .add(Row(QStringLiteral("error"), QStringLiteral("Screen with an error")).push(QStringLiteral("/test/error")))
                         .add(Row(QStringLiteral("unknown"), QStringLiteral("Unknown template")).push(QStringLiteral("/test/unknown")))
                         .add(Row(QStringLiteral("huge"), QStringLiteral("Oversized content")).push(QStringLiteral("/test/huge")))
                         .add(Row(QStringLiteral("markup"), QStringLiteral("Markup in texts")).push(QStringLiteral("/test/markup")))
                         .add(Row(QStringLiteral("deep"), QStringLiteral("Deep stack")).action(QStringLiteral("deep")))
                         .add(Row(QStringLiteral("flood"), QStringLiteral("Flood of invalidations")).action(QStringLiteral("flood")))
                         .add(Row(QStringLiteral("crash"), QStringLiteral("Crash the application")).action(QStringLiteral("crash"))))
                .add(Section(QStringLiteral("Elements"))
                         .add(Row(QStringLiteral("completions"), QStringLiteral("Search with completions")).push(QStringLiteral("/test/completions")))
                         .add(Row(QStringLiteral("changing"), QStringLiteral("List that changes every second")).push(QStringLiteral("/test/changing")))
                         .add(Row(QStringLiteral("toggle"), QStringLiteral("A switch")).toggle(m_toggle).action(QStringLiteral("toggle")))
                         .add(Row(QStringLiteral("long"), QStringLiteral("Long text")).push(QStringLiteral("/test/long")))
                         .add(Row(QStringLiteral("message"), QStringLiteral("Message")).push(QStringLiteral("/test/message"))));
        if (path == QLatin1String("/test/completions"))
            return addresses();
        if (path == QLatin1String("/test/changing")) {
            // Another value each time, and now and then a row more at the top.
            QTimer::singleShot(1000, this, [this, path] { invalidate({path}); });
            ++m_changes;
            ListTemplate list(QStringLiteral("Changing"));
            for (int i = m_changes / 4 % 5; i > 0; --i)
                list.add(Row(QStringLiteral("new%1").arg(i), QStringLiteral("New row %1").arg(i)));
            for (int i = 1; i <= 20; ++i) {
                Row row(QStringLiteral("r%1").arg(i), QStringLiteral("Row %1").arg(i));
                if (m_changes % 20 >= i)
                    row.text(QStringLiteral("Value %1").arg(m_changes), QStringLiteral("Came later"));
                list.add(row);
            }
            return list;
        }
        if (path == QLatin1String("/test/slow")) {
            const Deferred reply = defer();
            QTimer::singleShot(2000, this, [reply] { reply.reply(MessageTemplate(QStringLiteral("Slow screen"), QStringLiteral("This answer took 2 s.")).icon(QStringLiteral("chronometer"))); });
            return {};
        }
        if (path == QLatin1String("/test/hang")) {
            defer();
            return {};
        }
        if (path == QLatin1String("/test/error")) {
            fail(Error::Unavailable, QStringLiteral("No network (test)"));
            return {};
        }
        if (path == QLatin1String("/test/unknown"))
            return {{QStringLiteral("type"), QStringLiteral("hologram")}, {QStringLiteral("title"), QStringLiteral("Unknown")}};
        if (path == QLatin1String("/test/huge")) {
            ListTemplate list(QString(5000, QLatin1Char('T')));
            for (int i = 0; i < 1000; ++i)
                list.add(Row(QString::number(i), QStringLiteral("Row %1 ").arg(i) + QString(2000, QLatin1Char('x')))
                             .text(QString(1000, QLatin1Char('y')), QString(1000, QLatin1Char('z')))
                             .addAction(Action(QStringLiteral("a"), QStringLiteral("A")))
                             .addAction(Action(QStringLiteral("b"), QStringLiteral("B")))
                             .addAction(Action(QStringLiteral("c"), QStringLiteral("C"))));
            return list;
        }
        if (path == QLatin1String("/test/markup"))
            return ListTemplate(QStringLiteral("<b>Bold?</b>"))
                .add(Row(QStringLiteral("1"), QStringLiteral("<img src=\"file:///etc/hostname\"> image tag")).text(QStringLiteral("<a href=\"x\">link</a> &amp; entity") + QChar(0x202E) + QStringLiteral(" reversed")))
                .add(Row(QStringLiteral("2"), QStringLiteral("Line\nbreak\tand\x01" "control")));
        if (path == QLatin1String("/test/long"))
            return MessageTemplate(QStringLiteral("Long text"), QStringLiteral("This is a long text. ").repeated(200), true);
        if (path == QLatin1String("/test/message"))
            return MessageTemplate(QStringLiteral("Message"), QStringLiteral("A short message with two buttons."))
                .icon(QStringLiteral("dialog-information"))
                .addAction(Action(QStringLiteral("toggle"), QStringLiteral("Switch")).style(QStringLiteral("primary")))
                .addAction(Action(QStringLiteral("phone"), QStringLiteral("On phone")));
        if (path.startsWith(QLatin1String("/test/deep/")))
            return MessageTemplate(QStringLiteral("Level %1").arg(path.section(QLatin1Char('/'), 3)), QStringLiteral("Push one more level."))
                .addAction(Action(QStringLiteral("deep"), QStringLiteral("Deeper")).style(QStringLiteral("primary")));
        fail(Error::NotFound, QStringLiteral("no such test"));
        return {};
    }

    QList<Chat> m_chats;
    QStringList m_episodes;
    QString m_query;
    int m_changes = 0;
    QString m_address;
    QString m_reply;
    bool m_townsKnown = false;
    QString m_locale;
    bool m_toggle = false;
    QTimer m_quit;
};

}

int main(int argc, char **argv)
{
    // QGuiApplication for fonts in the generated images; no window.
    qputenv("QT_QPA_PLATFORM", "offscreen");
    QGuiApplication app(argc, argv);
    Demo demo;
    if (!demo.registerService(QStringLiteral("org.linauto.CarDemo")))
        return 1;
    return app.exec();
}
