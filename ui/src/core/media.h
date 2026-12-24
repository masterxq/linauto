// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QDBusContext>
#include <QHash>
#include <QObject>
#include <QStringList>
#include <QUrl>

class QTimer;

/// Media players on the session bus (MPRIS): what is playing and its
/// controls. Which player is meant, and starting the application that
/// played last, is decided by the session (org.linauto.Media1), which also
/// gets the media keys of the car. Without the session (simulator) the
/// player chosen in the car counts, otherwise the one that started last.
class Media : public QObject, protected QDBusContext
{
    Q_OBJECT
    Q_PROPERTY(bool hasPlayer READ hasPlayer NOTIFY changed)
    /// There is something to show and to play: a player, or what played
    /// last and can be started again.
    Q_PROPERTY(bool available READ available NOTIFY changed)
    /// The application that played last is being started.
    Q_PROPERTY(bool starting READ starting NOTIFY changed)
    /// Desktop entry of the shown player, or of what played last.
    Q_PROPERTY(QString app READ app NOTIFY changed)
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
    Q_PROPERTY(bool canSeek READ canSeek NOTIFY changed)
    /// Whether the player offers shuffle and repeat, and their state;
    /// repeat: 0 off, 1 all, 2 the track.
    Q_PROPERTY(bool canShuffle READ canShuffle NOTIFY changed)
    Q_PROPERTY(bool shuffle READ shuffle NOTIFY changed)
    Q_PROPERTY(bool canRepeat READ canRepeat NOTIFY changed)
    Q_PROPERTY(int repeat READ repeat NOTIFY changed)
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
    bool available() const { return hasPlayer() || !m_last.value(QStringLiteral("app")).toString().isEmpty(); }
    bool starting() const { return !m_starting.isEmpty(); }
    QString app() const;
    QString player() const { return m_current; }
    QString identity() const;
    QString title() const;
    QString artist() const;
    QString album() const;
    QUrl artUrl() const;
    bool playing() const;
    bool canNext() const;
    bool canPrevious() const;
    bool canSeek() const;
    bool canShuffle() const;
    bool shuffle() const;
    bool canRepeat() const;
    int repeat() const;
    double length() const;
    double position() const;
    QVariantList players() const;
    bool tracking() const { return m_tracking; }
    void setTracking(bool tracking);

    Q_INVOKABLE void playPause();
    /// Only that, whatever the player does now.
    void play();
    void pause();
    Q_INVOKABLE void next();
    Q_INVOKABLE void previous();
    Q_INVOKABLE void choose(const QString &service);
    /// The library of this application was chosen in the car.
    Q_INVOKABLE void select(const QString &appId);
    Q_INVOKABLE void seek(double seconds);
    Q_INVOKABLE void toggleShuffle();
    /// Off, all, the track, off.
    Q_INVOKABLE void nextRepeat();

Q_SIGNALS:
    void changed();
    void positionChanged();
    void trackingChanged();
    /// "Play" of the car without anything to play: the user chooses.
    void showRequested();
    /// An application did not get ready to play.
    void startFailed(const QString &appId, const QString &name);

private Q_SLOTS:
    void onSessionChanged(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);
    void onNameOwnerChanged(const QString &name, const QString &oldOwner, const QString &newOwner);
    void onPropertiesChanged(const QString &interface, const QVariantMap &changed, const QStringList &invalidated);

private:
    struct Player {
        QString owner;
        QString identity;
        QString app;
        QString status;
        QString loop;
        QVariantMap metadata;
        bool canNext = false;
        bool canPrevious = false;
        bool canSeek = false;
        bool hasShuffle = false;
        bool shuffle = false;
        double position = 0;
        qint64 playingSince = 0;
    };
    void addPlayer(const QString &service, const QString &owner);
    void removePlayer(const QString &service);
    void apply(const QString &service, const QVariantMap &props);
    void pick();
    void pollPosition();
    void call(const QString &method);
    void set(const QString &property, const QVariant &value);
    void readSession();
    void applySession(const QVariantMap &props);
    void toSession(const QString &method, const QVariantList &args = {});
    QVariant last(const char *key) const { return m_last.value(QLatin1String(key)); }
    /// The player runs but has not loaded yet what it played last.
    bool loading() const;
    const Player *cur() const;

    bool m_active = false;
    bool m_tracking = false;
    QHash<QString, Player> m_players;
    QString m_current;
    QString m_chosen;
    /// org.linauto.Media1 answers.
    bool m_session = false;
    QString m_sessionPlayer;
    QString m_starting;
    QVariantMap m_last;
    QTimer *m_poll;
};
