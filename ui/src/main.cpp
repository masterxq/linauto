// SPDX-License-Identifier: GPL-3.0-or-later
// linauto-ui: user interface on the car display.

#include "applist.h"
#include "appmodel.h"
#include "callhistory.h"
#include "car.h"
#include "contacts.h"
#include "host.h"
#include "media.h"
#include "notifications.h"
#include "session.h"
#include "privacy.h"
#include "settings.h"
#include "sms.h"
#include "telephony.h"

#include <KLocalizedQmlContext>
#include <KLocalizedString>
#include <LayerShellQt/Window>
#include <QCommandLineParser>
#include <QDBusConnection>
#include <QGuiApplication>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickImageProvider>
#include <QQuickWindow>
#include <QStandardPaths>
#include <QSurfaceFormat>
#include <QTimer>
#include <QUrl>

/// Contact photos for QML: image://contact/<percent-encoded id>.
class ContactImages : public QQuickImageProvider
{
public:
    explicit ContactImages(Host *host)
        : QQuickImageProvider(QQuickImageProvider::Image)
        , m_host(host)
    {
    }

    QImage requestImage(const QString &id, QSize *size, const QSize &requested) override
    {
        QImage image = m_host->photo(QUrl::fromPercentEncoding(id.toUtf8()));
        if (!image.isNull() && requested.isValid())
            image = image.scaled(requested, Qt::KeepAspectRatioByExpanding, Qt::SmoothTransformation);
        if (size)
            *size = image.size();
        return image;
    }

private:
    Host *m_host;
};

/// org.linauto.Host1: the user interface on the session bus (diagnostics:
/// screenshots and switching sections).
class HostInterface : public QObject
{
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.linauto.Host1")

public:
    using QObject::QObject;
    QQuickWindow *window = nullptr;

public Q_SLOTS:
    /// Saves the picture of the user interface as PNG.
    Q_SCRIPTABLE bool Screenshot(const QString &path)
    {
        return window && window->grabWindow().save(path, "PNG");
    }
    /// Shows a section: home, phone, messages, media, apps, settings.
    Q_SCRIPTABLE void ShowSection(const QString &name)
    {
        Q_EMIT showSectionRequested(name);
    }

Q_SIGNALS:
    void showSectionRequested(const QString &name);
};

static void applyLanguage(const QString &language)
{
    if (language.isEmpty()) {
        KLocalizedString::clearLanguages();
        QLocale::setDefault(QLocale::system());
    } else {
        KLocalizedString::setLanguages({language});
        QLocale::setDefault(QLocale(language == QLatin1String("de") ? QStringLiteral("de_DE") : QStringLiteral("en_GB")));
    }
}

