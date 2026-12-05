// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <QAbstractListModel>

class Car;

/// Applications whose window is projected into the car (fallback for
/// applications without templates). The list comes from
/// $XDG_CONFIG_HOME/linauto/apps (one desktop file id per line); without
/// that file, every desktop file with X-Linauto-Car=projection is listed.
class AppModel : public QAbstractListModel
{
    Q_OBJECT
    Q_PROPERTY(int count READ count CONSTANT)

public:
    enum Roles { NameRole = Qt::UserRole + 1, IconRole, AppIdRole };

    AppModel(Car *car, QObject *parent = nullptr);

    int rowCount(const QModelIndex &parent = {}) const override;
    int count() const { return m_apps.size(); }
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;

    /// Shows the application, starting it if it has no window yet.
    Q_INVOKABLE void launch(int row);

private:
    struct App {
        QString appId;
        QString name;
        QString icon;
        QStringList exec;
    };
    static bool readDesktopFile(const QString &path, App &app, bool requireCarKey);
    void load();

    Car *m_car;
    QList<App> m_apps;
};
