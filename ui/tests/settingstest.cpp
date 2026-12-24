// SPDX-License-Identifier: GPL-3.0-or-later
#include "applist.h"
#include "privacy.h"
#include "settings.h"

#include <KConfig>
#include <KConfigGroup>
#include <QFile>
#include <QSignalSpy>
#include <QStandardPaths>
#include <QTemporaryDir>
#include <QTest>

class SettingsTest : public QObject
{
    Q_OBJECT

private Q_SLOTS:
    void music()
    {
        Settings s(false);
        QCOMPARE(s.musicApp(), QString());
        QVERIFY(!s.resumeMusic());
        s.setMusicApp(QStringLiteral("org.example.Music"));
        s.setResumeMusic(true);
        // The session reads these keys of the file itself.
        QFile f(QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/linauto/uirc"));
        QVERIFY(f.open(QIODevice::ReadOnly));
        const QByteArray text = f.readAll();
        QVERIFY(text.contains("[Media]"));
        QVERIFY(text.contains("\nPlayer=org.example.Music\n"));
        QVERIFY(text.contains("\nResumeInCar=true\n"));
        s.setMusicApp(QString());
        s.setResumeMusic(false);
    }

    void initTestCase()
    {
        QVERIFY(m_dir.isValid());
        qputenv("XDG_CONFIG_HOME", m_dir.path().toUtf8());
        QStandardPaths::setTestModeEnabled(false);
    }

    void init()
    {
        QFile::remove(m_dir.path() + QStringLiteral("/plasmanotifyrc"));
        QFile::remove(m_dir.path() + QStringLiteral("/linauto/uirc"));
    }

    void defaults()
    {
        CarPrivacy p(false);
        QCOMPARE(p.global(), int(CarPrivacy::Sender));
        QCOMPARE(p.own(QStringLiteral("Applications/org.example.app")), int(CarPrivacy::Full));
        QCOMPARE(p.visibility(QStringLiteral("org.example.app"), QString()), int(CarPrivacy::Sender));
        Settings s(false);
        QCOMPARE(s.readAloud(), int(Settings::SpeakAsk));
    }

    void readsTheNotificationSettings()
    {
        // As the notification settings of Plasma write them
        {
            KConfig c(m_dir.path() + QStringLiteral("/plasmanotifyrc"), KConfig::SimpleConfig);
            c.group(QStringLiteral("Notifications")).writeEntry("CarVisibility", 1);
            c.group(QStringLiteral("Applications")).group(QStringLiteral("org.example.chat")).writeEntry("CarVisibility", 3);
            c.group(QStringLiteral("Services")).group(QStringLiteral("examplemail")).writeEntry("CarVisibility", 4);
        }
        CarPrivacy p(false);
        QCOMPARE(p.global(), int(CarPrivacy::Full));
        QCOMPARE(p.visibility(QStringLiteral("org.example.other"), QString()), int(CarPrivacy::Full));
        QCOMPARE(p.visibility(QStringLiteral("org.example.chat"), QString()), int(CarPrivacy::Application));
        // desktop entry and notifyrc name: the stricter entry
        QCOMPARE(p.visibility(QStringLiteral("org.example.chat"), QStringLiteral("examplemail")), int(CarPrivacy::Hidden));
        QCOMPARE(p.ownKeys().size(), 2);
    }

    void stricterOfSettingAndHint()
    {
        CarPrivacy p(false);
        QVERIFY(p.set(QString(), CarPrivacy::Full));
        QCOMPARE(p.visibility(QStringLiteral("org.example.app"), QString(), QStringLiteral("sender")), int(CarPrivacy::Sender));
        QCOMPARE(p.visibility(QStringLiteral("org.example.app"), QString(), QStringLiteral("unknown")), int(CarPrivacy::Hidden));
        QCOMPARE(p.visibility(QStringLiteral("org.example.app"), QString(), QStringLiteral("full")), int(CarPrivacy::Full));
        QVERIFY(p.set(QStringLiteral("Applications/org.example.app"), CarPrivacy::Application));
        QCOMPARE(p.visibility(QStringLiteral("org.example.app"), QString(), QStringLiteral("sender")), int(CarPrivacy::Application));
        // Back to "as for all applications"
        QVERIFY(p.set(QStringLiteral("Applications/org.example.app"), CarPrivacy::Full));
        QCOMPARE(p.ownKeys().size(), 0);
        // Only entries of the notification settings
        QVERIFY(!p.set(QStringLiteral("Privacy/org.example.app"), CarPrivacy::Hidden));
    }

    void strictOnlyRefusesLooserSettings()
    {
        CarPrivacy phone(false);
        QVERIFY(phone.set(QString(), CarPrivacy::Sender));
        CarPrivacy car(true);
        const QString chat = QStringLiteral("Applications/org.example.chat");
        QVERIFY(!car.allowed(QString(), CarPrivacy::Full));
        QVERIFY(car.allowed(chat, CarPrivacy::Full)); // "as for all" is still only the sender
        QVERIFY(car.set(chat, CarPrivacy::Hidden));
        QVERIFY(!car.set(chat, CarPrivacy::Sender));
        QVERIFY(!car.set(chat, CarPrivacy::Full));
        QVERIFY(car.set(QString(), CarPrivacy::Application));
        QVERIFY(!car.set(QString(), CarPrivacy::Sender));
        // The phone may loosen again.
        QVERIFY(phone.set(chat, CarPrivacy::Full));
        QVERIFY(phone.set(QString(), CarPrivacy::Full));
        Settings carSettings(true);
        QVERIFY(carSettings.setReadAloud(Settings::SpeakNever));
        QVERIFY(!carSettings.setReadAloud(Settings::SpeakAuto));
        Settings phoneSettings(false);
        QVERIFY(phoneSettings.setReadAloud(Settings::SpeakAuto));
    }

    void otherInstanceFollows()
    {
        CarPrivacy a(false);
        CarPrivacy b(false);
        QVERIFY(a.set(QString(), CarPrivacy::Full)); // the file exists from here on
        QSignalSpy spy(&b, &CarPrivacy::changed);
        QVERIFY(spy.wait(2000));
        spy.clear();
        QVERIFY(a.set(QStringLiteral("Services/examplemail"), CarPrivacy::Hidden));
        QVERIFY(spy.wait(2000));
        QCOMPARE(b.visibility(QString(), QStringLiteral("examplemail")), int(CarPrivacy::Hidden));
    }

    void displaySizePerCar()
    {
        Settings s(true);
        const QStringList car{QStringLiteral("id-1"), QStringLiteral("model-m")};
        QCOMPARE(s.displaySize(car), 100);
        QCOMPARE(s.displaySize({}), 100);
        s.setDisplaySize(car, QStringLiteral("Example Car"), 120);
        QCOMPARE(s.displaySize(car), 120);
        // Paired anew with another identifier, or a second car of the
        // model: starts with that size, and keeps its own from then on
        const QStringList second{QStringLiteral("id-2"), QStringLiteral("model-m")};
        QCOMPARE(s.displaySize(second), 120);
        QCOMPARE(s.displaySize({QStringLiteral("model-m")}), 120);
        s.setDisplaySize(second, QStringLiteral("Example Car"), 80);
        QCOMPARE(s.displaySize(second), 80);
        QCOMPARE(s.displaySize(car), 120);
        QCOMPARE(s.cars().size(), 2);
        QCOMPARE(s.cars().first().toMap().value(QStringLiteral("name")).toString(), QStringLiteral("Example Car"));
        // Limits
        s.setDisplaySize(car, QString(), 500);
        QCOMPARE(s.displaySize(car), int(Settings::MaxDisplaySize));
        // Another reader of the file sees it
        Settings other(false);
        QCOMPARE(other.displaySize(car), int(Settings::MaxDisplaySize));
        QCOMPARE(s.displaySize({QStringLiteral("model-other")}), 100);
    }

    void keysOfApplications()
    {
        // Without a notifyrc file: the desktop entry
        QCOMPARE(CarPrivacy::key(QStringLiteral("org.example.app"), QStringLiteral("nosuchrc")), QStringLiteral("Applications/org.example.app"));
        QCOMPARE(CarPrivacy::key(QString(), QString()), QString());
    }

    void appListHasBuiltIns()
    {
        CarPrivacy p(false);
        AppList list(&p);
        QVERIFY(list.rowCount() >= 2);
        QCOMPARE(list.data(list.index(0), AppList::KindRole).toString(), QStringLiteral("phone"));
        QCOMPARE(list.data(list.index(1), AppList::KindRole).toString(), QStringLiteral("sms"));
        QVERIFY(p.set(list.data(list.index(1), AppList::KeyRole).toString(), CarPrivacy::Hidden));
        QCOMPARE(list.data(list.index(1), AppList::VisibilityRole).toInt(), int(CarPrivacy::Hidden));
    }

private:
    QTemporaryDir m_dir;
};

QTEST_GUILESS_MAIN(SettingsTest)
#include "settingstest.moc"
