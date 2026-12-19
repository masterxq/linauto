// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QAbstractListModel>

class Car;
class SessionState;

/// Applications whose window is projected into the car (fallback for
/// applications without templates). The list comes from
/// $XDG_CONFIG_HOME/linauto/apps (one desktop file id per line); without
/// that file, every desktop file with X-Linauto-Car=projection is listed.
/// Applications of the category "messaging" (X-Linauto-Categories) are left
/// out while "do not disturb" is on.
class AppModel : public QAbstractListModel
{
    Q_OBJECT
    Q_PROPERTY(int count READ count NOTIFY countChanged)

public:
    enum Roles { NameRole = Qt::UserRole + 1, IconRole, AppIdRole };

    AppModel(Car *car, SessionState *session, QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    int count() const { return m_apps.size(); }
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    /// Shows the application, starting it if it has no window yet.
    Q_INVOKABLE void launch(int row);
    /// The same for the application with this id; false if it is not listed.
    Q_INVOKABLE bool launchApp(const QString &appId);
    /// The listed applications of the category "messaging": id, name, icon.
    QVariantList messaging() const;
    /// All of them, whatever "do not disturb" says (for the settings).
    static QVariantList installedMessaging();

Q_SIGNALS:
    void countChanged();

private:
    struct App {
        QString appId;
        QString name;
        QString icon;
        QStringList exec;
        bool messaging = false;
    };
    static bool readDesktopFile(const QString &path, App &app, bool requireCarKey);
    static QList<App> scan();
    static QVariantList messagingOf(const QList<App> &apps);
    void updateShown();

    Car *m_car;
    SessionState *m_session;
    QList<App> m_all;
    /// The rows: m_all without the applications hidden now.
    QList<App> m_apps;
};
