// SPDX-License-Identifier: GPL-3.0-or-later
#include "vehicleaccess.h"

#include "applist.h"

#include <KDesktopFile>
#include <QDir>
#include <QFile>
#include <QFileSystemWatcher>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QStandardPaths>

#include <algorithm>

static QString directory()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + QStringLiteral("/linauto");
}

VehicleAccess::VehicleAccess(QObject *parent)
    : QObject(parent)
    , m_watcher(new QFileSystemWatcher(this))
{
    // An application may begin to read while the page is open. The file is
    // replaced by each change: the directory tells.
    QDir().mkpath(directory());
    connect(m_watcher, &QFileSystemWatcher::directoryChanged, this, &VehicleAccess::read);
    connect(m_watcher, &QFileSystemWatcher::fileChanged, this, &VehicleAccess::read);
    read();
}

void VehicleAccess::watch()
{
    m_watcher->addPath(directory());
    const QString file = directory() + QStringLiteral("/vehicle-access.toml");
    if (QFile::exists(file))
        m_watcher->addPath(file);
}

template<typename F>
void VehicleAccess::run(const QStringList &arguments, F done)
{
    auto *p = new QProcess(this);
    connect(p, &QProcess::finished, this, [this, p, done](int code, QProcess::ExitStatus status) {
        p->deleteLater();
        if (status == QProcess::NormalExit && code == 0)
            done(p->readAllStandardOutput());
        else
            fail(QString::fromUtf8(p->readAllStandardError()).trimmed());
    });
    connect(p, &QProcess::errorOccurred, this, [this, p](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart) {
            p->deleteLater();
            fail(p->errorString());
        }
    });
    p->start(QStringLiteral("linauto-session"), QStringList{QStringLiteral("--vehicle-access")} + arguments);
}

void VehicleAccess::fail(const QString &error)
{
    m_error = error.isEmpty() ? QStringLiteral("linauto-session") : error;
    Q_EMIT changed();
}

void VehicleAccess::read()
{
    watch();
    run({QStringLiteral("list")}, [this](const QByteArray &out) { show(out); });
}

void VehicleAccess::show(const QByteArray &list)
{
    const QJsonObject answer = QJsonDocument::fromJson(list).object();
    const bool allowed = answer.value(QLatin1String("allowed")).toBool();
    QVariantList apps;
    const QJsonArray entries = answer.value(QLatin1String("apps")).toArray();
    for (const QJsonValue &v : entries) {
        QVariantMap a = v.toObject().toVariantMap();
        const QString id = a.value(QStringLiteral("app")).toString();
        const QString path = QStandardPaths::locate(QStandardPaths::ApplicationsLocation, id + QStringLiteral(".desktop"));
        const QString name = path.isEmpty() ? QString() : KDesktopFile(path).readName();
        a.insert(QStringLiteral("name"), name.isEmpty() ? id : name);
        a.insert(QStringLiteral("icon"), AppList::appIcon(id));
        apps << a;
    }
    std::sort(apps.begin(), apps.end(), [](const QVariant &a, const QVariant &b) {
        const auto name = [](const QVariant &v) { return v.toMap().value(QStringLiteral("name")).toString(); };
        return name(a).localeAwareCompare(name(b)) < 0;
    });
    if (apps != m_apps || allowed != m_allowed || !m_error.isEmpty()) {
        m_apps = apps;
        m_allowed = allowed;
        m_error.clear();
        Q_EMIT changed();
    }
}

void VehicleAccess::set(const QString &app, bool allow)
{
    run({allow ? QStringLiteral("allow") : QStringLiteral("deny"), app}, [this](const QByteArray &) { read(); });
}

void VehicleAccess::setAll(bool allow)
{
    set(QStringLiteral("--all"), allow);
}
