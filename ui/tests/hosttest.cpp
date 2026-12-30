// SPDX-License-Identifier: GPL-3.0-or-later
// The visibility in the car and "do not disturb" as the car user interface
// gets the data, with sources that deliver test data.
#include "applist.h"
#include "host.h"
#include "media.h"
#include "privacy.h"
#include "session.h"
#include "telephony.h"

#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QFile>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>

#include <sys/stat.h>

#include "simidentities.h"
#include "sims.h"

class FakeContacts : public ContactSource
{
public:
    void setActive(bool active) override
    {
        m_list.clear();
        if (active)
            m_list = {{QStringLiteral("a"), QStringLiteral("Anna Berger"), {QStringLiteral("+4915100000001")}, {QStringLiteral("cell")}, {}},
                      {QStringLiteral("b"), QStringLiteral("Ben Schulz"), {QStringLiteral("030 1234567")}, {QString()}, {}}};
        Q_EMIT changed();
    }
    QList<Contact> contacts() const override { return m_list; }
    QList<Contact> m_list;
};

class FakeSms : public SmsSource
{
public:
    QString ownerApp() const override { return QStringLiteral("org.kde.spacebar"); }
    bool available() const override { return m_active; }
    void setActive(bool active) override
    {
        m_active = active;
        Q_EMIT availableChanged();
    }
    void fetchChats() override
    {
        SmsChat c;
        c.numbers = {QStringLiteral("015100000001")};
        c.lastText = QStringLiteral("Bring the key");
        c.lastTime = QDateTime::currentDateTime();
        c.unread = 2;
        Q_EMIT chatsFetched({c});
    }
    void fetchMessages(const QStringList &numbers, int) override
    {
        SmsMessage m;
        m.text = QStringLiteral("Bring the key");
        m.time = QDateTime::currentDateTime();
        Q_EMIT messagesFetched(numbers, {m});
    }
    void send(const QStringList &numbers, const QString &text, const QStringList &sims) override { sentSims = sims; sent << numbers.join(QLatin1Char('~')) + QLatin1Char(':') + text; }
    void markRead(const QStringList &) override {}
    bool m_active = false;
    QStringList sent;
    QStringList sentSims;
};

class FakeHistory : public CallHistorySource
{
public:
    void setActive(bool) override {}
    void fetch() override
    {
        CallRecord a{QStringLiteral("+49 151 00000001"), QDateTime::currentDateTime(), true, true, 0, QStringLiteral("two")};
        CallRecord b{QStringLiteral("0301234567"), QDateTime::currentDateTime().addDays(-1), false, false, 30};
        Q_EMIT fetched({a, b, a});
    }
};

class HostTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void init()
    {
        QVERIFY(m_dir.isValid());
        qputenv("XDG_CONFIG_HOME", m_dir.path().toUtf8());
        QFile::remove(m_dir.path() + QStringLiteral("/plasmanotifyrc"));
        m_privacy = new CarPrivacy(false);
        m_session = new SessionState;
        m_contacts = new FakeContacts;
        m_sms = new FakeSms;
        m_history = new FakeHistory;
        m_telephony = new Telephony;
        m_media = new Media;
        m_notifications = new Notifications;
        m_apps = new AppList(m_privacy);
        m_host = new Host(m_privacy, m_session, m_contacts, m_sms, m_history, m_telephony, m_media, m_notifications, m_apps);
        m_privacy->set(QString(), CarPrivacy::Sender);
        m_session->simulate({{QStringLiteral("Connected"), true}, {QStringLiteral("DoNotDisturb"), false}});
    }

    void cleanup()
    {
        delete m_host;
        delete m_apps;
        delete m_notifications;
        delete m_media;
        delete m_telephony;
        delete m_history;
        delete m_sms;
        delete m_contacts;
        delete m_session;
        delete m_privacy;
    }

    // As in a phone whose first modem has the SIM of the second slot.
    void severalSims()
    {
        const auto recentSim = [this] { return m_host->recentCalls().first().toMap().value(QStringLiteral("sim")).toMap(); };
        Sims *sims = m_telephony->sims();
        const Sim second{QStringLiteral("two"), QStringLiteral("/Modem/0"), 2, QStringLiteral("Net"), true};
        const Sim first{QStringLiteral("one"), QStringLiteral("/Modem/1"), 1, QStringLiteral("Net"), true};
        // One SIM: nothing to tell apart.
        sims->set({second});
        QVERIFY(m_host->defaultSim().isEmpty());
        QVERIFY(recentSim().isEmpty());
        QCOMPARE(sims->modemFor(QString()), QStringLiteral("/Modem/0"));

        sims->set({second, first});
        // Without a choice the SIM in the first slot.
        QCOMPARE(sims->defaultSim(), QStringLiteral("one"));
        QCOMPARE(sims->modemFor(QString()), QStringLiteral("/Modem/1"));
        QCOMPARE(m_host->defaultSim().value(QStringLiteral("name")).toString(), QStringLiteral("SIM 1"));
        // Back through the SIM of the call, held through the other one.
        const QString id = m_host->recentCalls().first().toMap().value(QStringLiteral("simId")).toString();
        QCOMPARE(sims->modemFor(id), QStringLiteral("/Modem/0"));
        QCOMPARE(sims->other(id), QStringLiteral("one"));
        QCOMPARE(sims->other(QString()), QStringLiteral("two"));
        QVERIFY(!recentSim().value(QStringLiteral("icon")).toString().isEmpty());
        QVERIFY(recentSim() != m_host->defaultSim());
        // A SIM that is gone: the default one.
        QCOMPARE(sims->usable(QStringLiteral("gone")), QStringLiteral("one"));
        QCOMPARE(sims->other(QStringLiteral("gone")), QStringLiteral("two"));
        m_host->sendSms(QStringLiteral("015100000001"), QStringLiteral("Yes"));
        QCOMPARE(m_sms->sentSims, (QStringList{QStringLiteral("one"), QStringLiteral("two")}));

        // The choice made on the phone, followed at once.
        QSignalSpy changed(m_host, &Host::listsChanged);
        SimIdentities::instance()->setDefaultSim(QStringLiteral("two"));
        QVERIFY(!changed.isEmpty());
        QCOMPARE(sims->modemFor(QString()), QStringLiteral("/Modem/0"));
        SimIdentities::instance()->setDefaultSim(QStringLiteral("gone"));
        QCOMPARE(sims->defaultSim(), QStringLiteral("one"));
        // The default SIM cannot make calls now.
        Sim silent = first;
        silent.voice = false;
        sims->set({second, silent});
        QCOMPARE(sims->modemFor(QString()), QStringLiteral("/Modem/0"));
        sims->set({});
        QVERIFY(sims->modemFor(QString()).isEmpty());
    }

    void senderOnlyHidesContent()
    {
        QCOMPARE(m_host->conversations().size(), 1);
        const QVariantMap c = m_host->conversations().first().toMap();
        QCOMPARE(c.value(QStringLiteral("title")).toString(), QStringLiteral("Anna Berger"));
        QVERIFY(c.value(QStringLiteral("hidden")).toBool());
        QVERIFY(!c.value(QStringLiteral("preview")).toString().contains(QLatin1String("key")));
        // What the user opens is shown.
        m_host->openConversation(c.value(QStringLiteral("key")).toString());
        QVERIFY(!m_host->conversation().value(QStringLiteral("hidden")).toBool());
        QCOMPARE(m_host->conversation().value(QStringLiteral("messages")).toList().size(), int(m_host->conversation().value(QStringLiteral("received")).toInt()));
        QCOMPARE(m_host->conversation().value(QStringLiteral("received")).toInt(), 1);
        // "Only the application": nothing to open.
        m_privacy->set(QString(), CarPrivacy::Application);
        QVERIFY(m_host->conversation().isEmpty());
        m_privacy->set(QString(), CarPrivacy::Sender);
    }

    void puttingAside()
    {
        const QString key = m_host->conversations().first().toMap().value(QStringLiteral("key")).toString();
        // The SMS service announces the message and notifies about it.
        Q_EMIT m_sms->conversationChanged({QStringLiteral("015100000001")}, true);
        m_notifications->Notify(7, QStringLiteral("Spacebar"), 0, QString(), QStringLiteral("Message from Anna"), QStringLiteral("Bring the key"), {},
                                {{QStringLiteral("desktop-entry"), QStringLiteral("org.kde.spacebar")}}, -1);
        m_notifications->Notify(8, QStringLiteral("Example"), 0, QString(), QStringLiteral("Anna"), QStringLiteral("Text"), {},
                                {{QStringLiteral("desktop-entry"), QStringLiteral("org.example.chat")}}, -1);
        QVERIFY(m_host->conversations().first().toMap().value(QStringLiteral("pending")).toBool());
        QCOMPARE(m_host->pending(), 2);
        // Put aside: gone from what waits, its notification closed; the
        // messages stay unread.
        m_host->dismissSms(key);
        QVERIFY(!m_host->conversations().first().toMap().value(QStringLiteral("pending")).toBool());
        QCOMPARE(m_host->conversations().first().toMap().value(QStringLiteral("unread")).toInt(), 2);
        QCOMPARE(m_host->pending(), 1);
        QCOMPARE(m_notifications->list().size(), 1);
        m_host->dismissNotification(8);
        QCOMPARE(m_host->pending(), 0);
        QVERIFY(m_notifications->list().isEmpty());
        // Another message brings the conversation back.
        Q_EMIT m_sms->conversationChanged({QStringLiteral("015100000001")}, true);
        QVERIFY(m_host->conversations().first().toMap().value(QStringLiteral("pending")).toBool());
        // Opening it is seeing and reading it.
        m_host->openConversation(key);
        QVERIFY(!m_host->conversations().first().toMap().value(QStringLiteral("pending")).toBool());
        QCOMPARE(m_host->conversations().first().toMap().value(QStringLiteral("unread")).toInt(), 0);
        QCOMPARE(m_host->smsUnread(), 0);
    }

    /// Low urgency, such as "navigation is running": in the list, but not
    /// over the map and not counted. Messages of normal urgency and those
    /// that say nothing about it are shown.
    void quietNotifications()
    {
        QSignalSpy banners(m_host, &Host::banner);
        const int unread = m_host->unread(), pending = m_host->pending(), listed = int(m_notifications->list().size());
        auto notify = [this](uint id, QVariantMap hints) {
            hints.insert(QStringLiteral("desktop-entry"), QStringLiteral("org.example.navigation"));
            m_notifications->Notify(id, QStringLiteral("Navigation"), 0, QString(), QStringLiteral("On the way"), QStringLiteral("Text"), {}, hints, -1);
        };
        notify(901, {{QStringLiteral("urgency"), QVariant::fromValue(uchar(0))}});
        QCOMPARE(banners.size(), 0);
        QCOMPARE(m_host->unread(), unread);
        QCOMPARE(m_host->pending(), pending);
        QCOMPARE(int(m_notifications->list().size()), listed + 1);
        notify(902, {{QStringLiteral("urgency"), QVariant::fromValue(uchar(1))}});
        notify(903, {{QStringLiteral("urgency"), QVariant::fromValue(uchar(2))}});
        notify(904, {});
        QCOMPARE(banners.size(), 3);
        QCOMPARE(m_host->unread(), unread + 3);
        QCOMPARE(m_host->pending(), pending + 3);
        for (uint id = 901; id <= 904; ++id)
            m_host->dismissNotification(id);
        QCOMPARE(int(m_notifications->list().size()), listed);
    }

    void contentShowsText()
    {
        m_privacy->set(QString(), CarPrivacy::Full);
        const QVariantMap c = m_host->conversations().first().toMap();
        QCOMPARE(c.value(QStringLiteral("preview")).toString(), QStringLiteral("Bring the key"));
        m_host->openConversation(c.value(QStringLiteral("key")).toString());
        QCOMPARE(m_host->conversation().value(QStringLiteral("messages")).toList().size(), 1);
        m_host->sendSms(c.value(QStringLiteral("key")).toString(), QStringLiteral("On my way."));
        QCOMPARE(m_sms->sent, QStringList{QStringLiteral("015100000001:On my way.")});
    }

    void applicationOnlyHidesSenders()
    {
        m_privacy->set(CarPrivacy::key(CarPrivacy::SmsApp, CarPrivacy::SmsNotifyRc), CarPrivacy::Application);
        QCOMPARE(m_host->conversations().size(), 1);
        const QVariantMap c = m_host->conversations().first().toMap();
        QVERIFY(c.value(QStringLiteral("key")).toString().isEmpty());
        QVERIFY(!c.value(QStringLiteral("title")).toString().contains(QLatin1String("Anna")));
        QCOMPARE(c.value(QStringLiteral("unread")).toInt(), 2);
        QCOMPARE(m_host->unread(), 2);
        m_host->openConversation(QStringLiteral("015100000001"));
        QVERIFY(m_host->conversation().isEmpty());
    }

    void nothingHidesTheApplication()
    {
        m_privacy->set(CarPrivacy::key(CarPrivacy::SmsApp, CarPrivacy::SmsNotifyRc), CarPrivacy::Hidden);
        QVERIFY(m_host->conversations().isEmpty());
        QCOMPARE(m_host->unread(), 0);
    }

    void callsAndFrequent()
    {
        QCOMPARE(m_host->recentCalls().size(), 3);
        QCOMPARE(m_host->recentCalls().first().toMap().value(QStringLiteral("title")).toString(), QStringLiteral("Anna Berger"));
        QVERIFY(m_host->recentCalls().first().toMap().value(QStringLiteral("missed")).toBool());
        QCOMPARE(m_host->frequent().first().toMap().value(QStringLiteral("title")).toString(), QStringLiteral("Anna Berger"));
        // The setting of the dialer's notifications
        m_privacy->set(QStringLiteral("Services/") + CarPrivacy::PhoneNotifyRc, CarPrivacy::Application);
        QVERIFY(m_host->recentCalls().isEmpty());
        QVERIFY(m_host->frequent().isEmpty());
    }

    void notificationsFollowTheSettings()
    {
        QSignalSpy banners(m_host, &Host::banner);
        auto notify = [this](uint id, const QString &app, const QString &visibility, const QString &category) {
            QVariantMap hints{{QStringLiteral("desktop-entry"), app}};
            if (!visibility.isEmpty())
                hints.insert(QStringLiteral("x-kde-lock-screen-visibility"), visibility);
            if (!category.isEmpty())
                hints.insert(QStringLiteral("category"), category);
            m_notifications->Notify(id, QStringLiteral("Example"), 0, QString(), QStringLiteral("Anna"), QStringLiteral("Secret text"), {}, hints, -1);
        };
        m_privacy->set(QString(), CarPrivacy::Full);
        m_privacy->set(QStringLiteral("Applications/org.example.hidden"), CarPrivacy::Hidden);
        notify(1, QStringLiteral("org.example.chat"), QString(), QString());
        notify(2, QStringLiteral("org.example.hidden"), QString(), QString());
        notify(3, QStringLiteral("org.kde.spacebar"), QString(), QString());
        notify(4, QStringLiteral("org.example.private"), QStringLiteral("sender"), QStringLiteral("im.received"));
        notify(5, QStringLiteral("org.example.news"), QStringLiteral("sender"), QString());
        const QVariantList list = m_host->notifications();
        QCOMPARE(list.size(), 3);
        // A message: the sender
        QCOMPARE(list[1].toMap().value(QStringLiteral("id")).toUInt(), 4u);
        QVERIFY(list[1].toMap().value(QStringLiteral("hidden")).toBool());
        QCOMPARE(list[1].toMap().value(QStringLiteral("title")).toString(), QStringLiteral("Anna"));
        QVERIFY(list[1].toMap().value(QStringLiteral("text")).toString() != QStringLiteral("Secret text"));
        // Opened by the user: the content, but not beyond "only the sender".
        QCOMPARE(m_host->openedNotification(4).value(QStringLiteral("text")).toString(), QStringLiteral("Secret text"));
        QVERIFY(!m_host->openedNotification(4).value(QStringLiteral("hidden")).toBool());
        QCOMPARE(m_host->openedNotification(5).value(QStringLiteral("text")).toString(), QStringLiteral("Secret text"));
        QVERIFY(m_host->openedNotification(2).isEmpty());
        m_privacy->set(QString(), CarPrivacy::Application);
        QVERIFY(m_host->openedNotification(1).value(QStringLiteral("text")).toString() != QStringLiteral("Secret text"));
        m_privacy->set(QString(), CarPrivacy::Full);
        // Not a message: only the application
        QCOMPARE(list[0].toMap().value(QStringLiteral("id")).toUInt(), 5u);
        QCOMPARE(list[0].toMap().value(QStringLiteral("title")).toString(), QStringLiteral("Example"));
        QCOMPARE(list[2].toMap().value(QStringLiteral("text")).toString(), QStringLiteral("Secret text"));
        QCOMPARE(banners.size(), 3);
    }

    void doNotDisturbEmptiesTheLists()
    {
        m_privacy->set(QString(), CarPrivacy::Full);
        m_notifications->Notify(1, QStringLiteral("x"), 0, QString(), QStringLiteral("a"), QStringLiteral("b"), {},
                                {{QStringLiteral("desktop-entry"), QStringLiteral("org.example.chat")}}, -1);
        QVERIFY(!m_host->notifications().isEmpty());
        m_session->simulate({{QStringLiteral("DoNotDisturb"), true}});
        QVERIFY(m_host->doNotDisturb());
        QVERIFY(m_host->conversations().isEmpty());
        QVERIFY(m_host->notifications().isEmpty());
        QVERIFY(m_host->recentCalls().isEmpty());
        QVERIFY(m_host->frequent().isEmpty());
        QCOMPARE(m_host->unread(), 0);
        QSignalSpy banners(m_host, &Host::banner);
        m_notifications->Notify(2, QStringLiteral("x"), 0, QString(), QStringLiteral("a"), QStringLiteral("b"), {},
                                {{QStringLiteral("desktop-entry"), QStringLiteral("org.example.chat")}}, -1);
        QCOMPARE(banners.size(), 0);
        // Contacts stay available for calling.
        QCOMPARE(m_host->contacts().size(), 2);
    }

    void untrustedNotifications()
    {
        m_privacy->set(QString(), CarPrivacy::Full);
        const int rows = m_apps->rowCount();
        const QString fifo = m_dir.path() + QStringLiteral("/icon.png");
        QCOMPARE(mkfifo(QFile::encodeName(fifo).constData(), 0600), 0);
        const QString picture = m_dir.path() + QStringLiteral("/picture.png");
        {
            QFile f(picture);
            QVERIFY(f.open(QIODevice::WriteOnly));
            f.write("x");
        }
        auto notify = [this](uint id, const QString &icon, const QString &app, const QString &summary, const QString &body) {
            m_notifications->Notify(id, QStringLiteral("<b>Example</b>"), 0, icon, summary, body, {},
                                    {{QStringLiteral("desktop-entry"), app}, {QStringLiteral("x-kde-appname"), QStringLiteral("../../../etc/x")}}, -1);
        };
        notify(1, fifo, QStringLiteral("../../../etc/passwd"), QString(10000, QLatin1Char('s')), QString(100000, QLatin1Char('b')));
        notify(2, QStringLiteral("http://example.org/icon.png"), QStringLiteral("org.example.a"), QStringLiteral("t"), QStringLiteral("b"));
        notify(3, QStringLiteral("file://") + picture, QStringLiteral("org.example.b"), QStringLiteral("t"), QStringLiteral("b"));
        notify(4, QStringLiteral("dialog-information"), QStringLiteral("org.example.c"), QStringLiteral("t"), QStringLiteral("b"));
        const QVariantList list = m_host->notifications();
        QCOMPARE(list.size(), 4);
        auto field = [&list](uint id, const char *key) {
            for (const QVariant &v : list)
                if (v.toMap().value(QStringLiteral("id")).toUInt() == id)
                    return v.toMap().value(QLatin1String(key)).toString();
            return QString();
        };
        // Texts cut, markup removed, unsafe icons replaced.
        QVERIFY(field(1, "title").size() <= 201);
        QVERIFY(field(1, "text").size() <= 2001);
        QCOMPARE(field(1, "appName"), QStringLiteral("Example"));
        QCOMPARE(field(1, "appIcon"), QStringLiteral("application-x-executable"));
        QCOMPARE(field(2, "appIcon"), QStringLiteral("application-x-executable"));
        QCOMPARE(field(3, "appIcon"), picture);
        QCOMPARE(field(4, "appIcon"), QStringLiteral("dialog-information"));
        // Names that are no plain file names, or of applications that are
        // not installed, do not reach the settings list.
        QCOMPARE(CarPrivacy::key(QStringLiteral("../a"), QStringLiteral("../b")), QString());
        QCOMPARE(m_apps->rowCount(), rows);
    }

    void notificationsOnlyFromTheServer()
    {
        if (!QDBusConnection::sessionBus().isConnected())
            QSKIP("no session bus");
        // The watcher is registered while a car is connected (init).
        QDBusConnection other = QDBusConnection::connectToBus(QDBusConnection::SessionBus, QStringLiteral("other"));
        QVERIFY(other.isConnected());
        auto call = [&other](uint id) {
            QDBusMessage m = QDBusMessage::createMethodCall(QDBusConnection::sessionBus().baseService(), QStringLiteral("/NotificationWatcher"),
                                                            QStringLiteral("org.kde.NotificationWatcher"), QStringLiteral("Notify"));
            m << id << QStringLiteral("x") << 0u << QString() << QStringLiteral("a") << QStringLiteral("b") << QStringList()
              << QVariantMap{{QStringLiteral("desktop-entry"), QStringLiteral("org.example.chat")}} << -1;
            // The test runs the receiving side's event loop: no waiting here.
            return other.send(m);
        };
        m_privacy->set(QString(), CarPrivacy::Full);
        QVERIFY(call(1));
        QTest::qWait(500);
        QVERIFY(m_host->notifications().isEmpty());
        // The same call from the owner of the server name counts.
        QVERIFY(other.registerService(QStringLiteral("org.freedesktop.Notifications")));
        QTest::qWait(200);
        QVERIFY(call(2));
        QTRY_COMPARE(m_host->notifications().size(), 1);
        other.unregisterService(QStringLiteral("org.freedesktop.Notifications"));
        QDBusConnection::disconnectFromBus(QStringLiteral("other"));
    }

    void codesAreNotCalled()
    {
        QSignalSpy banners(m_host, &Host::banner);
        QSignalSpy failed(m_telephony, &Telephony::callFailed);
        m_host->dial(QStringLiteral("*100#"));
        QCOMPARE(banners.count(), 1);
        QCOMPARE(failed.count(), 0);
        // A number gets as far as the modem, which is missing here.
        m_host->dial(QStringLiteral("0301234567"));
        QCOMPARE(failed.count(), 1);
    }

    void callsOnThePhoneAreSaidOnce()
    {
        QSignalSpy banners(m_host, &Host::banner);
        const auto handsFree = [this](const char *state) { m_session->simulate({{QStringLiteral("HandsFree"), QString::fromLatin1(state)}}); };
        m_session->simulate({{QStringLiteral("Connected"), true}});
        handsFree("connecting");
        handsFree("connected");
        QCOMPARE(banners.count(), 0);
        handsFree("missing");
        QCOMPARE(banners.count(), 1);
        QCOMPARE(banners.first().first().toMap().value(QStringLiteral("kind")).toString(), QStringLiteral("info"));
        handsFree("connecting");
        handsFree("missing");
        QCOMPARE(banners.count(), 1);
        m_session->simulate({{QStringLiteral("Connected"), false}, {QStringLiteral("HandsFree"), QString()}});
        m_session->simulate({{QStringLiteral("Connected"), true}});
        QCOMPARE(banners.count(), 1);
        handsFree("missing");
        QCOMPARE(banners.count(), 2);
    }

    void nothingStaysWithoutACar()
    {
        m_session->simulate({{QStringLiteral("Connected"), false}});
        QVERIFY(!m_host->active());
        QVERIFY(m_host->conversations().isEmpty());
        QVERIFY(m_host->contacts().isEmpty());
        QVERIFY(m_host->recentCalls().isEmpty());
        QVERIFY(m_host->photo(QStringLiteral("a")).isNull());
    }

private:
    QTemporaryDir m_dir;
    CarPrivacy *m_privacy = nullptr;
    SessionState *m_session = nullptr;
    FakeContacts *m_contacts = nullptr;
    FakeSms *m_sms = nullptr;
    FakeHistory *m_history = nullptr;
    Telephony *m_telephony = nullptr;
    Media *m_media = nullptr;
    Notifications *m_notifications = nullptr;
    AppList *m_apps = nullptr;
    Host *m_host = nullptr;
};

QTEST_GUILESS_MAIN(HostTest)
#include "hosttest.moc"