int main(int argc, char **argv)
{
    // 8 bits per colour without alpha: the buffers are XRGB8888, which the
    // car compositor passes to the encoder without composition (EGL may
    // otherwise pick RGB565).
    QSurfaceFormat format = QSurfaceFormat::defaultFormat();
    format.setRedBufferSize(8);
    format.setGreenBufferSize(8);
    format.setBlueBufferSize(8);
    format.setAlphaBufferSize(0);
    QSurfaceFormat::setDefaultFormat(format);

    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("linauto-ui"));
    app.setDesktopFileName(QStringLiteral("org.linauto.ui"));
    KLocalizedString::setApplicationDomain("linauto");
    // Started by the car compositor, possibly without a platform theme.
    if (QIcon::themeName().isEmpty() || QIcon::themeName() == QLatin1String("hicolor")) {
        QStringList paths = QIcon::themeSearchPaths();
        for (const QString &dir : QStandardPaths::locateAll(QStandardPaths::GenericDataLocation, QStringLiteral("icons"), QStandardPaths::LocateDirectory))
            if (!paths.contains(dir))
                paths << dir;
        QIcon::setThemeSearchPaths(paths);
        QIcon::setThemeName(QStringLiteral("breeze"));
    }

    QCommandLineParser parser;
    parser.addHelpOption();
    QCommandLineOption windowOpt(QStringLiteral("window"), QStringLiteral("Plain window of WIDTHxHEIGHT instead of a layer surface"), QStringLiteral("size"));
    QCommandLineOption simulateOpt(QStringLiteral("simulate"), QStringLiteral("Data sources active without a car (simulator)"));
    QCommandLineOption sectionOpt(QStringLiteral("section"), QStringLiteral("Section shown at start"), QStringLiteral("name"));
    QCommandLineOption screenshotOpt(QStringLiteral("screenshot"), QStringLiteral("Save a screenshot after --delay ms and quit"), QStringLiteral("file"));
    QCommandLineOption delayOpt(QStringLiteral("delay"), QStringLiteral("Delay for --screenshot"), QStringLiteral("ms"), QStringLiteral("1500"));
    QCommandLineOption nightOpt(QStringLiteral("night"), QStringLiteral("Night mode of the car (simulator)"));
    parser.addOptions({windowOpt, simulateOpt, sectionOpt, screenshotOpt, delayOpt, nightOpt});
    parser.process(app);
    const bool layerShell = !parser.isSet(windowOpt);

    Settings settings(true);
    CarPrivacy privacy(true);
    applyLanguage(settings.language());

    SessionState session;
    Car car;
    AppModel apps(&car);
    AppList appList(&privacy);
    // Contacts: KPeople; a directory of vCard files for the simulator.
    const QString contactDir = qEnvironmentVariable("LINAUTO_UI_CONTACTS_DIR");
    ContactSource *contacts = contactDir.isEmpty() ? static_cast<ContactSource *>(new KPeopleContacts(&app))
                                                   : static_cast<ContactSource *>(new VCardDirContacts(contactDir, &app));
    SpacebarSms sms;
    DialerCallHistory history;
    Telephony telephony;
    Media media;
    Notifications notifications;
    Host host(&privacy, &session, contacts, &sms, &history, &telephony, &media, &notifications, &appList);
    if (parser.isSet(simulateOpt)) {
        session.simulate({{QStringLiteral("Connected"), true}, {QStringLiteral("NightMode"), parser.isSet(nightOpt)}});
        host.setForcedActive(true);
    }

    HostInterface hostInterface;
    auto bus = QDBusConnection::sessionBus();
    bus.registerObject(QStringLiteral("/org/linauto/Host"), &hostInterface, QDBusConnection::ExportScriptableSlots);
    bus.registerService(QStringLiteral("org.linauto.Host"));

    QQmlApplicationEngine engine;
    KLocalization::setupLocalizedContext(&engine);
    engine.addImageProvider(QStringLiteral("contact"), new ContactImages(&host));
    auto *ctx = engine.rootContext();
    ctx->setContextProperty(QStringLiteral("layerShell"), layerShell);
    ctx->setContextProperty(QStringLiteral("session"), &session);
    ctx->setContextProperty(QStringLiteral("car"), &car);
    ctx->setContextProperty(QStringLiteral("apps"), &apps);
    ctx->setContextProperty(QStringLiteral("appList"), &appList);
    ctx->setContextProperty(QStringLiteral("settings"), &settings);
    ctx->setContextProperty(QStringLiteral("privacy"), &privacy);
    ctx->setContextProperty(QStringLiteral("media"), &media);
    ctx->setContextProperty(QStringLiteral("host"), &host);
    ctx->setContextProperty(QStringLiteral("hostInterface"), &hostInterface);
    engine.load(QUrl(QStringLiteral("qrc:/linauto/Main.qml")));
    if (engine.rootObjects().isEmpty())
        return 1;
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (!window)
        return 1;
    hostInterface.window = window;

    // Language of the car user interface: follows the setting at once.
    QString language = settings.language();
    QObject::connect(&settings, &Settings::changed, &app, [&] {
        if (settings.language() == language)
            return;
        language = settings.language();
        applyLanguage(language);
        QCoreApplication::postEvent(&app, new QEvent(QEvent::LanguageChange));
        engine.retranslate();
        host.retranslate();
        appList.retranslate();
    });

    if (parser.isSet(sectionOpt))
        hostInterface.ShowSection(parser.value(sectionOpt));

    if (layerShell) {
        // A background layer surface over the whole output; negative
        // margins extend it over the picture margins, so that it alone
        // makes the picture sent to the car.
        auto *layer = LayerShellQt::Window::get(window);
        layer->setScope(QStringLiteral("linauto-ui"));
        layer->setLayer(LayerShellQt::Window::LayerBackground);
        layer->setAnchors(LayerShellQt::Window::Anchors(LayerShellQt::Window::AnchorTop | LayerShellQt::Window::AnchorBottom
                                                        | LayerShellQt::Window::AnchorLeft | LayerShellQt::Window::AnchorRight));
        layer->setExclusiveZone(-1);
        layer->setKeyboardInteractivity(LayerShellQt::Window::KeyboardInteractivityOnDemand);
        auto margins = [layer, &car] {
            const QMargins m = car.pictureMargins();
            layer->setMargins(QMargins(-m.left(), -m.top(), -m.right(), -m.bottom()));
        };
        margins();
        QObject::connect(&car, &Car::marginsChanged, layer, margins);
    } else {
        const QStringList size = parser.value(windowOpt).split(QLatin1Char('x'));
        window->resize(size.value(0).toInt() > 0 ? size.value(0).toInt() : 1280, size.value(1).toInt() > 0 ? size.value(1).toInt() : 480);
    }
    window->show();

    if (parser.isSet(screenshotOpt)) {
        const QString file = parser.value(screenshotOpt);
        QTimer::singleShot(parser.value(delayOpt).toInt(), &app, [window, file] {
            window->grabWindow().save(file, "PNG");
            QCoreApplication::quit();
        });
    }
    return app.exec();
}

#include "main.moc"
