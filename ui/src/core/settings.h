// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <KSharedConfig>
#include <QObject>
#include <QStringList>
#include <QVariantList>

class QFileSystemWatcher;

/// Settings of the car user interface in $XDG_CONFIG_HOME/linauto/uirc,
/// shared by the car user interface and the settings module on the phone;
/// both follow changes of the file. What the car display may show is part
/// of the notification settings of Plasma (CarPrivacy).
class Settings : public QObject
{
    Q_OBJECT
    Q_PROPERTY(int theme READ theme WRITE setTheme NOTIFY changed)
    Q_PROPERTY(QString language READ language WRITE setLanguage NOTIFY changed)
    Q_PROPERTY(QStringList quickReplies READ quickReplies NOTIFY changed)
    /// The messenger the messages place of the car opens (Messengers): the
    /// id of an application, "sms", or empty while none was chosen.
    Q_PROPERTY(QString messenger READ messenger WRITE setMessenger NOTIFY changed)
    /// The music application of the car (MusicApps): the id of an
    /// application, or empty while none was chosen; and whether what played
    /// last plays on when the car connects. The session reads both.
    Q_PROPERTY(QString musicApp READ musicApp WRITE setMusicApp NOTIFY changed)
    Q_PROPERTY(bool resumeMusic READ resumeMusic WRITE setResumeMusic NOTIFY changed)
    /// The navigation application of the car (CarMap), or empty while none
    /// was chosen.
    Q_PROPERTY(QString navigationApp READ navigationApp WRITE setNavigationApp NOTIFY changed)
    /// Zoom buttons on the map, for displays that take one finger only.
    Q_PROPERTY(bool zoomButtons READ zoomButtons WRITE setZoomButtons NOTIFY changed)
    /// Locale for dates and times in the chosen language.
    Q_PROPERTY(QString localeName READ localeName NOTIFY changed)
    /// Whether messages are read aloud (Speak); only what the car display
    /// shows of a message is read.
    Q_PROPERTY(int readAloud READ readAloud NOTIFY changed)
    /// Voice commands and dictation in the car.
    Q_PROPERTY(bool voice READ voice WRITE setVoice NOTIFY changed)
    /// The ways to the car, read by the session service (group
    /// "Connection"): cars may be served over their own Wi-Fi,
    Q_PROPERTY(bool wireless READ wireless WRITE setWireless NOTIFY changed)
    /// a cable to the car then only charges (otherwise it takes over),
    Q_PROPERTY(bool preferWireless READ preferWireless WRITE setPreferWireless NOTIFY changed)
    /// Wi-Fi and Bluetooth that are off are switched on for the car and
    /// off again afterwards.
    Q_PROPERTY(bool switchWifiOn READ switchWifiOn WRITE setSwitchWifiOn NOTIFY changed)
    Q_PROPERTY(bool switchBluetoothOn READ switchBluetoothOn WRITE setSwitchBluetoothOn NOTIFY changed)
    /// Settings may only become stricter (the car user interface): looser
    /// ones are set on the phone.
    Q_PROPERTY(bool strictOnly READ strictOnly CONSTANT)

public:
    enum Speak { SpeakAuto = 0, SpeakAsk = 1, SpeakNever = 2 };
    Q_ENUM(Speak)
    enum Theme { ThemeAuto = 0, ThemeDay = 1, ThemeNight = 2 };
    Q_ENUM(Theme)

    explicit Settings(bool strictOnly, QObject *parent = nullptr);

    int theme() const;
    void setTheme(int theme);
    /// "" (language of the phone), or a language code.
    QString language() const;
    void setLanguage(const QString &language);
    QStringList quickReplies() const;
    QString messenger() const;
    void setMessenger(const QString &id);
    QString musicApp() const;
    void setMusicApp(const QString &id);
    QString navigationApp() const;
    void setNavigationApp(const QString &id);
    bool zoomButtons() const;
    void setZoomButtons(bool on);
    /// The account an application showed last in the car; empty: all of them
    /// or none chosen.
    QString account(const QString &appId) const;
    void setAccount(const QString &appId, const QString &account);
    bool resumeMusic() const;
    void setResumeMusic(bool on);
    bool voice() const;
    void setVoice(bool on);
    bool wireless() const;
    void setWireless(bool on);
    bool preferWireless() const;
    void setPreferWireless(bool on);
    bool switchWifiOn() const;
    void setSwitchWifiOn(bool on);
    bool switchBluetoothOn() const;
    void setSwitchBluetoothOn(bool on);
    /// Size of the car user interface on a car, in percent of the size
    /// the car asks for; `keys` as SessionState::carKeys, the car that
    /// knows the most specific of them counts. 100 unless set.
    Q_INVOKABLE int displaySize(const QStringList &keys) const;
    /// Stores the size for the car with these keys and its name. A car
    /// paired anew, or a second one of the same model, starts with the
    /// size of the car it shares a key with.
    Q_INVOKABLE void setDisplaySize(const QStringList &keys, const QString &carName, int percent);
    /// Cars a size is stored for: maps of "keys", "name", "size".
    Q_PROPERTY(QVariantList cars READ cars NOTIFY changed)
    QVariantList cars() const;
    static constexpr int MinDisplaySize = 60;
    static constexpr int MaxDisplaySize = 160;
    QString localeName() const;
    int readAloud() const;
    /// Whether `value` may be set for reading aloud.
    Q_INVOKABLE bool readAloudAllowed(int value) const;
    /// Sets reading aloud; false if not allowed.
    Q_INVOKABLE bool setReadAloud(int value);
    bool strictOnly() const { return m_strictOnly; }

Q_SIGNALS:
    void changed();

private:
    QString carGroup(const QStringList &keys) const;
    bool connection(const char *key, bool fallback) const;
    void setConnection(const char *key, bool fallback, bool on);
    void watch();
    void reload();

    bool m_strictOnly;
    KSharedConfigPtr m_config;
    QFileSystemWatcher *m_watcher;
};
