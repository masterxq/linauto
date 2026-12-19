// SPDX-License-Identifier: GPL-3.0-or-later
#include "messengers.h"
#include "appmodel.h"
#include "carapps.h"
#include "host.h"
#include "privacy.h"
#include "session.h"
#include "settings.h"

#include <KLocalizedString>

const QString Messengers::Sms = QStringLiteral("sms");

static QVariantMap item(const QString &id, const QString &kind, const QString &name, const QString &icon)
{
    return {{QStringLiteral("id"), id}, {QStringLiteral("kind"), kind}, {QStringLiteral("name"), name}, {QStringLiteral("icon"), icon}};
}

static QVariantMap smsItem()
{
    return item(Messengers::Sms, QStringLiteral("sms"), i18nc("@title messenger", "SMS"), QStringLiteral("mail-message"));
}

static void sortByName(QVariantList &list)
{
    std::stable_sort(list.begin(), list.end(), [](const QVariant &a, const QVariant &b) {
        return a.toMap().value(QStringLiteral("name")).toString().localeAwareCompare(b.toMap().value(QStringLiteral("name")).toString()) < 0;
    });
}

Messengers::Messengers(Host *host, SessionState *session, CarApps *carApps, AppModel *apps, Settings *settings, QObject *parent)
    : QObject(parent)
    , m_host(host)
    , m_session(session)
    , m_carApps(carApps)
    , m_apps(apps)
    , m_settings(settings)
{
    connect(host, &Host::listsChanged, this, &Messengers::rebuild);
    connect(host, &Host::activeChanged, this, &Messengers::rebuild);
    connect(session, &SessionState::changed, this, &Messengers::rebuild);
    connect(carApps, &CarApps::countChanged, this, &Messengers::rebuild);
    if (apps)
        connect(apps, &AppModel::countChanged, this, &Messengers::rebuild);
    connect(settings, &Settings::changed, this, &Messengers::rebuild);
    rebuild();
}

void Messengers::rebuild()
{
    QVariantList list;
    int unread = 0;
    if (!m_session->doNotDisturb()) {
        // Built in, unless the SMS application shows itself in the car.
        if (m_host->smsApp().isEmpty()) {
            QVariantMap sms = smsItem();
            sms.insert(QStringLiteral("unread"), m_host->smsUnread());
            list << sms;
        }
        // Notifications of an application count as its unread messages.
        QHash<QString, int> open;
        for (const QVariant &n : m_host->notifications())
            ++open[n.toMap().value(QStringLiteral("app")).toString()];
        for (const CarAppInfo &info : m_carApps->messaging()) {
            QVariantMap e = item(info.id, QStringLiteral("template"), info.name, info.icon);
            e.insert(QStringLiteral("unread"), open.value(info.id));
            list << e;
        }
        if (m_apps) {
            for (const QVariant &a : m_apps->messaging()) {
                QVariantMap e = a.toMap();
                // An application with templates is not offered a second
                // time as a projected window.
                if (m_carApps->has(e.value(QStringLiteral("id")).toString()))
                    continue;
                e.insert(QStringLiteral("kind"), QStringLiteral("projection"));
                e.insert(QStringLiteral("unread"), open.value(e.value(QStringLiteral("id")).toString()));
                list << e;
            }
        }
        sortByName(list);
        for (const QVariant &e : std::as_const(list))
            unread += e.toMap().value(QStringLiteral("unread")).toInt();
    }
    QString standard;
    const QString chosen = m_settings->messenger();
    for (const QVariant &e : std::as_const(list))
        if (e.toMap().value(QStringLiteral("id")).toString() == chosen)
            standard = chosen;
    if (standard.isEmpty() && list.size() == 1)
        standard = list.first().toMap().value(QStringLiteral("id")).toString();
    if (list == m_list && standard == m_standard && unread == m_unread)
        return;
    m_list = list;
    m_standard = standard;
    m_unread = unread;
    Q_EMIT changed();
}

void Messengers::choose(const QString &id)
{
    if (has(id))
        m_settings->setMessenger(id);
}

bool Messengers::has(const QString &id) const
{
    return !entry(id).isEmpty();
}

QVariantMap Messengers::entry(const QString &id) const
{
    for (const QVariant &e : m_list)
        if (e.toMap().value(QStringLiteral("id")).toString() == id)
            return e.toMap();
    return {};
}

QVariantList Messengers::installed()
{
    QVariantList list;
    QStringList seen;
    bool smsBuiltIn = true;
    for (const CarAppInfo &info : CarAppInfo::scan()) {
        if (!info.compatible)
            continue;
        // The SMS application with screens of its own replaces the
        // built-in SMS section.
        if (info.id == CarPrivacy::SmsApp)
            smsBuiltIn = false;
        if (!info.messaging())
            continue;
        seen << info.id;
        list << item(info.id, QStringLiteral("template"), info.name, info.icon);
    }
    for (const QVariant &a : AppModel::installedMessaging()) {
        QVariantMap e = a.toMap();
        if (seen.contains(e.value(QStringLiteral("id")).toString()))
            continue;
        e.insert(QStringLiteral("kind"), QStringLiteral("projection"));
        list << e;
    }
    if (smsBuiltIn)
        list << smsItem();
    sortByName(list);
    return list;
}
