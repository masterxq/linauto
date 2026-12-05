// SPDX-License-Identifier: GPL-3.0-or-later
#include "privacy.h"

#include <KConfig>
#include <QFileInfo>
#include <QFileSystemWatcher>
#include <QHash>
#include <QStandardPaths>

const QString CarPrivacy::PhoneApp = QStringLiteral("org.kde.plasma.dialer");
const QString CarPrivacy::PhoneNotifyRc = QStringLiteral("plasma-dialer");
const QString CarPrivacy::SmsApp = QStringLiteral("org.kde.spacebar");
const QString CarPrivacy::SmsNotifyRc = QStringLiteral("spacebar");

static const char *const Key = "CarVisibility";
static const QString Applications = QStringLiteral("Applications");
static const QString Services = QStringLiteral("Services");

static QString configFile()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/plasmanotifyrc");
}

CarPrivacy::CarPrivacy(bool strictOnly, QObject *parent)
    : QObject(parent)
    , m_strictOnly(strictOnly)
    , m_config(KSharedConfig::openConfig(configFile(), KConfig::SimpleConfig))
    , m_fileWatcher(new QFileSystemWatcher(this))
{
    // Every writer replaces the file: follow the path, not the file.
    connect(m_fileWatcher, &QFileSystemWatcher::fileChanged, this, &CarPrivacy::reload);
    // Until there is a file, its directory.
    connect(m_fileWatcher, &QFileSystemWatcher::directoryChanged, this, [this] {
        if (QFileInfo::exists(configFile()))
            reload();
    });
    watch();
}

void CarPrivacy::watch()
{
    const QString dir = QFileInfo(configFile()).path();
    if (QFileInfo::exists(configFile())) {
        if (!m_fileWatcher->files().contains(configFile()))
            m_fileWatcher->addPath(configFile());
        if (m_fileWatcher->directories().contains(dir))
            m_fileWatcher->removePath(dir);
    } else if (!m_fileWatcher->directories().contains(dir) && QFileInfo::exists(dir)) {
        m_fileWatcher->addPath(dir);
    }
}

void CarPrivacy::reload()
{
    m_config->reparseConfiguration();
    watch();
    ++m_revision;
    Q_EMIT changed();
}

static int level(const KConfigGroup &g, int fallback)
{
    return qBound(int(CarPrivacy::Full), g.readEntry(Key, fallback), int(CarPrivacy::Hidden));
}

int CarPrivacy::global() const
{
    // Plasma's default: only the sender
    return level(m_config->group(QStringLiteral("Notifications")), Sender);
}

KConfigGroup CarPrivacy::group(const QString &key) const
{
    const qsizetype slash = key.indexOf(QLatin1Char('/'));
    const QString parent = key.left(slash);
    if (slash <= 0 || (parent != Applications && parent != Services))
        return {};
    return m_config->group(parent).group(key.mid(slash + 1));
}

int CarPrivacy::own(const QString &key) const
{
    const KConfigGroup g = group(key);
    return g.isValid() ? level(g, Full) : int(Full);
}

int CarPrivacy::effective(const QString &key) const
{
    return key.isEmpty() ? global() : qMax(global(), own(key));
}

int CarPrivacy::visibility(const QString &desktopEntry, const QString &notifyRcName) const
{
    int v = global();
    if (!desktopEntry.isEmpty())
        v = qMax(v, own(Applications + QLatin1Char('/') + desktopEntry));
    if (!notifyRcName.isEmpty()) {
        v = qMax(v, own(Services + QLatin1Char('/') + notifyRcName));
        // An application whose notifyrc file names its desktop entry is
        // configured under that entry.
        const QString k = key(QString(), notifyRcName);
        if (k.startsWith(Applications))
            v = qMax(v, own(k));
    }
    return v;
}

int CarPrivacy::visibility(const QString &desktopEntry, const QString &notifyRcName, const QString &hint) const
{
    return qMax(visibility(desktopEntry, notifyRcName), hintLevel(hint));
}

bool CarPrivacy::allowed(const QString &key, int value) const
{
    if (value < Full || value > Hidden || (!key.isEmpty() && !group(key).isValid()))
        return false;
    if (!m_strictOnly)
        return true;
    // Never looser than now, for the application and, for the setting of
    // all applications, for every application following it.
    return key.isEmpty() ? value >= global() : qMax(global(), value) >= effective(key);
}

bool CarPrivacy::set(const QString &key, int value)
{
    if (!allowed(key, value))
        return false;
    KConfigGroup g = key.isEmpty() ? m_config->group(QStringLiteral("Notifications")) : group(key);
    // Notify: the shell and the settings module follow at once.
    if (!key.isEmpty() && value == Full)
        g.deleteEntry(Key, KConfigBase::Notify);
    else
        g.writeEntry(Key, value, KConfigBase::Notify);
    m_config->sync();
    watch();
    ++m_revision;
    Q_EMIT changed();
    return true;
}

QStringList CarPrivacy::ownKeys() const
{
    QStringList keys;
    for (const QString &parent : {Applications, Services}) {
        const KConfigGroup p = m_config->group(parent);
        for (const QString &name : p.groupList())
            if (level(p.group(name), Full) > Full)
                keys << parent + QLatin1Char('/') + name;
    }
    return keys;
}

QStringList CarPrivacy::knownApplications() const
{
    return m_config->group(Applications).groupList();
}

bool CarPrivacy::validName(const QString &name)
{
    return !name.isEmpty() && name.size() <= 255 && !name.contains(QLatin1Char('/')) && name != QLatin1String(".") && name != QLatin1String("..");
}

QString CarPrivacy::key(const QString &desktopEntry, const QString &notifyRcName)
{
    // Both names come from notifications of any program: only plain file
    // names count.
    if (validName(notifyRcName)) {
        // notifyrc files come with installed packages: read each once
        static QHash<QString, QString> keys;
        auto it = keys.constFind(notifyRcName);
        if (it == keys.cend()) {
            QString k;
            const QString path =
                QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("knotifications6/%1.notifyrc").arg(notifyRcName));
            if (!path.isEmpty()) {
                // The group refers to its KConfig, which has to outlive it.
                const KConfig rc(path, KConfig::SimpleConfig);
                const QString entry = rc.group(QStringLiteral("Global")).readEntry("DesktopEntry", QString());
                k = !validName(entry) ? Services + QLatin1Char('/') + notifyRcName : Applications + QLatin1Char('/') + entry;
            }
            // Names without a file are not kept: there may be any number.
            if (k.isEmpty())
                return validName(desktopEntry) ? Applications + QLatin1Char('/') + desktopEntry : QString();
            it = keys.insert(notifyRcName, k);
        }
        return *it;
    }
    return validName(desktopEntry) ? Applications + QLatin1Char('/') + desktopEntry : QString();
}

int CarPrivacy::hintLevel(const QString &hint)
{
    if (hint.isEmpty() || hint == QLatin1String("full"))
        return Full;
    if (hint == QLatin1String("sender"))
        return Sender;
    if (hint == QLatin1String("application"))
        return Application;
    return Hidden;
}
