// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QVariantList>

class CarApps;
class Media;
class Settings;

/// The music of the car: every application of the category "media" with
/// templates, whose library the media section shows, and the players that
/// run without one (a browser). One application is the standard, which the
/// media section opens: the one the user chose (Settings::musicApp), or the
/// only one. It never changes by itself.
class MusicApps : public QObject
{
    Q_OBJECT
    /// The applications with a library: id, kind "library", name, icon.
    Q_PROPERTY(QVariantList libraries READ libraries NOTIFY changed)
    /// The libraries, then the players without one: id (the bus name),
    /// kind "player", name, icon.
    Q_PROPERTY(QVariantList list READ list NOTIFY changed)
    /// Id of the standard application; empty if the user has to choose
    /// first, or there is none.
    Q_PROPERTY(QString standard READ standard NOTIFY changed)

public:
    MusicApps(CarApps *carApps, Media *media, Settings *settings, QObject *parent = nullptr);

    QVariantList libraries() const { return m_libraries; }
    QVariantList list() const { return m_list; }
    QString standard() const { return m_standard; }

    /// Makes id the standard application.
    Q_INVOKABLE void choose(const QString &id);
    /// Whether id is an application with a library.
    Q_INVOKABLE bool has(const QString &id) const;

    /// The music applications installed on the phone, for the settings:
    /// id, name, icon. Does not need a car.
    static QVariantList installed();

Q_SIGNALS:
    void changed();

private:
    void rebuild();

    CarApps *m_carApps;
    Media *m_media;
    Settings *m_settings;
    QVariantList m_libraries;
    QVariantList m_list;
    QString m_standard;
};
