// SPDX-License-Identifier: GPL-3.0-or-later
#include "musicapps.h"
#include "applist.h"
#include "carapps.h"
#include "media.h"
#include "settings.h"

static QVariantMap item(const QString &id, const QString &kind, const QString &name, const QString &icon)
{
    return {{QStringLiteral("id"), id}, {QStringLiteral("kind"), kind}, {QStringLiteral("name"), name}, {QStringLiteral("icon"), icon}};
}

MusicApps::MusicApps(CarApps *carApps, Media *media, Settings *settings, QObject *parent)
    : QObject(parent)
    , m_carApps(carApps)
    , m_media(media)
    , m_settings(settings)
{
    connect(carApps, &CarApps::countChanged, this, &MusicApps::rebuild);
    connect(media, &Media::changed, this, &MusicApps::rebuild);
    connect(settings, &Settings::changed, this, &MusicApps::rebuild);
    rebuild();
}

void MusicApps::rebuild()
{
    QVariantList libraries;
    QStringList ids;
    for (const CarAppInfo &info : m_carApps->media()) {
        libraries << item(info.id, QStringLiteral("library"), info.name, info.icon);
        ids << info.id;
    }
    QVariantList list = libraries;
    for (const QVariant &v : m_media->players()) {
        const QVariantMap p = v.toMap();
        const QString app = p.value(QStringLiteral("app")).toString();
        if (ids.contains(app))
            continue;
        const QString icon = app.isEmpty() ? QString() : AppList::appIcon(app);
        list << item(p.value(QStringLiteral("service")).toString(), QStringLiteral("player"), p.value(QStringLiteral("identity")).toString(),
                     icon.isEmpty() ? QStringLiteral("view-media-track") : icon);
    }
    QString standard = m_settings->musicApp();
    if (!ids.contains(standard))
        standard = ids.size() == 1 ? ids.first() : QString();
    if (libraries == m_libraries && list == m_list && standard == m_standard)
        return;
    m_libraries = libraries;
    m_list = list;
    m_standard = standard;
    Q_EMIT changed();
}

void MusicApps::choose(const QString &id)
{
    if (has(id))
        m_settings->setMusicApp(id);
}

bool MusicApps::has(const QString &id) const
{
    for (const QVariant &e : m_libraries)
        if (e.toMap().value(QStringLiteral("id")).toString() == id)
            return true;
    return false;
}

QVariantList MusicApps::installed()
{
    QVariantList list;
    for (const CarAppInfo &info : CarAppInfo::scan())
        if (info.compatible && info.media())
            list << item(info.id, QStringLiteral("library"), info.name, info.icon);
    return list;
}
