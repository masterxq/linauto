// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QMargins>
#include <QObject>
#include <QStringList>
#include <QVariantMap>

class QDBusServiceWatcher;

/// Client of org.linauto.Car1 (window management of the car compositor).
class Car : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString activeApp READ activeApp NOTIFY changed)
    Q_PROPERTY(QStringList apps READ apps NOTIFY changed)
    /// Back has an effect in the active application.
    Q_PROPERTY(bool backAvailable READ backAvailable NOTIFY changed)
    /// The map of a navigation application has drawn a picture.
    Q_PROPERTY(bool mapReady READ mapReady NOTIFY mapReadyChanged)
    /// Parts of the picture outside the output (logical pixels): left,
    /// top, right, bottom.
    Q_PROPERTY(QVariantMap pictureMargins READ marginsMap NOTIFY marginsChanged)

public:
    explicit Car(QObject *parent = nullptr);

    QString activeApp() const { return m_activeApp; }
    QStringList apps() const { return m_apps; }
    bool backAvailable() const { return m_backAvailable; }
    bool mapReady() const { return m_mapReady; }
    QMargins pictureMargins() const { return m_margins; }
    QVariantMap marginsMap() const
    {
        return {{QStringLiteral("left"), m_margins.left()},
                {QStringLiteral("top"), m_margins.top()},
                {QStringLiteral("right"), m_margins.right()},
                {QStringLiteral("bottom"), m_margins.bottom()}};
    }

    Q_INVOKABLE void showHome();
    Q_INVOKABLE void back();
    /// Shows the window of an already running application.
    Q_INVOKABLE bool activate(const QString &appId);

Q_SIGNALS:
    void changed();
    void marginsChanged();
    void mapReadyChanged();
    /// The car's home key while the user interface is shown.
    void homeRequested();
    /// A car key without a meaning in the compositor (Android key code).
    void key(uint code);

private Q_SLOTS:
    void onPropertiesChanged(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);
    void onHomeRequested();
    void onKey(uint code);

private:
    void readAll();
    void apply(const QVariantMap &p);

    QDBusServiceWatcher *m_watcher;
    QString m_activeApp;
    QStringList m_apps;
    bool m_backAvailable = false;
    bool m_mapReady = false;
    QMargins m_margins;
};
