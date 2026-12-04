// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDBusContext>
#include <QHash>
#include <QObject>
#include <QStringList>
#include <QUrl>

class QTimer;

/// Media players on the session bus (MPRIS): what is playing and its
/// controls. The current player is the one chosen in the car, otherwise the
/// one that started playing last.
class Media : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_PROPERTY(bool hasPlayer READ hasPlayer NOTIFY changed)
    Q_PROPERTY(QString player READ player NOTIFY changed)
    Q_PROPERTY(QString identity READ identity NOTIFY changed)
    Q_PROPERTY(QString title READ title NOTIFY changed)
    Q_PROPERTY(QString artist READ artist NOTIFY changed)
    Q_PROPERTY(QString album READ album NOTIFY changed)
    /// Cover as a local file; other URLs are not loaded.
    Q_PROPERTY(QUrl artUrl READ artUrl NOTIFY changed)
    Q_PROPERTY(bool playing READ playing NOTIFY changed)
    Q_PROPERTY(bool canNext READ canNext NOTIFY changed)
    Q_PROPERTY(bool canPrevious READ canPrevious NOTIFY changed)
    /// Seconds; length 0 if unknown.
    Q_PROPERTY(double length READ length NOTIFY changed)
    Q_PROPERTY(double position READ position NOTIFY positionChanged)
    /// Players for the source choice: maps with "service" and "identity".
    Q_PROPERTY(QVariantList players READ players NOTIFY changed)
    /// The position is polled only while true (a player view is shown).
    Q_PROPERTY(bool tracking READ tracking WRITE setTracking NOTIFY trackingChanged)

public:
    explicit Media(QObject *parent = nullptr);

    void setActive(bool active);
    bool hasPlayer() const { return !m_current.isEmpty(); }
    QString player() const { return m_current; }
    QString identity() const;
    QString title() const;
    QString artist() const;
    QString album() const;
    QUrl artUrl() const;
    bool playing() const;
    bool canNext() const;
    bool canPrevious() const;
    double length() const;
    double position() const;
    QVariantList players() const;
    bool tracking() const { return m_tracking; }
    void setTracking(bool tracking);

    Q_INVOKABLE void playPause();
    Q_INVOKABLE void next();
    Q_INVOKABLE void previous();
    Q_INVOKABLE void choose(const QString &service);

Q_SIGNALS:
    void changed();
    void positionChanged();
    void trackingChanged();

private Q_SLOTS:
    void onNameOwnerChanged(const QString &name, const QString &oldOwner, const QString &newOwner);
    void onPropertiesChanged(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);

private:
    struct Player {
        QString owner;
        QString identity;
        QString status;
        QVariantMap metadata;
        bool canNext = false;
        bool canPrevious = false;
        double position = 0;
        qint64 playingSince = 0;
    };
    void addPlayer(const QString &service, const QString &owner);
    void removePlayer(const QString &service);
    void apply(const QString &service, const QVariantMap &props);
    void pick();
    void pollPosition();
    void call(const QString &method);
    const Player *cur() const;

    bool m_active = false;
    bool m_tracking = false;
    QHash<QString, Player> m_players;
    QString m_current;
    QString m_chosen;
    QTimer *m_poll;
};
