// SPDX-License-Identifier: GPL-3.0-or-later
// linauto-shell: user interface on the car display.

#include <QGuiApplication>
#include <QQmlApplicationEngine>
#include <QQmlContext>

#include "appmodel.h"
#include "car.h"
#include "sessionstate.h"

int main(int argc, char **argv)
{
    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("linauto-shell"));
    app.setDesktopFileName(QStringLiteral("org.linauto.shell"));

    SessionState session;
    Car car;
    AppModel apps(&car);

    QQmlApplicationEngine engine;
    engine.rootContext()->setContextProperty(QStringLiteral("session"), &session);
    engine.rootContext()->setContextProperty(QStringLiteral("car"), &car);
    engine.rootContext()->setContextProperty(QStringLiteral("apps"), &apps);
    engine.load(QUrl(QStringLiteral("qrc:/linauto/main.qml")));
    if (engine.rootObjects().isEmpty())
        return 1;
    return app.exec();
}
