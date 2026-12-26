// SPDX-License-Identifier: GPL-3.0-or-later
#include "settings.h"

#include <KConfigGroup>
#include <KLocalizedString>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCall>
#include <QDir>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QLocale>
#include <QStandardPaths>

static const char *const SpeakNames[] = {"auto", "ask", "never"};

static QString configFile()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/linauto/uirc");
}

Settings::Settings(bool strictOnly, QObject *parent)
    : QObject(parent)
    , m_strictOnly(strictOnly)
    , m_config(KSharedConfig::openConfig(configFile(), KConfig::SimpleConfig))
    , m_watcher(new QFileSystemWatcher(this))
{
    QDir().mkpath(QFileInfo(configFile()).path());
    connect(m_watcher, &QFileSystemWatcher::directoryChanged, this, &Settings::reload);
    connect(m_watcher, &QFileSystemWatcher::fileChanged, this, &Settings::reload);
    watch();
}

void Settings::watch()
{
    // KConfig replaces the file on writing: follow the directory as well.
    const QString dir = QFileInfo(configFile()).path();
    if (!m_watcher->directories().contains(dir))
        m_watcher->addPath(dir);
    if (QFileInfo::exists(configFile()) && !m_watcher->files().contains(configFile()))
        m_watcher->addPath(configFile());
}

void Settings::reload()
{
    m_config->reparseConfiguration();
    watch();
    Q_EMIT changed();
}

int Settings::theme() const
{
    return qBound(0, m_config->group(QStringLiteral("Display")).readEntry("Theme", 0), 2);
}

void Settings::setTheme(int theme)
{
    if (theme == this->theme())
        return;
    m_config->group(QStringLiteral("Display")).writeEntry("Theme", theme);
    m_config->sync();
    Q_EMIT changed();
}

QString Settings::language() const
{
    return m_config->group(QStringLiteral("Display")).readEntry("Language", QString());
}

void Settings::setLanguage(const QString &language)
{
    if (language == this->language())
        return;
    m_config->group(QStringLiteral("Display")).writeEntry("Language", language);
    m_config->sync();
    Q_EMIT changed();
}

QString Settings::localeName() const
{
    const QString l = language();
    if (l == QLatin1String("de"))
        return QStringLiteral("de_DE");
    if (l == QLatin1String("en"))
        return QStringLiteral("en_GB");
    return QLocale::system().name();
}

QStringList Settings::quickReplies() const
{
    const QStringList own = m_config->group(QStringLiteral("Messages")).readEntry("QuickReplies", QStringList());
    if (!own.isEmpty())
        return own;
    return {i18nc("@info quick reply", "I am driving, I will get back to you later."),
            i18nc("@info quick reply", "On my way."),
            i18nc("@info quick reply", "Yes"),
            i18nc("@info quick reply", "No")};
}

QString Settings::messenger() const
{
    return m_config->group(QStringLiteral("Messages")).readEntry("Messenger", QString());
}

void Settings::setMessenger(const QString &id)
{
    if (id == messenger())
        return;
    m_config->group(QStringLiteral("Messages")).writeEntry("Messenger", id);
    m_config->sync();
    Q_EMIT changed();
}

QString Settings::musicApp() const
{
    return m_config->group(QStringLiteral("Media")).readEntry("Player", QString());
}

void Settings::setMusicApp(const QString &id)
{
    if (id == musicApp())
        return;
    m_config->group(QStringLiteral("Media")).writeEntry("Player", id);
    m_config->sync();
    Q_EMIT changed();
}

QString Settings::navigationApp() const
{
    return m_config->group(QStringLiteral("Navigation")).readEntry("Application", QString());
}

void Settings::setNavigationApp(const QString &id)
{
    if (id == navigationApp())
        return;
    m_config->group(QStringLiteral("Navigation")).writeEntry("Application", id);
    m_config->sync();
    Q_EMIT changed();
}

QString Settings::account(const QString &appId) const
{
    return m_config->group(QStringLiteral("Accounts")).readEntry(appId, QString());
}

void Settings::setAccount(const QString &appId, const QString &account)
{
    KConfigGroup g = m_config->group(QStringLiteral("Accounts"));
    if (account.isEmpty())
        g.deleteEntry(appId);
    else
        g.writeEntry(appId, account);
    m_config->sync();
}

bool Settings::resumeMusic() const
{
    return m_config->group(QStringLiteral("Media")).readEntry("ResumeInCar", false);
}

void Settings::setResumeMusic(bool on)
{
    if (on == resumeMusic())
        return;
    m_config->group(QStringLiteral("Media")).writeEntry("ResumeInCar", on);
    m_config->sync();
    Q_EMIT changed();
}

bool Settings::voice() const
{
    return m_config->group(QStringLiteral("Voice")).readEntry("Enabled", true);
}

void Settings::setVoice(bool on)
{
    if (on == voice())
        return;
    m_config->group(QStringLiteral("Voice")).writeEntry("Enabled", on);
    m_config->sync();
    Q_EMIT changed();
}

