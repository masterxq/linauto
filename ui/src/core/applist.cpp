// SPDX-License-Identifier: GPL-3.0-or-later
#include "applist.h"
#include "settings.h"

#include <KConfigGroup>
#include <KDesktopFile>
#include <KLocalizedString>
#include <KSharedConfig>
#include <QStandardPaths>

AppList::AppList(Settings *settings, QObject *parent)
    : QAbstractListModel(parent)
    , m_settings(settings)
{
    connect(settings, &Settings::changed, this, &AppList::rebuild);
    rebuild();
}

static QString desktopPath(const QString &appId)
{
    return QStandardPaths::locate(QStandardPaths::ApplicationsLocation, appId + QStringLiteral(".desktop"));
}

QString AppList::appName(const QString &appId)
{
    if (appId == Settings::PhoneApp)
        return i18nc("@label privacy rule of the built-in function", "Phone calls");
    if (appId == Settings::SmsApp)
        return i18nc("@label privacy rule of the built-in function", "SMS");
    const QString path = desktopPath(appId);
    if (path.isEmpty())
        return appId;
    const QString name = KDesktopFile(path).readName();
    return name.isEmpty() ? appId : name;
}

QString AppList::appIcon(const QString &appId)
{
    if (appId == Settings::PhoneApp)
        return QStringLiteral("call-start");
    if (appId == Settings::SmsApp)
        return QStringLiteral("mail-message");
    const QString path = desktopPath(appId);
    return path.isEmpty() ? QStringLiteral("application-x-executable") : KDesktopFile(path).readIcon();
}

void AppList::note(const QString &appId)
{
    if (appId.isEmpty() || m_seen.contains(appId))
        return;
    m_seen << appId;
    if (!m_apps.contains(appId))
        rebuild();
}

void AppList::rebuild()
{
    QStringList others = m_settings->ruleApps();
    // Plasma notes every application that sent a notification.
    const auto notify = KSharedConfig::openConfig(QStringLiteral("plasmanotifyrc"), KConfig::NoGlobals);
    notify->reparseConfiguration();
    for (const QString &app : notify->group(QStringLiteral("Applications")).groupList())
        others << app;
    others << m_seen;
    others.removeAll(Settings::PhoneApp);
    others.removeAll(Settings::SmsApp);
    others.removeAll(QString());
    others.removeDuplicates();
    // Only applications that still exist, or have a rule.
    const QStringList rules = m_settings->ruleApps();
    others.erase(std::remove_if(others.begin(), others.end(),
                                [&](const QString &a) { return !rules.contains(a) && desktopPath(a).isEmpty(); }),
                 others.end());
    std::sort(others.begin(), others.end(), [](const QString &a, const QString &b) {
        return appName(a).localeAwareCompare(appName(b)) < 0;
    });
    const QStringList apps = QStringList{Settings::PhoneApp, Settings::SmsApp} + others;
    if (apps == m_apps) {
        if (!m_apps.isEmpty())
            Q_EMIT dataChanged(index(0), index(m_apps.size() - 1));
        return;
    }
    beginResetModel();
    m_apps = apps;
    endResetModel();
}

int AppList::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : m_apps.size();
}

QVariant AppList::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_apps.size())
        return {};
    const QString &app = m_apps.at(index.row());
    switch (role) {
    case AppIdRole:
        return app;
    case NameRole:
        return appName(app);
    case IconRole:
        return appIcon(app);
    case KindRole:
        return app == Settings::PhoneApp ? QStringLiteral("phone") : app == Settings::SmsApp ? QStringLiteral("sms") : QStringLiteral("app");
    case OwnShowRole:
        return m_settings->ownShow(app);
    case OwnSpeakRole:
        return m_settings->ownSpeak(app);
    case ShowRole:
        return m_settings->show(app);
    case SpeakRole:
        return m_settings->speak(app);
    }
    return {};
}

QHash<int, QByteArray> AppList::roleNames() const
{
    return {{AppIdRole, "appId"},     {NameRole, "name"},         {IconRole, "iconName"}, {KindRole, "kind"},
            {OwnShowRole, "ownShow"}, {OwnSpeakRole, "ownSpeak"}, {ShowRole, "show"},     {SpeakRole, "speak"}};
}
