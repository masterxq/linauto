// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <KSharedConfig>
#include <QObject>
#include <QStringList>

class QFileSystemWatcher;

/// Settings of the car user interface in $XDG_CONFIG_HOME/linauto/uirc,
/// shared by the car user interface and the settings module on the phone;
/// both follow changes of the file.
///
/// Privacy: a default rule and optional rules per application (desktop
/// file id). "Show" decides what reaches the car display (content, sender
/// only, nothing), "speak" whether messages are read aloud (automatic, ask
/// first, never). An application without a rule of its own follows the
/// default.
class Settings : public QObject
{
    Q_OBJECT
    Q_PROPERTY(int theme READ theme WRITE setTheme NOTIFY changed)
    Q_PROPERTY(QString language READ language WRITE setLanguage NOTIFY changed)
    Q_PROPERTY(QStringList quickReplies READ quickReplies NOTIFY changed)
    /// Locale for dates and times in the chosen language.
    Q_PROPERTY(QString localeName READ localeName NOTIFY changed)
    /// Rules may only become stricter (the car user interface): looser
    /// rules are set on the phone.
    Q_PROPERTY(bool strictOnly READ strictOnly CONSTANT)
    /// Changes with every change of the settings (for bindings on rules).
    Q_PROPERTY(int revision READ revision NOTIFY changed)

public:
    enum Show { Content = 0, Sender = 1, Nothing = 2 };
    Q_ENUM(Show)
    enum Speak { SpeakAuto = 0, SpeakAsk = 1, SpeakNever = 2 };
    Q_ENUM(Speak)
    enum Theme { ThemeAuto = 0, ThemeDay = 1, ThemeNight = 2 };
    Q_ENUM(Theme)

    /// Desktop file ids of the built-in functions in the rule list.
    static const QString PhoneApp;
    static const QString SmsApp;

    explicit Settings(bool strictOnly, QObject *parent = nullptr);

    int theme() const;
    void setTheme(int theme);
    /// "" (language of the phone), or a language code.
    QString language() const;
    void setLanguage(const QString &language);
    QStringList quickReplies() const;
    QString localeName() const;
    bool strictOnly() const { return m_strictOnly; }
    int revision() const { return m_revision; }

    /// Effective rules for `app` ("" = default).
    Q_INVOKABLE int show(const QString &app) const;
    Q_INVOKABLE int speak(const QString &app) const;
    /// Own rule of `app`, -1 if it follows the default.
    Q_INVOKABLE int ownShow(const QString &app) const;
    Q_INVOKABLE int ownSpeak(const QString &app) const;
    /// Whether `value` (-1: follow the default) may be set for `axis`
    /// ("show" or "speak") of `app` ("" = default).
    Q_INVOKABLE bool allowed(const QString &app, const QString &axis, int value) const;
    /// Sets a rule; false if not allowed.
    Q_INVOKABLE bool setRule(const QString &app, const QString &axis, int value);
    /// Applications with a rule of their own.
    QStringList ruleApps() const;

    /// The effective show rule capped by what the notification itself
    /// asks for (lock screen visibility "private" = sender only,
    /// "secret" = nothing).
    static int capped(int show, const QString &lockScreenVisibility);

Q_SIGNALS:
    void changed();

private:
    void watch();
    void reload();
    int read(const QString &app, const QString &axis) const;
    int effective(const QString &app, const QString &axis) const;

    bool m_strictOnly;
    int m_revision = 0;
    KSharedConfigPtr m_config;
    QFileSystemWatcher *m_watcher;
};
