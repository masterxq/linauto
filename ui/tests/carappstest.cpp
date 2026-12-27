// SPDX-License-Identifier: GPL-3.0-or-later
// org.linauto.CarApp1 between the host (CarApps) and an application built
// with liblinauto-car, over a private session bus: activation and Hello,
// templates checked and filtered by the visibility setting, time limits,
// floods of Invalidated, an application leaving the bus, images, callers
// that are not the host.
#include "applist.h"
#include "car.h"
#include "carapps.h"
#include "carmap.h"
#include "cartemplate.h"
#include "host.h"
#include "hostinterface.h"
#include "media.h"
#include "musicapps.h"
#include "messengers.h"
#include "privacy.h"
#include "session.h"
#include "settings.h"
#include "telephony.h"

#include <linauto-car/linauto-car.h>

#include <QDBusConnectionInterface>
#include <QElapsedTimer>
#include <QRegularExpression>
#include <QTimer>
#include <tuple>
#include <QDBusReply>
#include <QDir>
#include <QFile>
#include <QSignalSpy>
#include <QTemporaryDir>
#include <QTest>

#include <sys/socket.h>
#include <unistd.h>

using namespace Linauto;

namespace
{

class NoContacts : public ContactSource
{
public:
    void setActive(bool) override {}
    QList<Contact> contacts() const override { return {}; }
};

class NoSms : public SmsSource
{
public:
    QString ownerApp() const override { return QStringLiteral("org.kde.spacebar"); }
    bool available() const override { return false; }
    void setActive(bool) override {}
    void fetchChats() override {}
    void fetchMessages(const QStringList &, int) override {}
    void send(const QStringList &, const QString &, const QStringList &) override {}
    void markRead(const QStringList &) override {}
};

class NoHistory : public CallHistorySource
{
public:
    void setActive(bool) override {}
    void fetch() override {}
};

const QString AppBus = QStringLiteral("org.linauto.TestApp");
const QString AppId = QStringLiteral("org.linauto.TestApp");

/// The application side, on its own connection.
class TestApp : public CarAppService
{
public:
    int screens = 0;
    int delayMs = 0;
    bool hang = false;
    QVariantMap lastHello;
    QStringList accounts;
    QStringList closed;
    int goodbyes = 0;
    QString imageMode = QStringLiteral("png");
    int maps = 0;
    QVariantMap view;
    int zoomed = 0;
    QStringList typed;
    QVariantMap completions;
    /// Rows of a paged list as the root, 20 of them in the template.
    int rows = 0;
    bool index = false;
    QString value = QStringLiteral("old");
    QList<uint> fetched;
    /// The rows of the root as stops that can be moved.
    QStringList stops;
    QString before;
    bool noMove = false;
    QStringList refused;
    /// So many stops in the template, the others as pages.
    int stopsAtOnce = 0;

    QVariantMap numbered(int i) const
    {
        return Row(QStringLiteral("r%1").arg(i), QStringLiteral("Row %1").arg(i)).text(value).privacy({QStringLiteral("Someone"), QStringLiteral("New"), false});
    }

protected:
    QVariantList items(const QString &, const QString &list, uint offset, uint count) override
    {
        fetched << offset;
        QVariantList out;
        if (list == QLatin1String("stops")) {
            const QStringList some = stops.mid(offset, count);
            for (const QString &s : some)
                out << QVariant(Row(s, s).movable());
            return out;
        }
        for (uint i = offset; i < qMin(offset + count, uint(rows)); ++i)
            out << numbered(int(i));
        return out;
    }
    QVariantMap hello(const QVariantMap &host) override
    {
        lastHello = host;
        return CarAppService::hello(host);
    }
    QVariantMap screen(const QString &path, const QVariantMap &context) override
    {
        ++screens;
        if (hang) {
            defer();
            return {};
        }
        QVariantMap t;
        if (path == QLatin1String("/"))
            t = ListTemplate(QStringLiteral("Chats"))
                    .add(Row(QStringLiteral("c1"), QStringLiteral("Alice Example"))
                             .text(QStringLiteral("secret text"))
                             .image(Image(QStringLiteral("avatar:c1"), 1, QStringLiteral("avatar")))
                             .push(QStringLiteral("/chat/c1"))
                             .privacy({QStringLiteral("Alice Example"), QStringLiteral("New message"), false}))
                    .add(Row(QStringLiteral("settings"), QStringLiteral("Settings")).push(QStringLiteral("/settings")))
                    .addAction(Action(QStringLiteral("refresh"), QStringLiteral("Refresh")));
        else if (path == QLatin1String("/chat/c1"))
            t = ConversationTemplate(QStringLiteral("c1"), QStringLiteral("Alice Example"))
                    .add(Message(QStringLiteral("m1"), QStringLiteral("Alice Example"), QStringLiteral("secret text"), QDateTime::currentDateTime()))
                    .addAction(Action(QStringLiteral("reply"), QStringLiteral("Reply")).kind(QStringLiteral("reply")).input(QStringLiteral("reply"), QStringLiteral("Reply")));
        else {
            fail(Error::NotFound, QStringLiteral("no such screen"));
            return {};
        }
        if (path == QLatin1String("/") && !accounts.isEmpty()) {
            const QString wanted = context.value(QStringLiteral("account")).toString();
            QList<Account> list{Account(QString(), QStringLiteral("All"))};
            for (const QString &a : std::as_const(accounts))
                list << Account(a, a.toUpper()).count(2);
            t = ListTemplate(QStringLiteral("Mail")).accounts(list, accounts.contains(wanted) ? wanted : QString());
        }
        if (path == QLatin1String("/") && !stops.isEmpty()) {
            RouteTemplate r(QStringLiteral("Way"));
            r.move(QStringLiteral("move"));
            if (stopsAtOnce > 0)
                r.paged(QStringLiteral("stops"));
            const QStringList now = stopsAtOnce > 0 ? stops.mid(0, stopsAtOnce) : stops;
            for (const QString &s : now)
                r.add(Row(s, s).role(s == stops.last() ? QStringLiteral("end") : QStringLiteral("stop")).movable());
            t = r;
        }
        if (path == QLatin1String("/") && rows > 0) {
            ListTemplate l(QStringLiteral("Long"));
            for (int i = 0; i < 20 && !index; ++i)
                l.add(Row(QStringLiteral("r%1").arg(i), QStringLiteral("Row %1").arg(i)).text(value));
            t = index ? l.paged(QStringLiteral("all"), uint(rows), {IndexEntry{QStringLiteral("A"), 0}, IndexEntry{QStringLiteral("B"), 60}}) : l.paged(QStringLiteral("all"));
        }
        if (!completions.isEmpty())
            t.insert(QStringLiteral("completions"), completions);
        if (delayMs > 0) {
            const Deferred d = defer();
            QTimer::singleShot(delayMs, this, [d, t] { d.reply(t); });
            return {};
        }
        return t;
    }
    QVariantMap activate(const QString &path, const QString &action, const QVariantMap &args) override
    {
        if (action == QLatin1String("move")) {
            if (noMove || refused.contains(args.value(QStringLiteral("row")).toString())) {
                fail(Error::Unavailable, QStringLiteral("no way there"));
                return {};
            }
            before = args.value(QStringLiteral("before")).toString();
            const QString row = args.value(QStringLiteral("row")).toString();
            stops.removeOne(row);
            stops.insert(before.isEmpty() ? stops.size() : stops.indexOf(before), row);
            return {};
        }
        if (action == QLatin1String("refresh"))
            return Result::combine({Result::toast(QStringLiteral("done")), Result::invalidate({path})});
        return CarAppService::activate(path, action, {});
    }
    QVariantMap submitText(const QString &, const QString &field, const QString &text) override
    {
        if (field == QLatin1String("typing")) {
            typed << text;
            return {};
        }
        return Result::toast(field + QLatin1Char(':') + text);
    }
    QImage image(const QString &id, int sizePx) override
    {
        if (imageMode == QLatin1String("pipe")) {
            // A pipe whose writer never closes: the host gives up.
            int fds[2];
            if (pipe(fds) != 0)
                return {};
            m_keep = fds[1];
            const Deferred d = defer();
            d.replyFd(QStringLiteral("image/png"), QDBusUnixFileDescriptor(fds[0]));
            ::close(fds[0]);
            return {};
        }
        if (imageMode == QLatin1String("huge")) {
            QImage big(5000, 5000, QImage::Format_RGB32);
            big.fill(Qt::red);
            return big;
        }
        if (!id.startsWith(QLatin1String("avatar:")))
            return {};
        QImage img(sizePx * 2, sizePx * 2, QImage::Format_RGB32);
        img.fill(Qt::blue);
        return img;
    }
    QString resolveConversation(const QString &id) override
    {
        return id == QLatin1String("c1") ? QStringLiteral("/chat/c1") : QString();
    }
    void screenClosed(const QString &path) override
    {
        closed << path;
    }
    void goodbye() override
    {
        ++goodbyes;
    }
    void mapSurface(const QDBusUnixFileDescriptor &connection, const QVariantMap &v) override
    {
        if (connection.isValid())
            ++maps;
        view = v;
    }
    void mapView(const QVariantMap &v) override
    {
        view = v;
    }
    void mapZoom(int steps) override
    {
        zoomed += steps;
    }

public:
    int m_keep = -1;
};

/// The compositor, as far as the map goes.
class FakeCar : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.linauto.Car1")
    Q_PROPERTY(bool MapReady MEMBER ready)

public:
    bool ready = false;
    bool shown = false;
    int connections = 0;
    QDBusConnection bus{QString()};

