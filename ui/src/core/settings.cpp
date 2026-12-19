// SPDX-License-Identifier: GPL-3.0-or-later
#include "settings.h"

#include <KConfigGroup>
#include <KLocalizedString>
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
