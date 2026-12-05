// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QAbstractListModel>
#include <QHash>

class CarPrivacy;

/// Applications that can bring something into the car, with their entry in
/// the notification settings: the built-in phone and SMS functions,
/// applications with a car setting of their own, applications Plasma has
/// seen sending notifications and those seen by the car user interface.
class AppList : public QAbstractListModel
{
    Q_OBJECT

public:
    /// key: the settings entry (CarPrivacy), own: its own level, visibility:
    /// the level that applies.
    enum Roles { KeyRole = Qt::UserRole + 1, NameRole, IconRole, KindRole, OwnRole, VisibilityRole };

    explicit AppList(CarPrivacy *privacy, QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    /// Reads names again (language change).
    void retranslate();

    /// Adds an application seen in this session.
    void note(const QString &desktopEntry, const QString &notifyRcName);

    /// Icon of a desktop file id (falls back to a generic icon).
    static QString appIcon(const QString &appId);

private:
    void rebuild();

    struct Entry {
        QString name;
        QString icon;
    };
    const Entry &entry(const QString &key);
    static Entry readEntry(const QString &key);

    CarPrivacy *m_privacy;
    QStringList m_keys;
    /// Names and icons from desktop and notifyrc files, read once per entry.
    QHash<QString, Entry> m_entries;
    QStringList m_seen;
};