    void setReady(bool on)
    {
        ready = on;
        auto msg = QDBusMessage::createSignal(QStringLiteral("/org/linauto/Car"), QStringLiteral("org.freedesktop.DBus.Properties"), QStringLiteral("PropertiesChanged"));
        msg << QStringLiteral("org.linauto.Car1") << QVariantMap{{QStringLiteral("MapReady"), on}} << QStringList();
        bus.send(msg);
    }

public Q_SLOTS:
    QDBusUnixFileDescriptor MapConnection()
    {
        ++connections;
        int fds[2];
        if (socketpair(AF_UNIX, SOCK_STREAM, 0, fds) != 0)
            return {};
        QDBusUnixFileDescriptor fd(fds[1]);
        ::close(fds[0]);
        ::close(fds[1]);
        return fd;
    }
    void ShowMap(bool on)
    {
        shown = on;
    }
};

}

class CarAppsTest : public QObject
{
    Q_OBJECT

private:
    QTemporaryDir m_dir;
    CarPrivacy *m_privacy = nullptr;
    SessionState *m_session = nullptr;
    Settings *m_settings = nullptr;
    NoContacts m_contacts;
    NoSms m_sms;
    NoHistory m_history;
    Telephony *m_telephony = nullptr;
    Media *m_media = nullptr;
    Notifications *m_notifications = nullptr;
    AppList *m_appList = nullptr;
    Host *m_host = nullptr;
    CarApps *m_apps = nullptr;
    HostInterface *m_hostInterface = nullptr;
    TestApp *m_app = nullptr;
    QDBusConnection m_appBus{QString()};

    void addMusic(const QString &id, const char *name)
    {
        QFile f(m_dir.path() + QStringLiteral("/data/applications/") + id + QStringLiteral(".desktop"));
        QVERIFY(f.open(QIODevice::WriteOnly));
        f.write(QByteArray("[Desktop Entry]\nType=Application\nName=") + name + "\nExec=true\nX-Linauto-Car=template\nX-Linauto-BusName=" + id.toUtf8()
                + "\nX-Linauto-Api=1\nX-Linauto-Categories=media;\n");
    }

    CarScreen *openRoot()
    {
        CarScreen *s = m_apps->open(AppId, QString());
        s->setShown(true);
        return s;
    }

private Q_SLOTS:
    void initTestCase()
    {
        QVERIFY(m_dir.isValid());
        QVERIFY(QDBusConnection::sessionBus().isConnected());
        qputenv("XDG_CONFIG_HOME", (m_dir.path() + QStringLiteral("/config")).toUtf8());
        qputenv("XDG_DATA_DIRS", (m_dir.path() + QStringLiteral("/data")).toUtf8());
        qputenv("XDG_DATA_HOME", (m_dir.path() + QStringLiteral("/home-data")).toUtf8());
        QDir().mkpath(m_dir.path() + QStringLiteral("/data/applications"));
        QDir().mkpath(m_dir.path() + QStringLiteral("/config"));
        QFile desktop(m_dir.path() + QStringLiteral("/data/applications/") + AppId + QStringLiteral(".desktop"));
        QVERIFY(desktop.open(QIODevice::WriteOnly));
        desktop.write("[Desktop Entry]\nType=Application\nName=Test App\nExec=true\nX-Linauto-Car=template\nX-Linauto-BusName=org.linauto.TestApp\n"
                      "X-Linauto-Api=1\n");
        desktop.close();
        QFile other(m_dir.path() + QStringLiteral("/data/applications/org.linauto.Future.desktop"));
        QVERIFY(other.open(QIODevice::WriteOnly));
        other.write("[Desktop Entry]\nType=Application\nName=Future\nExec=true\nX-Linauto-Car=template\nX-Linauto-BusName=org.linauto.Future\nX-Linauto-Api=2\n");
        other.close();
        QFile chat(m_dir.path() + QStringLiteral("/data/applications/org.linauto.Chat.desktop"));
        QVERIFY(chat.open(QIODevice::WriteOnly));
        chat.write("[Desktop Entry]\nType=Application\nName=Zchat\nExec=true\nIcon=chat\nX-Linauto-Icon=chat-car\nX-Linauto-Car=template\n"
                   "X-Linauto-BusName=org.linauto.Chat\nX-Linauto-Api=1\nX-Linauto-Categories=messaging;nonsense;media;\n");
        chat.close();
        addMusic(QStringLiteral("org.linauto.Music"), "Zmusic");
    }

    void init()
    {
        QFile::remove(m_dir.path() + QStringLiteral("/config/plasmanotifyrc"));
        m_appBus = QDBusConnection::connectToBus(QDBusConnection::SessionBus, QStringLiteral("app"));
        QVERIFY(m_appBus.isConnected());
        m_app = new TestApp;
        QVERIFY(m_app->registerService(AppBus, m_appBus));
        m_privacy = new CarPrivacy(false);
        m_session = new SessionState;
        m_settings = new Settings(false);
        m_telephony = new Telephony;
        m_media = new Media;
        m_notifications = new Notifications;
        m_appList = new AppList(m_privacy);
        m_host = new Host(m_privacy, m_session, &m_contacts, &m_sms, &m_history, m_telephony, m_media, m_notifications, m_appList);
        m_apps = new CarApps(m_host, m_session, m_settings);
        m_hostInterface = new HostInterface(m_host, m_session, m_apps);
        QVERIFY(m_hostInterface->registerOn(QDBusConnection::sessionBus()));
        m_privacy->set(QString(), CarPrivacy::Full);
        m_session->simulate({{QStringLiteral("Connected"), true}, {QStringLiteral("DoNotDisturb"), false}});
        QCOMPARE(m_apps->count(), 4);
    }

    void cleanup()
    {
        delete m_apps;
        delete m_hostInterface;
        QDBusConnection::sessionBus().unregisterService(QStringLiteral("org.linauto.Host"));
        QDBusConnection::sessionBus().unregisterObject(QStringLiteral("/org/linauto/Host"));
        delete m_host;
        delete m_appList;
        delete m_notifications;
        delete m_media;
        delete m_telephony;
        delete m_settings;
        delete m_session;
        delete m_privacy;
        m_appBus.unregisterService(AppBus);
        m_appBus.unregisterObject(QStringLiteral("/org/linauto/CarApp"));
        delete m_app;
        QDBusConnection::disconnectFromBus(QStringLiteral("app"));
    }

    void listsApplications()
    {
        QCOMPARE(m_apps->data(m_apps->index(0), CarApps::NameRole).toString(), QStringLiteral("Future"));
        QVERIFY(!m_apps->data(m_apps->index(0), CarApps::CompatibleRole).toBool());
        QCOMPARE(m_apps->data(m_apps->index(1), CarApps::AppIdRole).toString(), AppId);
        QVERIFY(m_apps->data(m_apps->index(1), CarApps::CompatibleRole).toBool());
        // Another major version is not called.
        CarScreen *s = m_apps->open(QStringLiteral("org.linauto.Future"), QString());
        QVERIFY(!s->error().isEmpty());
    }

