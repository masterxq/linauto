// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QAbstractListModel>
#include <QHash>

class Settings;

/// Applications that can bring something into the car, for the privacy
/// rules: the built-in phone and SMS functions, applications with a rule,
/// applications Plasma has seen sending notifications and those seen by
/// the car user interface.
class AppList : public QAbstractListModel
{
    Q_OBJECT

public:
    enum Roles { AppIdRole = Qt::UserRole + 1, NameRole, IconRole, KindRole, OwnShowRole, OwnSpeakRole, ShowRole, SpeakRole };

    explicit AppList(Settings *settings, QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    /// Reads names again (language change).
    void retranslate();

    /// Adds an application seen in this session.
    void note(const QString &appId);

    /// Name and icon of a desktop file id (falls back to the id).
    static QString appName(const QString &appId);
    static QString appIcon(const QString &appId);

private:
    void rebuild();

    struct Entry {
        QString name;
        QString icon;
    };
    const Entry &entry(const QString &appId);

    Settings *m_settings;
    QStringList m_apps;
    /// Names and icons from the desktop files, read once per application.
    QHash<QString, Entry> m_entries;
    QStringList m_seen;
};
