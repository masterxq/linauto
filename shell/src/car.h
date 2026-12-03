// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QStringList>
#include <QVariantMap>

/// Client of org.linauto.Car1 (window management of the car compositor).
class Car : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString activeApp READ activeApp NOTIFY changed)
    Q_PROPERTY(QStringList apps READ apps NOTIFY changed)
    /// Back has an effect in the active application.
    Q_PROPERTY(bool backAvailable READ backAvailable NOTIFY changed)

public:
    explicit Car(QObject *parent = nullptr);

    QString activeApp() const { return m_activeApp; }
    QStringList apps() const { return m_apps; }
    bool backAvailable() const { return m_backAvailable; }

    Q_INVOKABLE void showHome();
    Q_INVOKABLE void back();
    /// Shows the window of an already running application.
    Q_INVOKABLE bool activate(const QString &appId);

Q_SIGNALS:
    void changed();

private Q_SLOTS:
    void onPropertiesChanged(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);

private:
    QString m_activeApp;
    QStringList m_apps;
    bool m_backAvailable = false;
};