    void carIconAndCategories()
    {
        QCOMPARE(m_apps->data(m_apps->index(2), CarApps::AppIdRole).toString(), QStringLiteral("org.linauto.Chat"));
        // X-Linauto-Icon wins over Icon; without it Icon is used.
        QCOMPARE(m_apps->data(m_apps->index(2), CarApps::IconRole).toString(), QStringLiteral("chat-car"));
        QCOMPARE(AppList::appIcon(QStringLiteral("org.linauto.Chat")), QStringLiteral("chat-car"));
        CarAppInfo info;
        QVERIFY(CarAppInfo::read(m_dir.path() + QStringLiteral("/data/applications/org.linauto.Chat.desktop"), info));
        QCOMPARE(info.categories, QStringList({QStringLiteral("messaging"), QStringLiteral("media")}));
        QVERIFY(info.messaging());
    }

    void messagingHiddenByDoNotDisturb()
    {
        const QString chat = QStringLiteral("org.linauto.Chat");
        QVERIFY(m_apps->has(chat));
        CarScreen *s = m_apps->open(chat, QString());
        QVERIFY(s);
        QSignalSpy reset(m_apps, &CarApps::reset);
        QSignalSpy count(m_apps, &CarApps::countChanged);
        m_session->simulate({{QStringLiteral("DoNotDisturb"), true}});
        // Not listed, not opened, its screens closed; others stay.
        QCOMPARE(m_apps->count(), 3);
        QCOMPARE(count.size(), 1);
        QCOMPARE(reset.size(), 1);
        QVERIFY(!m_apps->has(chat));
        QVERIFY(m_apps->has(AppId));
        QVERIFY(!m_apps->open(chat, QString()));
        QSignalSpy failed(m_apps, &CarApps::conversationFailed);
        m_apps->resolveConversation(chat, QStringLiteral("c1"));
        QCOMPARE(failed.size(), 1);
        QSignalSpy asked(m_apps, &CarApps::openAsked);
        m_apps->requestOpen(chat, QStringLiteral("/"), QString());
        QCOMPARE(asked.size(), 0);
        m_session->simulate({{QStringLiteral("DoNotDisturb"), false}});
        QCOMPARE(m_apps->count(), 4);
        QVERIFY(m_apps->has(chat));
    }

    void standardMessenger()
    {
        const QString chat = QStringLiteral("org.linauto.Chat");
        m_settings->setMessenger(QString());
        Messengers messengers(m_host, m_session, m_apps, nullptr, m_settings);
        // SMS and the messaging application, by name; nothing is guessed.
        QCOMPARE(messengers.list().size(), 2);
        QCOMPARE(messengers.list().at(0).toMap().value(QStringLiteral("id")).toString(), Messengers::Sms);
        QCOMPARE(messengers.list().at(1).toMap().value(QStringLiteral("id")).toString(), chat);
        QCOMPARE(messengers.list().at(1).toMap().value(QStringLiteral("icon")).toString(), QStringLiteral("chat-car"));
        QVERIFY(!messengers.has(AppId));
        QCOMPARE(messengers.standard(), QString());
        // The choice is kept and nothing else changes it.
        messengers.choose(QStringLiteral("org.linauto.Unknown"));
        QCOMPARE(messengers.standard(), QString());
        QSignalSpy changed(&messengers, &Messengers::changed);
        messengers.choose(chat);
        QCOMPARE(changed.size(), 1);
        QCOMPARE(messengers.standard(), chat);
        QCOMPARE(m_settings->messenger(), chat);
        // "Do not disturb": no messenger at all; afterwards the choice holds.
        m_session->simulate({{QStringLiteral("DoNotDisturb"), true}});
        QVERIFY(messengers.list().isEmpty());
        QCOMPARE(messengers.standard(), QString());
        m_session->simulate({{QStringLiteral("DoNotDisturb"), false}});
        QCOMPARE(messengers.standard(), chat);
        // A chosen messenger that is gone: ask again.
        m_settings->setMessenger(QStringLiteral("org.linauto.Gone"));
        QCOMPARE(messengers.standard(), QString());
        m_settings->setMessenger(QString());
    }

    void musicApplications()
    {
        const QString music = QStringLiteral("org.linauto.Music");
        const QString radio = QStringLiteral("org.linauto.Radio");
        m_settings->setMusicApp(QString());
        {
            MusicApps one(m_apps, m_media, m_settings);
            // A messenger that also names "media" is none; the only one
            // needs no choice.
            QCOMPARE(one.libraries().size(), 1);
            QCOMPARE(one.standard(), music);
            QVERIFY(!one.has(QStringLiteral("org.linauto.Chat")));
        }
        addMusic(radio, "Radio");
        CarApps apps(m_host, m_session, m_settings);
        apps.setActive(false);
        apps.setActive(true);
        MusicApps two(&apps, m_media, m_settings);
        QCOMPARE(two.libraries().size(), 2);
        QCOMPARE(two.standard(), QString());
        QSignalSpy changed(&two, &MusicApps::changed);
        two.choose(QStringLiteral("org.linauto.Unknown"));
        QCOMPARE(two.standard(), QString());
        two.choose(radio);
        QCOMPARE(two.standard(), radio);
        QCOMPARE(m_settings->musicApp(), radio);
        QCOMPARE(changed.size(), 1);
        QCOMPARE(MusicApps::installed().size(), 2);
        m_settings->setMusicApp(QString());
        QVERIFY(QFile::remove(m_dir.path() + QStringLiteral("/data/applications/") + radio + QStringLiteral(".desktop")));
    }

