// SPDX-License-Identifier: GPL-3.0-or-later
#include "settings.h"

#include <KConfigGroup>
#include <KLocalizedString>
#include <QDir>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QLocale>
#include <QStandardPaths>

const QString Settings::PhoneApp = QStringLiteral("org.kde.plasma.dialer");
const QString Settings::SmsApp = QStringLiteral("org.kde.spacebar");

static const char *const ShowNames[] = {"content", "sender", "nothing"};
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
    ++m_revision;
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
    ++m_revision;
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
    ++m_revision;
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

int Settings::read(const QString &app, const QString &axis) const
{
    const KConfigGroup g = app.isEmpty() ? m_config->group(QStringLiteral("Privacy"))
                                         : m_config->group(QStringLiteral("Privacy")).group(app);
    const QString v = g.readEntry(axis == QLatin1String("show") ? "Show" : "Speak", QString());
    const auto *names = axis == QLatin1String("show") ? ShowNames : SpeakNames;
    for (int i = 0; i < 3; ++i)
        if (v == QLatin1String(names[i]))
            return i;
    return -1;
}

int Settings::effective(const QString &app, const QString &axis) const
{
    int own = app.isEmpty() ? -1 : read(app, axis);
    if (own >= 0)
        return own;
    const int def = read(QString(), axis);
    // Defaults without a setting: sender only, ask before reading aloud.
    return def >= 0 ? def : 1;
}

int Settings::show(const QString &app) const
{
    int s = effective(app, QStringLiteral("show"));
    // Calls know no content: "content" means showing the caller.
    if (app == PhoneApp && s == Content)
        s = Sender;
    return s;
}

int Settings::speak(const QString &app) const
{
    return effective(app, QStringLiteral("speak"));
}

int Settings::ownShow(const QString &app) const
{
    return app.isEmpty() ? effective(app, QStringLiteral("show")) : read(app, QStringLiteral("show"));
}

int Settings::ownSpeak(const QString &app) const
{
    return app.isEmpty() ? effective(app, QStringLiteral("speak")) : read(app, QStringLiteral("speak"));
}

bool Settings::allowed(const QString &app, const QString &axis, int value) const
{
    if (!m_strictOnly)
        return true;
    const int now = effective(app, axis);
    const int then = value >= 0 ? value : effective(QString(), axis);
    // For the default: a looser one would loosen every application
    // following it.
    return then >= now;
}

bool Settings::setRule(const QString &app, const QString &axis, int value)
{
    if (axis != QLatin1String("show") && axis != QLatin1String("speak"))
        return false;
    if (app.isEmpty() && value < 0)
        return false;
    if (!allowed(app, axis, value))
        return false;
    const char *key = axis == QLatin1String("show") ? "Show" : "Speak";
    const auto *names = axis == QLatin1String("show") ? ShowNames : SpeakNames;
    KConfigGroup privacy = m_config->group(QStringLiteral("Privacy"));
    if (app.isEmpty()) {
        privacy.writeEntry(key, names[qBound(0, value, 2)]);
    } else {
        KConfigGroup g = privacy.group(app);
        if (value < 0)
            g.deleteEntry(key);
        else
            g.writeEntry(key, names[qBound(0, value, 2)]);
    }
    m_config->sync();
    ++m_revision;
    Q_EMIT changed();
    return true;
}

QStringList Settings::ruleApps() const
{
    return m_config->group(QStringLiteral("Privacy")).groupList();
}

int Settings::capped(int show, const QString &lockScreenVisibility)
{
    if (lockScreenVisibility == QLatin1String("secret"))
        return Nothing;
    if (lockScreenVisibility == QLatin1String("private"))
        return qMax(show, int(Sender));
    return show;
}
