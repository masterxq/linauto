// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QByteArray>
#include <QElapsedTimer>
#include <QObject>
#include <QRect>
#include <QSize>
#include <QTimer>
#include <QVariantMap>
#include <functional>

class Car;
class CarApps;
class Settings;
class QDBusServiceWatcher;
class QSocketNotifier;

/// The navigation of the car: the application of the category "navigation"
/// whose map lies below the user interface, and what the guiding application
/// says about the way ahead.
///
/// The map is a window of the application on a connection to the car
/// compositor that is made here and handed over (CarApp1.MapSurface). When
/// the map is gone, because its program ended, a new connection follows; the
/// call starts the application again if needed. What was said last about the
/// way ahead stays until the session says otherwise.
class CarMap : public QObject
{
    Q_OBJECT
    /// Id of the navigation application; empty: there is none.
    Q_PROPERTY(QString app READ app NOTIFY changed)
    /// It has drawn its map.
    Q_PROPERTY(bool ready READ ready NOTIFY changed)
    /// Somebody guides, and what was said last (docs/navigation-apps/guidance.md).
    Q_PROPERTY(bool guided READ guided NOTIFY guidanceChanged)
    Q_PROPERTY(QVariantMap guidance READ guidance NOTIFY guidanceChanged)

public:
    CarMap(Car *car, CarApps *apps, Settings *settings, QObject *parent = nullptr);
    ~CarMap() override;

    QString app() const { return m_app; }
    bool ready() const;
    bool guided() const { return !m_guide.isEmpty(); }
    QVariantMap guidance() const { return m_guidance; }

    /// Where the map is to be seen (none: hidden) and the free part of it,
    /// both in logical pixels of the display; small: a tile of the start
    /// page; covered: what lies on the free part all the same, x, y, width
    /// and height of each in one list.
    void place(const QRect &seen, const QRect &free, bool small, const QVariantList &covered = {});

    /// Closer (positive) or farther, in steps of a zoom button.
    Q_INVOKABLE void zoom(int steps);

    /// Distance, duration and arrival as a driver reads them.
    Q_INVOKABLE static QString distanceText(double meters, bool imperial = false);
    Q_INVOKABLE static QString durationText(double seconds);
    Q_INVOKABLE static QString arrivalText(double seconds);

Q_SIGNALS:
    void changed();
    void guidanceChanged();

private:
    void chooseApp();
    void show();
    void connectMap();
    void later(int ms);
    void sendView();
    QVariantMap view() const;
    void follow();
    void read();
    void unfollow();

    Car *m_car;
    CarApps *m_apps;
    Settings *m_settings;
    QString m_app;
    QRect m_seen;
    QRect m_free;
    bool m_small = false;
    QVariantList m_covered;
    bool m_shown = false;
    bool m_connecting = false;
    /// The map that is ready came with a connection made here.
    bool m_ours = false;
    int m_tries = 0;
    QElapsedTimer m_since;
    QTimer m_retry;
    QTimer m_viewTimer;
    QVariantMap m_sentView;

    QDBusServiceWatcher *m_session;
    int m_socket = -1;
    QSocketNotifier *m_notifier = nullptr;
    QByteArray m_buffer;
    QString m_guide;
    QVariantMap m_guidance;
};