    void helloAndRoot()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        QCOMPARE(s->path(), QStringLiteral("/"));
        QCOMPARE(m_app->lastHello.value(QStringLiteral("api")).toUInt(), CarTemplate::ApiMinor);
        QVERIFY(m_app->lastHello.value(QStringLiteral("templates")).toStringList().contains(QStringLiteral("conversation")));
        QVERIFY(m_app->hostConnected());
        const QVariantList rows = s->content().value(QStringLiteral("sections")).toList().first().toMap().value(QStringLiteral("rows")).toList();
        QCOMPARE(rows.size(), 2);
        QCOMPARE(rows.first().toMap().value(QStringLiteral("text")).toStringList(), QStringList{QStringLiteral("secret text")});
        QVERIFY(rows.first().toMap().value(QStringLiteral("image")).toMap().value(QStringLiteral("source")).toString().startsWith(AppId + QStringLiteral("/1/")));
        m_apps->close(s);
    }

    void accounts()
    {
        const auto shown = [](CarScreen *s) { return s->content().value(QStringLiteral("accounts")).toMap(); };
        // One account: nothing to choose.
        m_app->accounts = QStringList{QStringLiteral("work")};
        CarScreen *s = openRoot();
        QVERIFY(shown(s).isEmpty());
        m_app->accounts << QStringLiteral("home");
        s->refresh();
        QTRY_COMPARE(shown(s).value(QStringLiteral("entries")).toList().size(), 3);
        QCOMPARE(shown(s).value(QStringLiteral("current")).toString(), QString());
        s->chooseAccount(QStringLiteral("home"));
        QTRY_COMPARE(shown(s).value(QStringLiteral("current")).toString(), QStringLiteral("home"));
        // Kept for the next time.
        m_apps->close(s);
        s = openRoot();
        QTRY_COMPARE(shown(s).value(QStringLiteral("current")).toString(), QStringLiteral("home"));
        // An account that is gone: all of them again.
        m_app->accounts = QStringList{QStringLiteral("work"), QStringLiteral("club")};
        s->refresh();
        QTRY_COMPARE(shown(s).value(QStringLiteral("current")).toString(), QString());
        m_app->accounts.clear();
        s->chooseAccount(QString());
        m_apps->close(s);
    }

    void visibilityFiltersPrivateElements()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        auto rows = [s] {
            return s->content().value(QStringLiteral("sections")).toList().first().toMap().value(QStringLiteral("rows")).toList();
        };
        m_privacy->set(QString(), CarPrivacy::Sender);
        QCOMPARE(rows().first().toMap().value(QStringLiteral("text")).toStringList(), QStringList{QStringLiteral("New message")});
        QVERIFY(rows().first().toMap().value(QStringLiteral("reduced")).toBool());
        // The row without privacy data is no content.
        QCOMPARE(rows().last().toMap().value(QStringLiteral("title")).toString(), QStringLiteral("Settings"));
        m_privacy->set(QString(), CarPrivacy::Application);
        QCOMPARE(rows().size(), 1);
        QCOMPARE(s->content().value(QStringLiteral("hidden")).toInt(), 1);
        // The application's own entry can only be stricter.
        m_privacy->set(QString(), CarPrivacy::Full);
        m_privacy->set(QStringLiteral("Applications/") + AppId, CarPrivacy::Hidden);
        QCOMPARE(rows().size(), 1);
        m_privacy->set(QStringLiteral("Applications/") + AppId, CarPrivacy::Full);
        QCOMPARE(rows().size(), 2);
        // "Do not disturb" hides private content.
        m_session->simulate({{QStringLiteral("DoNotDisturb"), true}});
        QCOMPARE(rows().size(), 1);
        m_session->simulate({{QStringLiteral("DoNotDisturb"), false}});
        QCOMPARE(rows().size(), 2);

        CarScreen *chat = m_apps->open(AppId, QStringLiteral("/chat/c1"));
        chat->setShown(true);
        QTRY_COMPARE(chat->type(), QStringLiteral("conversation"));
        QCOMPARE(chat->content().value(QStringLiteral("messages")).toList().size(), 1);
        // An opened conversation shows its messages at "only the sender".
        m_privacy->set(QString(), CarPrivacy::Sender);
        QCOMPARE(chat->content().value(QStringLiteral("messages")).toList().size(), 1);
        QCOMPARE(chat->content().value(QStringLiteral("received")).toInt(), 1);
        m_privacy->set(QString(), CarPrivacy::Application);
        QCOMPARE(chat->type(), QStringLiteral("message"));
        m_apps->close(chat);
        m_apps->close(s);
    }

    void pagesSurviveNewContent()
    {
        m_app->rows = 130;
        CarScreen *s = openRoot();
        auto rows = [s] {
            return s->content().value(QStringLiteral("sections")).toList().value(0).toMap().value(QStringLiteral("rows")).toList();
        };
        QTRY_COMPARE(rows().size(), 20);
        s->loadMore();
        QTRY_COMPARE(rows().size(), 70);
        s->loadMore();
        QTRY_COMPARE(rows().size(), 120);
        // New content: never fewer rows than before, then all of them new.
        qsizetype least = 1000;
        connect(s, &CarScreen::contentChanged, this, [&] { least = qMin(least, rows().size()); });
        m_app->value = QStringLiteral("new");
        m_app->invalidate({QStringLiteral("/")});
        QTRY_COMPARE(rows().last().toMap().value(QStringLiteral("text")).toList().value(0).toString(), QStringLiteral("new"));
        QCOMPARE(least, 120);
        QCOMPARE(rows().size(), 120);
        s->loadMore();
        QTRY_COMPARE(rows().size(), 130);
        QTRY_VERIFY(s->content().value(QStringLiteral("paged")).toMap().value(QStringLiteral("end")).toBool());
        // Fewer now.
        m_app->rows = 80;
        m_app->invalidate({QStringLiteral("/")});
        QTRY_COMPARE(rows().size(), 80);
        // The visibility covers fetched pages too.
        m_privacy->set(QString(), CarPrivacy::Sender);
        QTRY_COMPARE(rows().last().toMap().value(QStringLiteral("title")).toString(), QStringLiteral("Someone"));
        disconnect(s, nullptr, this, nullptr);
    }

    void movedRow()
    {
        m_app->stops = {QStringLiteral("a"), QStringLiteral("b"), QStringLiteral("c")};
        CarScreen *s = openRoot();
        auto order = [s] {
            QString out;
            const QVariantList rows = s->sections().value(0).toMap().value(QStringLiteral("rows")).toList();
            for (const QVariant &r : rows)
                out += r.toMap().value(QStringLiteral("id")).toString() + r.toMap().value(QStringLiteral("role")).toString().left(1);
            return out;
        };
        QTRY_COMPARE(order(), QStringLiteral("asbsce"));
        QCOMPARE(s->content().value(QStringLiteral("layout")).toString(), QStringLiteral("route"));
        QCOMPARE(s->content().value(QStringLiteral("move")).toString(), QStringLiteral("move"));
        QVERIFY(m_app->lastHello.value(QStringLiteral("features")).toStringList().contains(QLatin1String("trip")));
        // Done only when the template with the new order is there, even with
        // one of the old order on its way.
        QString atEnd;
        connect(s, &CarScreen::moveDone, this, [&] { atEnd = order(); });
        s->refresh();
        s->move(QStringLiteral("move"), QStringLiteral("c"), QStringLiteral("b"));
        QTRY_COMPARE(atEnd, QStringLiteral("ascsbe"));
        QCOMPARE(m_app->before, QStringLiteral("b"));
        atEnd.clear();
        s->move(QStringLiteral("move"), QStringLiteral("a"), QString());
        QTRY_COMPARE(atEnd, QStringLiteral("csbsae"));
        // An error: done at once, and said.
        atEnd.clear();
        m_app->noMove = true;
        QSignalSpy results(s, &CarScreen::result);
        s->move(QStringLiteral("move"), QStringLiteral("a"), QStringLiteral("c"));
        QTRY_COMPARE(atEnd, QStringLiteral("csbsae"));
        QTRY_COMPARE(results.size(), 1);
        QCOMPARE(results.first().first().toMap().value(QStringLiteral("toast")).toString(), QStringLiteral("no way there"));
        disconnect(s, nullptr, this, nullptr);
    }

    /// Three at once, one of them refused: it is done once, when all are,
    /// and with the application's order.
    void movedRowsAtOnce()
    {
        m_app->stops = {QStringLiteral("a"), QStringLiteral("b"), QStringLiteral("c"), QStringLiteral("d")};
        CarScreen *s = openRoot();
        auto order = [s] {
            QString out;
            const QVariantList rows = s->sections().value(0).toMap().value(QStringLiteral("rows")).toList();
            for (const QVariant &r : rows)
                out += r.toMap().value(QStringLiteral("id")).toString();
            return out;
        };
        QTRY_COMPARE(order(), QStringLiteral("abcd"));
        QStringList atEnd;
        connect(s, &CarScreen::moveDone, this, [&] { atEnd << order(); });
        QSignalSpy results(s, &CarScreen::result);
        for (const QString &refused : {QString(), QStringLiteral("a"), QStringLiteral("b"), QStringLiteral("c")}) {
            m_app->stops = {QStringLiteral("a"), QStringLiteral("b"), QStringLiteral("c"), QStringLiteral("d")};
            m_app->refused = QStringList{refused};
            atEnd.clear();
            results.clear();
            s->move(QStringLiteral("move"), QStringLiteral("a"), QString());
            s->move(QStringLiteral("move"), QStringLiteral("b"), QStringLiteral("d"));
            s->move(QStringLiteral("move"), QStringLiteral("c"), QStringLiteral("b"));
            QTRY_COMPARE(atEnd.size(), 1);
            QTest::qWait(300);
            QCOMPARE(atEnd, QStringList{m_app->stops.join(QString())});
            int toasts = 0;
            for (const auto &r : std::as_const(results))
                toasts += r.first().toMap().contains(QStringLiteral("toast"));
            QCOMPARE(toasts, refused.isEmpty() ? 0 : 1);
        }
        disconnect(s, nullptr, this, nullptr);
    }

    /// In a list with pages it is done when the pages are there as well.
    void movedRowInPages()
    {
        for (int i = 0; i < 120; ++i)
            m_app->stops << QStringLiteral("s%1").arg(i);
        m_app->stopsAtOnce = 20;
        CarScreen *s = openRoot();
        auto order = [s] {
            QStringList out;
            const QVariantList rows = s->sections().value(0).toMap().value(QStringLiteral("rows")).toList();
            for (const QVariant &r : rows)
                out << r.toMap().value(QStringLiteral("id")).toString();
            return out;
        };
        QTRY_COMPARE(order().size(), 20);
        s->loadMore();
        QTRY_VERIFY(order().size() > 20);
        const qsizetype shown = order().size();
        QStringList atEnd;
        connect(s, &CarScreen::moveDone, this, [&] { atEnd = order(); });
        s->move(QStringLiteral("move"), QStringLiteral("s2"), QStringLiteral("s30"));
        QTRY_VERIFY(!atEnd.isEmpty());
        QCOMPARE(atEnd, m_app->stops.mid(0, atEnd.size()));
        QVERIFY(atEnd.size() >= shown);
        atEnd.clear();
        s->move(QStringLiteral("move"), QStringLiteral("s35"), QStringLiteral("s0"));
        QTRY_VERIFY(!atEnd.isEmpty());
        QCOMPARE(atEnd, m_app->stops.mid(0, atEnd.size()));
        disconnect(s, nullptr, this, nullptr);
    }

    void longListIsFetchedAgain()
    {
        m_app->rows = 120;
        m_app->index = true;
        CarScreen *s = openRoot();
        QTRY_VERIFY(!s->content().isEmpty());
        QVERIFY(s->item(70).isEmpty());
        QTRY_COMPARE(s->item(70).value(QStringLiteral("text")).toList().value(0).toString(), QStringLiteral("old"));
        m_app->value = QStringLiteral("new");
        QSignalSpy items(s, &CarScreen::itemsChanged);
        m_app->invalidate({QStringLiteral("/")});
        // The old row stays until the new one is there.
        QTRY_VERIFY(!items.isEmpty());
        QCOMPARE(s->item(70).value(QStringLiteral("text")).toList().value(0).toString(), QStringLiteral("old"));
        QTRY_COMPARE(s->item(70).value(QStringLiteral("text")).toList().value(0).toString(), QStringLiteral("new"));
        // The page beside it is fetched ahead, nothing twice.
        QTRY_VERIFY(!s->item(49).isEmpty());
        QTest::qWait(50);
        const auto asked = m_app->fetched.size();
        s->item(70);
        QTest::qWait(50);
        QCOMPARE(m_app->fetched.size(), asked);
    }

    void slowApplication()
    {
        m_app->delayMs = 1500;
        CarScreen *s = openRoot();
        QTRY_VERIFY_WITH_TIMEOUT(s->slow(), 1400);
        QVERIFY(s->type().isEmpty());
        QTRY_COMPARE_WITH_TIMEOUT(s->type(), QStringLiteral("list"), 2000);
        QVERIFY(!s->slow());
        m_apps->close(s);
    }

    void hangingApplication()
    {
        m_app->hang = true;
        CarScreen *s = openRoot();
        QElapsedTimer t;
        t.start();
        QTRY_VERIFY_WITH_TIMEOUT(!s->error().isEmpty(), 7000);
        QVERIFY(t.elapsed() >= 4500);
        QCOMPARE(m_apps->client(AppId)->state(), CarAppClient::Unresponsive);
        // Changes of a hanging application are not fetched by themselves.
        const int before = m_app->screens;
        m_app->invalidate();
        QTest::qWait(600);
        QCOMPARE(m_app->screens, before);
        // The user can try again; an answer makes the application ready.
        m_app->hang = false;
        s->refresh();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        QCOMPARE(m_apps->client(AppId)->state(), CarAppClient::Ready);
        m_apps->close(s);
    }

    /// What was looked for: one change is fetched at once, many of them
    /// at most four times a second.
    void changesAreFetchedAtOnce()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        QTest::qWait(1100);
        for (int i = 0; i < 2; ++i) {
            const int before = m_app->screens;
            QElapsedTimer t;
            t.start();
            Q_EMIT m_app->Invalidated({QStringLiteral("/")});
            QTRY_VERIFY_WITH_TIMEOUT(m_app->screens > before, 1000);
            QVERIFY2(t.elapsed() < 120, qPrintable(QString::number(t.elapsed())));
            QTest::qWait(300);
        }
        QTest::qWait(1100);
        const int before = m_app->screens;
        QElapsedTimer t;
        t.start();
        int last = 0;
        while (t.elapsed() < 2000) {
            m_app->rows = 20;
            m_app->value = QString::number(++last);
            Q_EMIT m_app->Invalidated({QStringLiteral("/")});
            QTest::qWait(30);
        }
        QVERIFY2(m_app->screens - before <= 10, qPrintable(QString::number(m_app->screens - before)));
        QVERIFY2(m_app->screens - before >= 6, qPrintable(QString::number(m_app->screens - before)));
        // The last change is not lost.
        QTRY_VERIFY(!s->sections().isEmpty());
        QTRY_COMPARE(s->sections().value(0).toMap().value(QStringLiteral("rows")).toList().value(0).toMap().value(QStringLiteral("text")).toList().value(0).toString(), m_app->value);
        m_apps->close(s);
    }

    /// The same through the library: the first goes out at once, the next
    /// ones together.
    void libraryMergesChanges()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        QTest::qWait(300);
        QSignalSpy sent(m_app, &CarAppService::Invalidated);
        m_app->invalidate({QStringLiteral("/a")});
        m_app->invalidate({QStringLiteral("/b")});
        QTRY_COMPARE_WITH_TIMEOUT(sent.size(), 1, 50);
        QCOMPARE(sent.first().first().toStringList(), (QStringList{QStringLiteral("/a"), QStringLiteral("/b")}));
        m_app->invalidate({QStringLiteral("/c")});
        m_app->invalidate({QStringLiteral("/c")});
        m_app->invalidate({QStringLiteral("/d")});
        QTest::qWait(30);
        QCOMPARE(sent.size(), 1);
        QTRY_COMPARE(sent.size(), 2);
        QCOMPARE(sent.last().first().toStringList(), (QStringList{QStringLiteral("/c"), QStringLiteral("/d")}));
        QTest::qWait(250);
        QCOMPARE(sent.size(), 2);
        m_app->invalidate({QStringLiteral("/e")});
        QTRY_COMPARE_WITH_TIMEOUT(sent.size(), 3, 50);
        m_apps->close(s);
    }

    void floodOfInvalidations()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        const int before = m_app->screens;
        for (int i = 0; i < 500; ++i)
            Q_EMIT m_app->Invalidated({QStringLiteral("/")});
        m_appBus.interface()->serviceOwner(AppBus);
        QTest::qWait(1500);
        // Merged and limited: a few fetches, not hundreds.
        QVERIFY2(m_app->screens - before <= 3, qPrintable(QString::number(m_app->screens - before)));
        QVERIFY(m_app->screens - before >= 1);
        m_apps->close(s);
    }

    void invalidateFromOtherSenderIgnored()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        const int before = m_app->screens;
        // Another connection sends the same signal: not the owner of the name.
        QDBusConnection other = QDBusConnection::connectToBus(QDBusConnection::SessionBus, QStringLiteral("other"));
        QDBusMessage sig = QDBusMessage::createSignal(QStringLiteral("/org/linauto/CarApp"), QStringLiteral("org.linauto.CarApp1"), QStringLiteral("Invalidated"));
        sig << QStringList();
        other.send(sig);
        QTest::qWait(800);
        QCOMPARE(m_app->screens, before);
        QDBusConnection::disconnectFromBus(QStringLiteral("other"));
        m_apps->close(s);
    }

    void applicationLeavesBus()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        CarAppClient *c = m_apps->client(AppId);
        m_app->lastHello.clear();
        m_appBus.unregisterService(AppBus);
        // The screen is shown: the host tries to start it at once, in vain.
        QTRY_COMPARE(c->state(), CarAppClient::Failed);
        // Back on the bus: Hello again and the screen, without a tap.
        const int before = m_app->screens;
        QVERIFY(m_appBus.registerService(AppBus));
        QTRY_VERIFY(m_app->screens > before);
        QTRY_VERIFY(!m_app->lastHello.isEmpty());
        QTRY_COMPARE(m_apps->client(AppId)->state(), CarAppClient::Ready);
        m_apps->close(s);
    }

    void actionsAndText()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        QSignalSpy results(s, &CarScreen::result);
        const int before = m_app->screens;
        s->activate(QStringLiteral("refresh"));
        QTRY_COMPARE(results.size(), 1);
        QCOMPARE(results.first().first().toMap().value(QStringLiteral("toast")).toString(), QStringLiteral("done"));
        // The result invalidates the screen: fetched again.
        QTRY_VERIFY(m_app->screens > before);
        s->activate(QStringLiteral("unknown"));
        QTRY_COMPARE(results.size(), 2);
        QVERIFY(!results.last().first().toMap().value(QStringLiteral("toast")).toString().isEmpty());
        s->submitText(QStringLiteral("reply"), QStringLiteral("hello"));
        QTRY_COMPARE(results.size(), 3);
        QCOMPARE(results.last().first().toMap().value(QStringLiteral("toast")).toString(), QStringLiteral("reply:hello"));
        // While it is typed: no sign of waiting.
        s->typed(QStringLiteral("typing"), QStringLiteral("he"));
        QVERIFY(s->busyAction().isEmpty());
        QTRY_COMPARE(m_app->typed, QStringList{QStringLiteral("he")});
        m_apps->close(s);
        QTRY_COMPARE(m_app->closed, QStringList{QStringLiteral("/")});
    }

    void completions()
    {
        const auto titles = [](CarScreen *s) {
            QStringList out;
            for (const QVariant &p : s->content().value(QStringLiteral("completions")).toMap().value(QStringLiteral("places")).toList())
                out << p.toMap().value(QStringLiteral("title")).toString();
            return out;
        };
        const auto offer = [this](const QString &typed, const QStringList &words) {
            QList<Completion> list;
            for (const QString &w : words)
                list << Completion{w, w + QLatin1Char(' '), QStringLiteral("digits")};
            m_app->completions = Linauto::completions(QStringLiteral("typing"), typed, list);
        };
        offer(QStringLiteral("a "), {QStringLiteral("one"), QStringLiteral("two")});
        CarScreen *s = openRoot();
        QTRY_COMPARE(titles(s), QStringList({QStringLiteral("one"), QStringLiteral("two"), QString()}));
        QVERIFY(m_app->lastHello.value(QStringLiteral("features")).toStringList().contains(QStringLiteral("completions")));
        const QVariantMap c = s->content().value(QStringLiteral("completions")).toMap();
        // Spaces at the end matter.
        QCOMPARE(c.value(QStringLiteral("for")).toString(), QStringLiteral("a "));
        QCOMPARE(c.value(QStringLiteral("places")).toList().first().toMap().value(QStringLiteral("text")).toString(), QStringLiteral("one "));
        QCOMPARE(c.value(QStringLiteral("places")).toList().first().toMap().value(QStringLiteral("next")).toString(), QStringLiteral("digits"));
        // A later answer for the same text: what is still there keeps its place.
        offer(QStringLiteral("a "), {QStringLiteral("new"), QStringLiteral("two"), QStringLiteral("other"), QStringLiteral("one")});
        s->refresh();
        QTRY_COMPARE(titles(s), QStringList({QStringLiteral("one"), QStringLiteral("two"), QStringLiteral("new")}));
        offer(QStringLiteral("a "), {QStringLiteral("new"), QStringLiteral("two")});
        s->refresh();
        QTRY_COMPARE(titles(s), QStringList({QString(), QStringLiteral("two"), QStringLiteral("new")}));
        // Another text: in the order of the application.
        offer(QStringLiteral("ab"), {QStringLiteral("new"), QStringLiteral("two")});
        s->refresh();
        QTRY_COMPARE(titles(s), QStringList({QStringLiteral("new"), QStringLiteral("two"), QString()}));
        m_app->completions.clear();
        s->refresh();
        QTRY_VERIFY(!s->content().contains(QStringLiteral("completions")));
        m_apps->close(s);
    }

    void completionsChecked()
    {
        const auto entry = [](const QString &text) { return QVariant(QVariantMap{{QStringLiteral("text"), text}}); };
        QVariantList entries{entry(QStringLiteral("fine ")), entry(QStringLiteral("fine ")), entry(QStringLiteral(" ")), entry(QStringLiteral("a\nb")),
                             entry(QStringLiteral("a") + QChar(0x202E) + QStringLiteral("b")), entry(QString(301, QLatin1Char('x')))};
        for (int i = 0; i < 10; ++i)
            entries << entry(QString::number(i));
        QStringList warnings;
        const QVariantMap t = CarTemplate::screen(QVariantMap{{QStringLiteral("type"), QStringLiteral("list")},
                                                              {QStringLiteral("completions"), QVariantMap{{QStringLiteral("field"), QStringLiteral("typing")}, {QStringLiteral("for"), QStringLiteral("x")}, {QStringLiteral("entries"), entries}}}},
                                                  CarTemplate::Options(), &warnings);
        const QVariantList out = t.value(QStringLiteral("completions")).toMap().value(QStringLiteral("entries")).toList();
        QCOMPARE(out.size(), 6);
        QCOMPARE(out.at(0).toMap().value(QStringLiteral("text")).toString(), QStringLiteral("fine "));
        QCOMPARE(out.at(0).toMap().value(QStringLiteral("title")).toString(), QStringLiteral("fine"));
        QCOMPARE(out.at(1).toMap().value(QStringLiteral("text")).toString(), QStringLiteral("0"));
        QCOMPARE(warnings.size(), 6);
    }

    void resolvesConversation()
    {
        QSignalSpy resolved(m_apps, &CarApps::conversationResolved);
        QSignalSpy failed(m_apps, &CarApps::conversationFailed);
        m_apps->resolveConversation(AppId, QStringLiteral("c1"));
        QTRY_COMPARE(resolved.size(), 1);
        QCOMPARE(resolved.first().at(1).toString(), QStringLiteral("/chat/c1"));
        m_apps->resolveConversation(AppId, QStringLiteral("nope"));
        QTRY_COMPARE(failed.size(), 1);
    }

    void images()
    {
        QImage got;
        bool done = false;
        m_apps->images()->fetch(AppId + QStringLiteral("/1/avatar%3Ac1"), QSize(96, 96), [&](const QImage &img) {
            got = img;
            done = true;
        });
        QTRY_VERIFY(done);
        QCOMPARE(got.size(), QSize(96, 96));
        // Unknown image: nothing, no hang.
        done = false;
        m_apps->images()->fetch(AppId + QStringLiteral("/1/none"), QSize(96, 96), [&](const QImage &img) {
            got = img;
            done = true;
        });
        QTRY_VERIFY(done);
        QVERIFY(got.isNull());
        // A large picture is scaled down on decoding.
        m_app->imageMode = QStringLiteral("huge");
        done = false;
        m_apps->images()->fetch(AppId + QStringLiteral("/2/big"), QSize(64, 64), [&](const QImage &img) {
            got = img;
            done = true;
        });
        QTRY_VERIFY_WITH_TIMEOUT(done, 10000);
        QVERIFY(got.width() <= 64);
        // A pipe that never ends: given up after the read time limit.
        m_app->imageMode = QStringLiteral("pipe");
        done = false;
        QElapsedTimer t;
        t.start();
        m_apps->images()->fetch(AppId + QStringLiteral("/3/pipe"), QSize(64, 64), [&](const QImage &img) {
            got = img;
            done = true;
        });
        QTRY_VERIFY_WITH_TIMEOUT(done, 5000);
        QVERIFY(got.isNull());
        QVERIFY(t.elapsed() >= 1900);
        // Local files: only image data within the limits.
        done = false;
        m_apps->images()->fetch(AppId + QStringLiteral("/file/") + QString::fromLatin1(QByteArray("/etc/hostname").toPercentEncoding()), QSize(64, 64),
                                [&](const QImage &img) {
                                    got = img;
                                    done = true;
                                });
        QTRY_VERIFY(done);
        QVERIFY(got.isNull());
    }

    void onlyTheHostMayCall()
    {
        QDBusConnection other = QDBusConnection::connectToBus(QDBusConnection::SessionBus, QStringLiteral("other"));
        QDBusMessage call = QDBusMessage::createMethodCall(AppBus, QStringLiteral("/org/linauto/CarApp"), QStringLiteral("org.linauto.CarApp1"), QStringLiteral("GetScreen"));
        call << QStringLiteral("/") << QVariantMap();
        QDBusMessage reply = other.call(call, QDBus::BlockWithGui, 3000);
        QCOMPARE(reply.errorName(), Error::Denied);
        // Names of callers only for the session.
        QDBusMessage resolve = QDBusMessage::createMethodCall(QStringLiteral("org.linauto.Host"), QStringLiteral("/org/linauto/Host"), QStringLiteral("org.linauto.Host1"),
                                                              QStringLiteral("ResolveCaller"));
        resolve << QStringLiteral("+15550100");
        reply = other.call(resolve, QDBus::BlockWithGui, 3000);
        QCOMPARE(reply.errorName(), QStringLiteral("org.linauto.Error.Denied"));
        QDBusConnection::disconnectFromBus(QStringLiteral("other"));
    }

    void interfacesMatchTheirDescription()
    {
        // What the library and the host export is what the XML describes.
        for (const auto &[service, path, file] : {std::tuple{AppBus, QStringLiteral("/org/linauto/CarApp"), QStringLiteral("org.linauto.CarApp1.xml")},
                                                   std::tuple{QStringLiteral("org.linauto.Host"), QStringLiteral("/org/linauto/Host"), QStringLiteral("org.linauto.Host1.xml")}}) {
            QDBusMessage call = QDBusMessage::createMethodCall(service, path, QStringLiteral("org.freedesktop.DBus.Introspectable"), QStringLiteral("Introspect"));
            const QDBusReply<QString> exported = QDBusConnection::sessionBus().call(call, QDBus::BlockWithGui, 3000);
            QVERIFY(exported.isValid());
            QFile xml(QStringLiteral(LINAUTO_DBUS_DIR "/") + file);
            QVERIFY(xml.open(QIODevice::ReadOnly));
            const QString described = QString::fromUtf8(xml.readAll());
            auto members = [](const QString &text) {
                QStringList out;
                static const QRegularExpression member(QStringLiteral("<(method|signal|property) name=\"(\\w+)\"([^>]*)>"));
                static const QRegularExpression arg(QStringLiteral("<arg (?:name=\"\\w+\" )?type=\"([^\"]+)\"(?: direction=\"(in|out)\")?"));
                const int start = text.indexOf(QStringLiteral("<interface name=\"org.linauto."));
                const int end = text.indexOf(QStringLiteral("</interface>"), start);
                const QString iface = text.mid(start, end - start);
                auto it = member.globalMatch(iface);
                while (it.hasNext()) {
                    const auto m = it.next();
                    QString sig = m.captured(1) + QLatin1Char(' ') + m.captured(2);
                    if (m.captured(1) == QLatin1String("property")) {
                        static const QRegularExpression type(QStringLiteral("type=\"([^\"]+)\""));
                        sig += QLatin1Char(' ') + type.match(m.captured(3)).captured(1);
                    } else {
                        const int close = iface.indexOf(QStringLiteral("</") + m.captured(1) + QLatin1Char('>'), m.capturedEnd());
                        const bool selfClosing = m.captured(3).endsWith(QLatin1Char('/'));
                        const QString body = selfClosing ? QString() : iface.mid(m.capturedEnd(), close - m.capturedEnd());
                        // D-Bus orders in and out arguments separately.
                        QStringList ins, outs;
                        auto a = arg.globalMatch(body);
                        while (a.hasNext()) {
                            const auto am = a.next();
                            (am.captured(2) == QLatin1String("in") ? ins : outs) << am.captured(1);
                        }
                        sig += QStringLiteral(" in:") + ins.join(QLatin1Char(',')) + QStringLiteral(" out:") + outs.join(QLatin1Char(','));
                    }
                    out << sig;
                }
                out.sort();
                return out;
            };
            QCOMPARE(members(exported.value()), members(described));
        }
    }

    void leftAloneAfterAWhile()
    {
        CarApps::IdleGoodbye = 300;
        const auto usual = qScopeGuard([] { CarApps::IdleGoodbye = 5 * 60 * 1000; });
        m_session->simulate({{QStringLiteral("Connected"), false}});
        m_session->simulate({{QStringLiteral("Connected"), true}});
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        // In front it stays,
        m_apps->setFrontApp(AppId);
        QTest::qWait(1000);
        QCOMPARE(m_app->goodbyes, 0);
        // behind something else not for long.
        s->setShown(false);
        m_apps->setFrontApp({});
        QTRY_COMPARE_WITH_TIMEOUT(m_app->goodbyes, 1, 2000);
    }

    void mapOfTheNavigation()
    {
        CarApps::IdleGoodbye = 300;
        const auto usual = qScopeGuard([] { CarApps::IdleGoodbye = 5 * 60 * 1000; });
        FakeCar compositor;
        compositor.bus = m_appBus;
        QVERIFY(m_appBus.registerObject(QStringLiteral("/org/linauto/Car"), &compositor, QDBusConnection::ExportAllSlots | QDBusConnection::ExportAllProperties));
        QVERIFY(m_appBus.registerService(QStringLiteral("org.linauto.Car")));
        const QString file = m_dir.path() + QStringLiteral("/data/applications/org.linauto.Way.desktop");
        QFile desktop(file);
        QVERIFY(desktop.open(QIODevice::WriteOnly));
        desktop.write("[Desktop Entry]\nType=Application\nName=Way\nExec=true\nX-Linauto-Car=template\nX-Linauto-BusName=org.linauto.TestApp\n"
                      "X-Linauto-Api=1\nX-Linauto-Categories=navigation;\n");
        desktop.close();
        m_session->simulate({{QStringLiteral("Connected"), false}});
        m_session->simulate({{QStringLiteral("Connected"), true}});
        const auto cleaned = qScopeGuard([&] {
            QFile::remove(file);
            m_appBus.unregisterObject(QStringLiteral("/org/linauto/Car"));
            m_appBus.unregisterService(QStringLiteral("org.linauto.Car"));
        });

        Car car;
        CarMap map(&car, m_apps, m_settings);
        QCOMPARE(map.app(), QStringLiteral("org.linauto.Way"));
        // Nothing starts before there is a place for the map.
        QTest::qWait(100);
        QCOMPARE(m_app->maps, 0);

        map.place(QRect(100, 0, 700, 480), QRect(100, 80, 600, 400), false);
        QTRY_COMPARE(m_app->maps, 1);
        QTRY_VERIFY(compositor.shown);
        QVERIFY(!map.ready());
        compositor.setReady(true);
        QTRY_VERIFY(map.ready());
        QCOMPARE(m_app->view.value(QStringLiteral("free")).toList(), (QVariantList{100, 80, 600, 400}));
        QCOMPARE(m_app->view.value(QStringLiteral("shown")).toBool(), true);

        // What changes follows; the map stays.
        map.place(QRect(100, 0, 700, 480), QRect(400, 0, 400, 480), false, {700, 0, 100, 90});
        QTRY_COMPARE(m_app->view.value(QStringLiteral("free")).toList(), (QVariantList{400, 0, 400, 480}));
        QCOMPARE(m_app->view.value(QStringLiteral("covered")).toList(), (QVariantList{700, 0, 100, 90}));
        map.zoom(1);
        map.zoom(1);
        QTRY_COMPARE(m_app->zoomed, 2);
        map.place(QRect(), QRect(), false);
        QTRY_VERIFY(!compositor.shown);
        QCOMPARE(m_app->maps, 1);

        // Unlike others it stays, on a page without the map as well.
        QTest::qWait(1000);
        QCOMPARE(m_app->goodbyes, 0);

        // The map ends: a new connection.
        map.place(QRect(100, 0, 700, 480), QRect(100, 0, 700, 480), false);
        compositor.setReady(false);
        QTRY_COMPARE_WITH_TIMEOUT(m_app->maps, 2, 5000);
        QCOMPARE(compositor.connections, 2);
    }

    void goodbyeWhenTheCarLeaves()
    {
        CarScreen *s = openRoot();
        QTRY_COMPARE(s->type(), QStringLiteral("list"));
        QSignalSpy reset(m_apps, &CarApps::reset);
        m_session->simulate({{QStringLiteral("Connected"), false}});
        QCOMPARE(reset.size(), 1);
        QTRY_COMPARE(m_app->goodbyes, 1);
        QVERIFY(!m_app->hostConnected());
        QCOMPARE(m_apps->count(), 0);
    }
};

class CarTemplateTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void plainTextAndLimits()
    {
        CarTemplate::Options o;
        QVariantList rows;
        for (int i = 0; i < 1000; ++i)
            rows << QVariantMap{{QStringLiteral("id"), QString::number(i)},
                                {QStringLiteral("title"), QStringLiteral("<b>x</b>\u202Eabc\x01") + QString(5000, QLatin1Char('y'))},
                                {QStringLiteral("actions"), QVariantList{QVariantMap{{QStringLiteral("id"), QStringLiteral("a")}, {QStringLiteral("title"), QStringLiteral("A")}},
                                                                         QVariantMap{{QStringLiteral("id"), QStringLiteral("b")}, {QStringLiteral("title"), QStringLiteral("B")}},
                                                                         QVariantMap{{QStringLiteral("id"), QStringLiteral("c")}, {QStringLiteral("title"), QStringLiteral("C")}}}}};
        QStringList warnings;
        const QVariantMap t = CarTemplate::screen(QVariantMap{{QStringLiteral("type"), QStringLiteral("list")}, {QStringLiteral("rows"), rows}}, o, &warnings);
        const QVariantList out = t.value(QStringLiteral("sections")).toList().first().toMap().value(QStringLiteral("rows")).toList();
        QCOMPARE(out.size(), o.limits.rowsPerPage * 4);
        const QVariantMap r = out.first().toMap();
        // Markup stays text (the views show plain text); overrides and
        // control characters are gone; long texts are cut.
        QVERIFY(r.value(QStringLiteral("title")).toString().startsWith(QStringLiteral("<b>x</b>abc ")));
        QCOMPARE(r.value(QStringLiteral("title")).toString().size(), o.limits.title + 1);
        QCOMPARE(r.value(QStringLiteral("actions")).toList().size(), o.limits.rowActions);
        QVERIFY(!warnings.isEmpty());
    }

    void map()
    {
        QVariantList buttons;
        for (int i = 0; i < 9; ++i)
            buttons << QVariant(Action(QString::number(i), QStringLiteral("B")).icon(QStringLiteral("go-up")));
        const QVariantMap t = CarTemplate::screen(QVariantMap{{QStringLiteral("type"), QStringLiteral("map")},
                                                              {QStringLiteral("buttons"), buttons},
                                                              {QStringLiteral("alert"), QVariantMap{{QStringLiteral("title"), QStringLiteral("5 min\u202E faster")},
                                                                                                    {QStringLiteral("actions"), buttons}}},
                                                              {QStringLiteral("attribution"), QStringLiteral("Somebody")}},
                                                  CarTemplate::Options());
        QCOMPARE(t.value(QStringLiteral("type")).toString(), QStringLiteral("map"));
        QCOMPARE(t.value(QStringLiteral("buttons")).toList().size(), 5);
        const QVariantMap alert = t.value(QStringLiteral("alert")).toMap();
        QCOMPARE(alert.value(QStringLiteral("title")).toString(), QStringLiteral("5 min faster"));
        QCOMPARE(alert.value(QStringLiteral("actions")).toList().size(), 2);
        // Without a question there is none.
        QVERIFY(!CarTemplate::screen(QVariantMap{{QStringLiteral("type"), QStringLiteral("map")}}, CarTemplate::Options()).contains(QStringLiteral("alert")));
    }

    void trip()
    {
        auto checked = [](const QVariantMap &t, QStringList *warnings = nullptr) { return CarTemplate::screen(t, CarTemplate::Options(), warnings); };
        QList<Shortcut> many;
        for (int i = 0; i < 7; ++i)
            many << Shortcut{QString::number(i), QStringLiteral("S"), QStringLiteral("go-up"), QStringLiteral("/s%1").arg(i)};
        QVariantMap trip = checked(MapTemplate().trip(QStringLiteral("/way"), many)).value(QStringLiteral("trip")).toMap();
        QCOMPARE(trip.value(QStringLiteral("path")).toString(), QStringLiteral("/way"));
        QCOMPARE(trip.value(QStringLiteral("shortcuts")).toList().size(), 5);
        // Without a path there is nothing to open, a shortcut needs an icon.
        QStringList warnings;
        QVERIFY(!checked(MapTemplate().trip(QString(), many), &warnings).contains(QStringLiteral("trip")));
        QVERIFY(!warnings.isEmpty());
        trip = checked(MapTemplate().trip(QStringLiteral("/way"), {Shortcut{QStringLiteral("a"), QStringLiteral("A"), QString(), QStringLiteral("/a")}})).value(QStringLiteral("trip")).toMap();
        QVERIFY(trip.value(QStringLiteral("shortcuts")).toList().isEmpty());
        // Roles that nobody knows are dropped, and only lists are routes.
        warnings.clear();
        const QVariantMap row = checked(RouteTemplate().add(Row(QStringLiteral("a"), QStringLiteral("A")).role(QStringLiteral("king"))), &warnings)
                                    .value(QStringLiteral("sections")).toList().value(0).toMap().value(QStringLiteral("rows")).toList().value(0).toMap();
        QVERIFY(!row.contains(QStringLiteral("role")));
        QVERIFY(!row.contains(QStringLiteral("movable")));
        QCOMPARE(warnings.size(), 1);
        QCOMPARE(checked(SearchTemplate().set(QStringLiteral("layout"), QStringLiteral("route"))).value(QStringLiteral("layout")).toString(), QStringLiteral("list"));
    }

    void unknownAndBroken()
    {
        CarTemplate::Options o;
        QCOMPARE(CarTemplate::screen(QVariantMap{{QStringLiteral("type"), QStringLiteral("hologram")}}, o).value(QStringLiteral("type")).toString(), QStringLiteral("message"));
        QCOMPARE(CarTemplate::screen(QVariant(42), o).value(QStringLiteral("type")).toString(), QStringLiteral("message"));
        // Rows without id, remote images and odd icon names are dropped.
        const QVariantMap t = CarTemplate::screen(
            QVariantMap{{QStringLiteral("type"), QStringLiteral("list")},
                        {QStringLiteral("rows"), QVariantList{QVariantMap{{QStringLiteral("title"), QStringLiteral("no id")}},
                                                              QVariantMap{{QStringLiteral("id"), QStringLiteral("1")},
                                                                          {QStringLiteral("icon"), QStringLiteral("../../etc/passwd")},
                                                                          {QStringLiteral("image"), QVariantMap{{QStringLiteral("url"), QStringLiteral("https://example.org/x.png")}}}}}}},
            o);
        const QVariantList rows = t.value(QStringLiteral("sections")).toList().first().toMap().value(QStringLiteral("rows")).toList();
        QCOMPARE(rows.size(), 1);
        QVERIFY(rows.first().toMap().value(QStringLiteral("icon")).toString().isEmpty());
        QVERIFY(rows.first().toMap().value(QStringLiteral("image")).toMap().isEmpty());
    }

    void sensitiveCapsAtSender()
    {
        CarTemplate::Options o;
        o.visibility = CarPrivacy::Full;
        const QVariantMap t = CarTemplate::screen(
            QVariantMap{{QStringLiteral("type"), QStringLiteral("list")},
                        {QStringLiteral("rows"), QVariantList{QVariantMap{{QStringLiteral("id"), QStringLiteral("1")},
                                                                          {QStringLiteral("title"), QStringLiteral("Hidden chat")},
                                                                          {QStringLiteral("text"), QStringLiteral("content")},
                                                                          {QStringLiteral("privacy"), QVariantMap{{QStringLiteral("sender"), QStringLiteral("Chat")}, {QStringLiteral("sensitive"), true}}}}}}},
            o);
        const QVariantMap r = t.value(QStringLiteral("sections")).toList().first().toMap().value(QStringLiteral("rows")).toList().first().toMap();
        QCOMPARE(r.value(QStringLiteral("title")).toString(), QStringLiteral("Chat"));
        QVERIFY(!r.value(QStringLiteral("text")).toStringList().contains(QStringLiteral("content")));
    }

    void results()
    {
        CarTemplate::Options o;
        const QVariantMap r = CarTemplate::result(QVariantMap{{QStringLiteral("push"), QStringLiteral("/a")},
                                                              {QStringLiteral("pop"), 99u},
                                                              {QStringLiteral("toast"), QStringLiteral("hi")},
                                                              {QStringLiteral("input"), QVariantMap{{QStringLiteral("field"), QStringLiteral("q")}}}},
                                                  o);
        QCOMPARE(r.value(QStringLiteral("push")).toString(), QStringLiteral("/a"));
        QVERIFY(!r.contains(QStringLiteral("pop")));
        QCOMPARE(r.value(QStringLiteral("input")).toMap().value(QStringLiteral("field")).toString(), QStringLiteral("q"));
    }
};

int main(int argc, char **argv)
{
    QCoreApplication app(argc, argv);
    int status = 0;
    {
        CarTemplateTest t;
        status |= QTest::qExec(&t, argc, argv);
    }
    {
        CarAppsTest t;
        status |= QTest::qExec(&t, argc, argv);
    }
    return status;
}

#include "carappstest.moc"
