// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QObject>
#include <QVariantList>

class QFileSystemWatcher;

/// The applications that read position and movement of the car, or did.
/// linauto-session keeps the list and decides; this hands on what the user
/// switches, which counts at once.
class VehicleAccess : public QObject
{
    Q_OBJECT
    /// Maps of "app" (id), "name", "icon" and "allowed", by name.
    Q_PROPERTY(QVariantList apps READ apps NOTIFY changed)
    /// The switch for all of them.
    Q_PROPERTY(bool allowed READ allowed NOTIFY changed)
    /// What went wrong, or empty.
    Q_PROPERTY(QString error READ error NOTIFY changed)

public:
    explicit VehicleAccess(QObject *parent = nullptr);

    QVariantList apps() const { return m_apps; }
    bool allowed() const { return m_allowed; }
    QString error() const { return m_error; }
    Q_INVOKABLE void set(const QString &app, bool allow);
    Q_INVOKABLE void setAll(bool allow);

Q_SIGNALS:
    void changed();

private:
    void read();
    void watch();
    void show(const QByteArray &list);
    void fail(const QString &error);
    /// Runs linauto-session --vehicle-access, then `done` with its output.
    template<typename F>
    void run(const QStringList &arguments, F done);

    QVariantList m_apps;
    bool m_allowed = true;
    QString m_error;
    QFileSystemWatcher *m_watcher;
};
