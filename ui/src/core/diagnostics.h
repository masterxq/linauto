// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QElapsedTimer>
#include <QObject>
#include <QTimer>
#include <QVariantList>
#include <QVariantMap>

class SessionState;

/// Technical details of the way of the picture, the connection and the car,
/// asked from the compositor and the session every few seconds while the
/// page that shows them is open.
class Diagnostics : public QObject
{
    Q_OBJECT
    Q_PROPERTY(bool active READ active WRITE setActive NOTIFY activeChanged)
    /// The way of the picture: maps of name, value, detail and slow (a step
    /// that does not run on the hardware made for it).
    Q_PROPERTY(QVariantList steps READ steps NOTIFY changed)
    /// Maps of name, icon and lines ([label, value, bad]).
    Q_PROPERTY(QVariantList groups READ groups NOTIFY changed)

public:
    explicit Diagnostics(SessionState *session, QObject *parent = nullptr);

    bool active() const { return m_timer.isActive(); }
    void setActive(bool active);
    QVariantList steps() const { return m_steps; }
    QVariantList groups() const { return m_groups; }

    /// Takes the answers of the compositor and the session; elapsed: ms
    /// since the ones before.
    void apply(const QVariantMap &picture, const QVariantMap &connection, qint64 elapsed);

Q_SIGNALS:
    void activeChanged();
    void changed();

private:
    void ask();
    void answered();

    SessionState *m_session;
    QTimer m_timer;
    QElapsedTimer m_since;
    int m_open = 0;
    QVariantMap m_picture;
    QVariantMap m_connection;
    // Counters of the last answer, -1 before the first one.
    qint64 m_sent = -1;
    qint64 m_pictures = -1;
    QVariantList m_steps;
    QVariantList m_groups;
};
