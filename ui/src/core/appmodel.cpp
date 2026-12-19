// SPDX-License-Identifier: GPL-3.0-or-later
#include "appmodel.h"
#include "car.h"
#include "session.h"

#include <QDir>
#include <QFile>
#include <QLocale>
#include <QProcess>
#include <QStandardPaths>
#include <QTextStream>

AppModel::AppModel(Car *car, SessionState *session, QObject *parent)
    : QAbstractListModel(parent)
    , m_car(car)
    , m_session(session)
{
    m_all = scan();
    updateShown();
    connect(session, &SessionState::changed, this, &AppModel::updateShown);
}

// Minimal desktop entry reader: [Desktop Entry] keys Name, Icon,
// X-Linauto-Icon (preferred), Exec, X-Linauto-Categories ("messaging") and
// X-Linauto-Car ("projection"; "true" means the same). Exec field codes are
// dropped.
bool AppModel::readDesktopFile(const QString &path, App &app, bool requireCarKey)
{
    QFile f(path);
    if (!f.open(QIODevice::ReadOnly | QIODevice::Text))
        return false;
    QTextStream in(&f);
    bool inEntry = false;
    bool car = false;
    QString name, localName;
    const QString localKey = QStringLiteral("Name[%1]").arg(QLocale().name().section(QLatin1Char('_'), 0, 0));
    QString exec;
    QString icon, carIcon;
    while (!in.atEnd()) {
        const QString line = in.readLine().trimmed();
        if (line.startsWith(QLatin1Char('['))) {
            inEntry = line == QLatin1String("[Desktop Entry]");
            continue;
        }
        if (!inEntry)
            continue;
        const int eq = line.indexOf(QLatin1Char('='));
        if (eq < 0)
            continue;
        const QString key = line.left(eq).trimmed();
        const QString value = line.mid(eq + 1).trimmed();
        if (key == QLatin1String("Name"))
            name = value;
        else if (key == localKey)
            localName = value;
        else if (key == QLatin1String("Icon"))
            icon = value;
        else if (key == QLatin1String("X-Linauto-Icon"))
            carIcon = value;
        else if (key == QLatin1String("X-Linauto-Categories"))
            app.messaging = value.split(QLatin1Char(';'), Qt::SkipEmptyParts).contains(QLatin1String("messaging"));
        else if (key == QLatin1String("Exec"))
            exec = value;
        else if (key == QLatin1String("X-Linauto-Car"))
            car = value == QLatin1String("projection") || value == QLatin1String("true");
    }
    if (exec.isEmpty() || (requireCarKey && !car))
        return false;
    app.name = localName.isEmpty() ? name : localName;
    app.icon = carIcon.isEmpty() ? icon : carIcon;
    for (const QString &arg : QProcess::splitCommand(exec)) {
        if (arg.size() == 2 && arg.startsWith(QLatin1Char('%')))
            continue;
        app.exec << arg;
    }
    return !app.exec.isEmpty();
}

QList<AppModel::App> AppModel::scan()
{
    QList<App> all;
    const QString list = QStandardPaths::locate(QStandardPaths::GenericConfigLocation, QStringLiteral("linauto/apps"));
    QStringList ids;
    const bool explicitList = !list.isEmpty();
    if (explicitList) {
        QFile f(list);
        if (f.open(QIODevice::ReadOnly | QIODevice::Text)) {
            QTextStream in(&f);
            while (!in.atEnd()) {
                const QString l = in.readLine().trimmed();
                if (!l.isEmpty() && !l.startsWith(QLatin1Char('#')))
                    ids << l;
            }
        }
    } else {
        for (const QString &dir : QStandardPaths::standardLocations(QStandardPaths::ApplicationsLocation)) {
            for (const QString &e : QDir(dir).entryList({QStringLiteral("*.desktop")}, QDir::Files))
                if (!ids.contains(e))
                    ids << e;
        }
    }
    for (const QString &id : std::as_const(ids)) {
        const QString path = QStandardPaths::locate(QStandardPaths::ApplicationsLocation, id);
        App app;
        app.appId = QString(id).remove(QStringLiteral(".desktop"));
        if (!path.isEmpty() && readDesktopFile(path, app, !explicitList))
            all << app;
    }
    return all;
}

QVariantList AppModel::messagingOf(const QList<App> &apps)
{
    QVariantList out;
    for (const App &a : apps)
        if (a.messaging)
            out << QVariantMap{{QStringLiteral("id"), a.appId}, {QStringLiteral("name"), a.name}, {QStringLiteral("icon"), a.icon}};
    return out;
}

QVariantList AppModel::messaging() const
{
    return messagingOf(m_apps);
}

QVariantList AppModel::installedMessaging()
{
    return messagingOf(scan());
}

bool AppModel::launchApp(const QString &appId)
{
    for (int i = 0; i < m_apps.size(); ++i) {
        if (m_apps.at(i).appId == appId) {
            launch(i);
            return true;
        }
    }
    return false;
}

void AppModel::updateShown()
{
    const bool quiet = m_session->doNotDisturb();
    int shown = 0;
    for (const App &a : std::as_const(m_all))
        shown += !(quiet && a.messaging);
    if (shown == m_apps.size())
        return;
    beginResetModel();
    m_apps.clear();
    for (const App &a : std::as_const(m_all))
        if (!(quiet && a.messaging))
            m_apps << a;
    endResetModel();
    Q_EMIT countChanged();
}

int AppModel::rowCount(const QModelIndex &parent) const
{
    return parent.isValid() ? 0 : m_apps.size();
}

QVariant AppModel::data(const QModelIndex &index, int role) const
{
    if (!index.isValid() || index.row() >= m_apps.size())
        return {};
    const App &a = m_apps.at(index.row());
    switch (role) {
    case NameRole:
        return a.name;
    case IconRole:
        return a.icon;
    case AppIdRole:
        return a.appId;
    }
    return {};
}

QHash<int, QByteArray> AppModel::roleNames() const
{
    return {{NameRole, "name"}, {IconRole, "iconName"}, {AppIdRole, "appId"}};
}

void AppModel::launch(int row)
{
    if (row < 0 || row >= m_apps.size())
        return;
    const App &a = m_apps.at(row);
    if (m_car->activate(a.appId))
        return;
    QProcess::startDetached(a.exec.first(), a.exec.mid(1));
}