bool Settings::zoomButtons() const
{
    return m_config->group(QStringLiteral("Navigation")).readEntry("ZoomButtons", false);
}

void Settings::setZoomButtons(bool on)
{
    if (on == zoomButtons())
        return;
    m_config->group(QStringLiteral("Navigation")).writeEntry("ZoomButtons", on);
    m_config->sync();
    Q_EMIT changed();
}

// The defaults are those of the session service (session.toml).
bool Settings::connection(const char *key, bool fallback) const
{
    return m_config->group(QStringLiteral("Connection")).readEntry(key, fallback);
}

void Settings::setConnection(const char *key, bool fallback, bool on)
{
    if (on == connection(key, fallback))
        return;
    m_config->group(QStringLiteral("Connection")).writeEntry(key, on);
    m_config->sync();
    // The session service follows at once.
    QDBusConnection::sessionBus().asyncCall(QDBusMessage::createMethodCall(QStringLiteral("org.linauto.Session"), QStringLiteral("/org/linauto/Session"),
                                                                           QStringLiteral("org.linauto.Session1"), QStringLiteral("ReloadSettings")));
    Q_EMIT changed();
}

bool Settings::wireless() const
{
    return connection("Wireless", true);
}

void Settings::setWireless(bool on)
{
    setConnection("Wireless", true, on);
}

bool Settings::preferWireless() const
{
    return wireless() && connection("PreferWireless", false);
}

void Settings::setPreferWireless(bool on)
{
    setConnection("PreferWireless", false, on);
}

bool Settings::switchWifiOn() const
{
    return connection("SwitchWifiOn", true);
}

void Settings::setSwitchWifiOn(bool on)
{
    setConnection("SwitchWifiOn", true, on);
}

bool Settings::switchBluetoothOn() const
{
    return connection("SwitchBluetoothOn", true);
}

void Settings::setSwitchBluetoothOn(bool on)
{
    setConnection("SwitchBluetoothOn", true, on);
}

static const QLatin1String CarGroup("Car ");

/// The group of the car that knows the most specific of `keys`, or "".
QString Settings::carGroup(const QStringList &keys) const
{
    const QStringList groups = m_config->groupList();
    for (const QString &key : keys)
        for (const QString &group : groups)
            if (group.startsWith(CarGroup) && m_config->group(group).readEntry("Keys", QStringList()).contains(key))
                return group;
    return {};
}

int Settings::displaySize(const QStringList &keys) const
{
    const QString group = carGroup(keys);
    return group.isEmpty() ? 100 : qBound(MinDisplaySize, m_config->group(group).readEntry("DisplaySize", 100), MaxDisplaySize);
}

void Settings::setDisplaySize(const QStringList &keys, const QString &carName, int percent)
{
    if (keys.isEmpty())
        return;
    percent = qBound(MinDisplaySize, percent, MaxDisplaySize);
    // The group of this very car; one that only shares the model stays
    // as it is.
    QString group = carGroup({keys.first()});
    if (group.isEmpty()) {
        if (percent == displaySize(keys))
            return;
        group = CarGroup + keys.first();
    }
    KConfigGroup g = m_config->group(group);
    if (g.readEntry("DisplaySize", 0) == percent)
        return;
    g.writeEntry("DisplaySize", percent);
    g.writeEntry("Keys", keys);
    if (!carName.isEmpty())
        g.writeEntry("Name", carName);
    m_config->sync();
    Q_EMIT changed();
}

QVariantList Settings::cars() const
{
    QVariantList list;
    QStringList groups = m_config->groupList();
    groups.sort();
    for (const QString &group : std::as_const(groups)) {
        if (!group.startsWith(CarGroup))
            continue;
        const KConfigGroup g = m_config->group(group);
        list << QVariantMap{{QStringLiteral("keys"), g.readEntry("Keys", QStringList())},
                            {QStringLiteral("name"), g.readEntry("Name", QString())},
                            {QStringLiteral("size"), qBound(MinDisplaySize, g.readEntry("DisplaySize", 100), MaxDisplaySize)}};
    }
    return list;
}

int Settings::readAloud() const
{
    const QString v = m_config->group(QStringLiteral("Messages")).readEntry("ReadAloud", QString());
    for (int i = 0; i < 3; ++i)
        if (v == QLatin1String(SpeakNames[i]))
            return i;
    // Without a setting: ask before reading aloud.
    return SpeakAsk;
}

bool Settings::readAloudAllowed(int value) const
{
    return value >= SpeakAuto && value <= SpeakNever && (!m_strictOnly || value >= readAloud());
}

bool Settings::setReadAloud(int value)
{
    if (!readAloudAllowed(value))
        return false;
    if (value == readAloud())
        return true;
    m_config->group(QStringLiteral("Messages")).writeEntry("ReadAloud", SpeakNames[value]);
    m_config->sync();
    Q_EMIT changed();
    return true;
}
