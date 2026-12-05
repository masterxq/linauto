// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <KConfigGroup>
#include <KSharedConfig>
#include <QObject>
#include <QStringList>

class QFileSystemWatcher;

/// What the car display may show, as set in the notification settings of
/// Plasma (plasmanotifyrc): CarVisibility in [Notifications] for all
/// applications and in [Applications][<desktop entry>] or
/// [Services][<notifyrc name>] per application, which can only be
/// stricter. The levels are those of the lock screen; the stricter of the
/// setting for all applications, the one of the application and the
/// x-kde-lock-screen-visibility hint of a notification applies.
///
/// A settings entry is named by its group path, "Applications/<desktop
/// entry>" or "Services/<notifyrc name>"; "" is the setting for all
/// applications.
class CarPrivacy : public QObject
{
    Q_OBJECT
    /// Visibility for all applications.
    Q_PROPERTY(int global READ global NOTIFY changed)
    /// Settings may only become stricter (the car user interface): looser
    /// ones are set on the phone.
    Q_PROPERTY(bool strictOnly READ strictOnly CONSTANT)
    /// Changes with every change of the settings (for bindings).
    Q_PROPERTY(int revision READ revision NOTIFY changed)

public:
    enum Visibility { Full = 1, Sender = 2, Application = 3, Hidden = 4 };
    Q_ENUM(Visibility)

    /// Desktop entries and notifyrc names of the built-in functions.
    static const QString PhoneApp;
    static const QString PhoneNotifyRc;
    static const QString SmsApp;
    static const QString SmsNotifyRc;

    explicit CarPrivacy(bool strictOnly, QObject *parent = nullptr);

    int global() const;
    bool strictOnly() const { return m_strictOnly; }
    int revision() const { return m_revision; }

    /// Own level of a settings entry, Full if it has none.
    Q_INVOKABLE int own(const QString &key) const;
    /// The stricter of the setting for all applications and the own level.
    Q_INVOKABLE int effective(const QString &key) const;
    /// Visibility of an application known by its desktop entry and its
    /// notifyrc name (either may be empty), without a hint.
    int visibility(const QString &desktopEntry, const QString &notifyRcName) const;
    /// The same, limited by the x-kde-lock-screen-visibility hint.
    int visibility(const QString &desktopEntry, const QString &notifyRcName, const QString &hint) const;

    /// Whether `value` may be set for `key`.
    Q_INVOKABLE bool allowed(const QString &key, int value) const;
    /// Sets a level; false if not allowed.
    Q_INVOKABLE bool set(const QString &key, int value);

    /// Settings entries with an own level.
    QStringList ownKeys() const;
    /// Applications Plasma has seen sending notifications.
    QStringList knownApplications() const;

    /// The settings entry of an application, as the notification settings
    /// list it: the notifyrc file if the application has one (as an
    /// application if the file names its desktop entry), else the desktop
    /// entry.
    static QString key(const QString &desktopEntry, const QString &notifyRcName);
    /// A desktop entry or notifyrc name that is a plain file name.
    static bool validName(const QString &name);
    /// Level of an x-kde-lock-screen-visibility hint; an unknown value hides.
    static int hintLevel(const QString &hint);

Q_SIGNALS:
    void changed();

private:
    void watch();
    void reload();
    KConfigGroup group(const QString &key) const;

    bool m_strictOnly;
    int m_revision = 0;
    KSharedConfigPtr m_config;
    QFileSystemWatcher *m_fileWatcher;
};
