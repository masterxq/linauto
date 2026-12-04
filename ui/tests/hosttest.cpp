// SPDX-License-Identifier: GPL-3.0-or-later
// The privacy rules and "do not disturb" as the car user interface gets
// the data, with sources that deliver test data.
#include "applist.h"
#include "host.h"
#include "media.h"
#include "session.h"
#include "settings.h"
#include "telephony.h"

#include <QFile>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>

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
    void send(const QStringList &numbers, const QString &text) override { sent << numbers.join(QLatin1Char('~')) + QLatin1Char(':') + text; }
    void markRead(const QStringList &) override {}
    bool m_active = false;
    QStringList sent;
};

class FakeHistory : public CallHistorySource
{
public:
    void setActive(bool) override {}
    void fetch() override
    {
        CallRecord a{QStringLiteral("+49 151 00000001"), QDateTime::currentDateTime(), true, true, 0};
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
        QFile::remove(m_dir.path() + QStringLiteral("/linauto/uirc"));
        m_settings = new Settings(false);
        m_session = new SessionState;
        m_contacts = new FakeContacts;
        m_sms = new FakeSms;
        m_history = new FakeHistory;
        m_telephony = new Telephony;
        m_media = new Media;
        m_notifications = new Notifications;
        m_apps = new AppList(m_settings);
        m_host = new Host(m_settings, m_session, m_contacts, m_sms, m_history, m_telephony, m_media, m_notifications, m_apps);
        m_settings->setRule(QString(), QStringLiteral("show"), Settings::Sender);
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
        delete m_settings;
    }

    void senderOnlyHidesContent()
    {
        QCOMPARE(m_host->conversations().size(), 1);
        const QVariantMap c = m_host->conversations().first().toMap();
        QCOMPARE(c.value(QStringLiteral("title")).toString(), QStringLiteral("Anna Berger"));
        QVERIFY(c.value(QStringLiteral("hidden")).toBool());
        QVERIFY(!c.value(QStringLiteral("preview")).toString().contains(QLatin1String("key")));
        m_host->openConversation(c.value(QStringLiteral("key")).toString());
        QVERIFY(m_host->conversation().value(QStringLiteral("hidden")).toBool());
        QVERIFY(m_host->conversation().value(QStringLiteral("messages")).toList().isEmpty());
        QCOMPARE(m_host->conversation().value(QStringLiteral("received")).toInt(), 1);
    }

    void contentShowsText()
    {
        m_settings->setRule(m_sms->ownerApp(), QStringLiteral("show"), Settings::Content);
        const QVariantMap c = m_host->conversations().first().toMap();
        QCOMPARE(c.value(QStringLiteral("preview")).toString(), QStringLiteral("Bring the key"));
        m_host->openConversation(c.value(QStringLiteral("key")).toString());
        QCOMPARE(m_host->conversation().value(QStringLiteral("messages")).toList().size(), 1);
        m_host->sendSms(c.value(QStringLiteral("key")).toString(), QStringLiteral("On my way."));
        QCOMPARE(m_sms->sent, QStringList{QStringLiteral("015100000001:On my way.")});
    }

    void nothingHidesTheApplication()
    {
        m_settings->setRule(m_sms->ownerApp(), QStringLiteral("show"), Settings::Nothing);
        QVERIFY(m_host->conversations().isEmpty());
        QCOMPARE(m_host->unread(), 0);
    }

    void callsAndFrequent()
    {
        QCOMPARE(m_host->recentCalls().size(), 3);
        QCOMPARE(m_host->recentCalls().first().toMap().value(QStringLiteral("title")).toString(), QStringLiteral("Anna Berger"));
        QVERIFY(m_host->recentCalls().first().toMap().value(QStringLiteral("missed")).toBool());
        QCOMPARE(m_host->frequent().first().toMap().value(QStringLiteral("title")).toString(), QStringLiteral("Anna Berger"));
        m_settings->setRule(Settings::PhoneApp, QStringLiteral("show"), Settings::Nothing);
        QVERIFY(m_host->recentCalls().isEmpty());
        QVERIFY(m_host->frequent().isEmpty());
    }

    void notificationsFollowTheRules()
    {
        QSignalSpy banners(m_host, &Host::banner);
        auto notify = [this](uint id, const QString &app, const QString &visibility) {
            QVariantMap hints{{QStringLiteral("desktop-entry"), app}};
            if (!visibility.isEmpty())
                hints.insert(QStringLiteral("x-kde-lock-screen-visibility"), visibility);
            m_notifications->Notify(id, app, 0, QString(), QStringLiteral("Anna"), QStringLiteral("Secret text"), {}, hints, -1);
        };
        m_settings->setRule(QString(), QStringLiteral("show"), Settings::Content);
        m_settings->setRule(QStringLiteral("org.example.hidden"), QStringLiteral("show"), Settings::Nothing);
        notify(1, QStringLiteral("org.example.chat"), QString());
        notify(2, QStringLiteral("org.example.hidden"), QString());
        notify(3, QStringLiteral("org.kde.spacebar"), QString());
        notify(4, QStringLiteral("org.example.private"), QStringLiteral("private"));
        const QVariantList list = m_host->notifications();
        QCOMPARE(list.size(), 2);
        QCOMPARE(list[0].toMap().value(QStringLiteral("id")).toUInt(), 4u);
        QVERIFY(list[0].toMap().value(QStringLiteral("hidden")).toBool());
        QVERIFY(list[0].toMap().value(QStringLiteral("text")).toString() != QStringLiteral("Secret text"));
        QCOMPARE(list[1].toMap().value(QStringLiteral("text")).toString(), QStringLiteral("Secret text"));
        QCOMPARE(banners.size(), 2);
    }

    void doNotDisturbEmptiesTheLists()
    {
        m_settings->setRule(QString(), QStringLiteral("show"), Settings::Content);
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
    Settings *m_settings = nullptr;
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
