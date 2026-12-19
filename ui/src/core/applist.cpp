// SPDX-License-Identifier: GPL-3.0-or-later
#include "applist.h"
#include "carapps.h"
#include "privacy.h"

#include <KConfig>
#include <KConfigGroup>
#include <KDesktopFile>
#include <KLocalizedString>
#include <QStandardPaths>

// The entries of the built-in functions where the notification settings
// have them.
static const QString &phoneKey()
{
    static const QString key = CarPrivacy::key(CarPrivacy::PhoneApp, CarPrivacy::PhoneNotifyRc);
    return key;
}

static const QString &smsKey()
{
    static const QString key = CarPrivacy::key(CarPrivacy::SmsApp, CarPrivacy::SmsNotifyRc);
    return key;
}

AppList::AppList(CarPrivacy *privacy, QObject *parent)
    : QAbstractListModel(parent)
    , m_privacy(privacy)
{
    connect(privacy, &CarPrivacy::changed, this, &AppList::rebuild);
    rebuild();
}

static QString desktopPath(const QString &appId)
{
    if (!CarPrivacy::validName(appId))
        return {};
    return QStandardPaths::locate(QStandardPaths::ApplicationsLocation, appId + QStringLiteral(".desktop"));
}

QString AppList::appIcon(const QString &appId)
{
    const QString path = desktopPath(appId);
    return path.isEmpty() ? QStringLiteral("application-x-executable") : CarAppInfo::carIcon(KDesktopFile(path));
}

AppList::Entry AppList::readEntry(const QString &key)
{
    if (key == phoneKey())
        return {i18nc("@label privacy setting of the built-in function", "Phone calls"), QStringLiteral("call-start")};
    if (key == smsKey())
        return {i18nc("@label privacy setting of the built-in function", "SMS"), QStringLiteral("mail-message")};
    const QString name = key.section(QLatin1Char('/'), 1);
    if (key.startsWith(QLatin1String("Services/"))) {
        const QString path = QStandardPaths::locate(QStandardPaths::GenericDataLocation, QStringLiteral("knotifications6/%1.notifyrc").arg(name));
        if (path.isEmpty())
            return {name, QStringLiteral("preferences-desktop-notification")};
        // The group refers to its KConfig, which has to outlive it.
        const KConfig rc(path, KConfig::SimpleConfig);
        const KConfigGroup g = rc.group(QStringLiteral("Global"));
        QString text = g.readEntry("Name", QString());
        if (text.isEmpty())
            text = g.readEntry("Comment", name);
        return {text, g.readEntry("IconName", QStringLiteral("preferences-desktop-notification"))};
    }
    const QString path = desktopPath(name);
    if (path.isEmpty())
        return {name, QStringLiteral("application-x-executable")};
    const KDesktopFile file(path);
    return {file.readName().isEmpty() ? name : file.readName(), file.readIcon()};
}

const AppList::Entry &AppList::entry(const QString &key)
{
    auto it = m_entries.find(key);
    if (it == m_entries.end())
        it = m_entries.insert(key, readEntry(key));
    return *it;
}

void AppList::retranslate()
{
    beginResetModel();
    m_entries.clear();
    for (const QString &k : std::as_const(m_keys))
        entry(k);
    endResetModel();
}

void AppList::note(const QString &desktopEntry, const QString &notifyRcName)
{
    const QString key = CarPrivacy::key(desktopEntry, notifyRcName);
    if (key.isEmpty() || m_seen.contains(key))
        return;
    // Notifications may name any application: only installed ones count.
    if (key.startsWith(QLatin1String("Applications/")) && desktopPath(key.section(QLatin1Char('/'), 1)).isEmpty())
        return;
    m_seen << key;
    if (!m_keys.contains(key))
        rebuild();
}

void AppList::rebuild()
{
    QStringList others = m_privacy->ownKeys();
    // Plasma notes every application that sent a notification.
    for (const QString &app : m_privacy->knownApplications())
        if (!desktopPath(app).isEmpty())
            others << QStringLiteral("Applications/") + app;
    others << m_seen;
    // The built-in functions have one entry each.
    for (const QString &k : {phoneKey(), smsKey(), QStringLiteral("Applications/") + CarPrivacy::PhoneApp, QStringLiteral("Applications/") + CarPrivacy::SmsApp,
                             QStringLiteral("Services/") + CarPrivacy::PhoneNotifyRc, QStringLiteral("Services/") + CarPrivacy::SmsNotifyRc})
        others.removeAll(k);
    others.removeDuplicates();
    for (const QString &k : std::as_const(others))
        entry(k);
    std::sort(others.begin(), others.end(), [this](const QString &a, const QString &b) {
        return m_entries[a].name.localeAwareCompare(m_entries[b].name) < 0;
    });
    const QStringList keys = QStringList{phoneKey(), smsKey()} + others;
    entry(phoneKey());
    entry(smsKey());
    if (keys == m_keys) {
        if (!m_keys.isEmpty())
            Q_EMIT dataChanged(index(0), index(m_keys.size() - 1));
        return;
    }
    beginResetModel();
    m_keys = keys;
    endResetModel();
}

int AppList::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : m_keys.size();
}

QVariant AppList::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_keys.size())
        return {};
    const QString &key = m_keys.at(index.row());
    switch (role) {
    case KeyRole:
        return key;
    case NameRole:
        return m_entries.value(key).name;
    case IconRole:
        return m_entries.value(key).icon;
    case KindRole:
        return key == phoneKey() ? QStringLiteral("phone") : key == smsKey() ? QStringLiteral("sms") : QStringLiteral("app");
    case OwnRole:
        return m_privacy->own(key);
    case VisibilityRole:
        if (key == phoneKey())
            return m_privacy->visibility(CarPrivacy::PhoneApp, CarPrivacy::PhoneNotifyRc);
        if (key == smsKey())
            return m_privacy->visibility(CarPrivacy::SmsApp, CarPrivacy::SmsNotifyRc);
        return m_privacy->effective(key);
    }
    return {};
}

QHash<int, QByteArray> AppList::roleNames() const
{
    return {{KeyRole, "key"}, {NameRole, "name"}, {IconRole, "iconName"}, {KindRole, "kind"}, {OwnRole, "own"}, {VisibilityRole, "visibility"}};
}
