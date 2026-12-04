// SPDX-License-Identifier: GPL-3.0-or-later
#include "applist.h"
#include "settings.h"

#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>

class SettingsTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void initTestCase()
    {
        QVERIFY(m_dir.isValid());
        qputenv("XDG_CONFIG_HOME", m_dir.path().toUtf8());
        QStandardPaths::setTestModeEnabled(false);
    }

    void defaults()
    {
        Settings s(false);
        QCOMPARE(s.show(QString()), int(Settings::Sender));
        QCOMPARE(s.speak(QString()), int(Settings::SpeakAsk));
        QCOMPARE(s.show(QStringLiteral("org.example.app")), int(Settings::Sender));
        QCOMPARE(s.ownShow(QStringLiteral("org.example.app")), -1);
    }

    void appRuleOverridesDefault()
    {
        Settings s(false);
        QVERIFY(s.setRule(QString(), QStringLiteral("show"), Settings::Content));
        QVERIFY(s.setRule(QStringLiteral("org.example.chat"), QStringLiteral("show"), Settings::Nothing));
        QCOMPARE(s.show(QStringLiteral("org.example.other")), int(Settings::Content));
        QCOMPARE(s.show(QStringLiteral("org.example.chat")), int(Settings::Nothing));
        // Back to the default
        QVERIFY(s.setRule(QStringLiteral("org.example.chat"), QStringLiteral("show"), -1));
        QCOMPARE(s.show(QStringLiteral("org.example.chat")), int(Settings::Content));
        // The default cannot be "follow the default"
        QVERIFY(!s.setRule(QString(), QStringLiteral("show"), -1));
    }

    void callsShowNoContent()
    {
        Settings s(false);
        QVERIFY(s.setRule(Settings::PhoneApp, QStringLiteral("show"), Settings::Content));
        QCOMPARE(s.show(Settings::PhoneApp), int(Settings::Sender));
    }

    void strictOnlyRefusesLooserRules()
    {
        Settings phone(false);
        QVERIFY(phone.setRule(QString(), QStringLiteral("show"), Settings::Sender));
        QVERIFY(phone.setRule(QStringLiteral("org.example.chat"), QStringLiteral("show"), -1));
        Settings car(true);
        QVERIFY(!car.allowed(QStringLiteral("org.example.chat"), QStringLiteral("show"), Settings::Content));
        QVERIFY(!car.setRule(QStringLiteral("org.example.chat"), QStringLiteral("show"), Settings::Content));
        QVERIFY(car.setRule(QStringLiteral("org.example.chat"), QStringLiteral("show"), Settings::Nothing));
        // Following the default (sender only) is looser than nothing.
        QVERIFY(!car.setRule(QStringLiteral("org.example.chat"), QStringLiteral("show"), -1));
        QVERIFY(!car.setRule(QString(), QStringLiteral("show"), Settings::Content));
        QVERIFY(car.setRule(QString(), QStringLiteral("show"), Settings::Nothing));
        // The phone may loosen again.
        QVERIFY(phone.setRule(QString(), QStringLiteral("show"), Settings::Content));
    }

    void otherInstanceFollows()
    {
        Settings a(false);
        Settings b(false);
        QSignalSpy spy(&b, &Settings::changed);
        QVERIFY(a.setRule(QStringLiteral("org.example.mail"), QStringLiteral("speak"), Settings::SpeakNever));
        QVERIFY(spy.wait(2000));
        QCOMPARE(b.speak(QStringLiteral("org.example.mail")), int(Settings::SpeakNever));
    }

    void cappedByTheNotification()
    {
        QCOMPARE(Settings::capped(Settings::Content, QStringLiteral("private")), int(Settings::Sender));
        QCOMPARE(Settings::capped(Settings::Content, QStringLiteral("secret")), int(Settings::Nothing));
        QCOMPARE(Settings::capped(Settings::Nothing, QStringLiteral("public")), int(Settings::Nothing));
    }

    void appListHasBuiltIns()
    {
        Settings s(false);
        AppList list(&s);
        QVERIFY(list.rowCount() >= 2);
        QCOMPARE(list.data(list.index(0), AppList::KindRole).toString(), QStringLiteral("phone"));
        QCOMPARE(list.data(list.index(1), AppList::KindRole).toString(), QStringLiteral("sms"));
    }

private:
    QTemporaryDir m_dir;
};

QTEST_GUILESS_MAIN(SettingsTest)
#include "settingstest.moc"
