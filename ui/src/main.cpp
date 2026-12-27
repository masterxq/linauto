// SPDX-License-Identifier: GPL-3.0-or-later
// linauto-ui: user interface on the car display.

#include "applist.h"
#include "appmodel.h"
#include "templaterows.h"
#include "callhistory.h"
#include "car.h"
#include "carvoice.h"
#include "carapps.h"
#include "carmap.h"
#include "contacts.h"
#include "diagnostics.h"
#include "host.h"
#include "hostinterface.h"
#include "media.h"
#include "messengers.h"
#include "musicapps.h"
#include "notifications.h"
#include "session.h"
#include "privacy.h"
#include "settings.h"
#include "mapsurface.h"
#include "knob.h"
#include "shellcheck.h"
#include "sms.h"
#include "speechinput.h"
#include "speechoutput.h"
#include "telephony.h"
#include "vitals.h"
#include "voice.h"

#include <KLocalizedQmlContext>
#include <KLocalizedString>
#include <LayerShellQt/Window>
#include <QCommandLineParser>
#include <QDBusConnection>
#include <QGuiApplication>
#include <QIcon>
#include <QMutex>
#include <QPointer>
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

/// Images of template applications for QML:
/// image://carapp/<app id>/<rev>/<percent-encoded id>, fetched and decoded
/// by CarImages without blocking the user interface.
class CarAppImages : public QQuickAsyncImageProvider
{
public:
    explicit CarAppImages(CarImages *images)
        : m_images(images)
    {
    }

    QQuickImageResponse *requestImageResponse(const QString &id, const QSize &requestedSize) override
    {
        auto *response = new Response;
        auto state = response->state;
        QPointer<CarImages> images(m_images);
        QMetaObject::invokeMethod(m_images, [images, id, requestedSize, state] {
            if (!images) {
                Response::deliver(state, {});
                return;
            }
            images->fetch(id, requestedSize, [state](const QImage &image) { Response::deliver(state, image); });
        });
        return response;
    }

private:
    class Response : public QQuickImageResponse
    {
    public:
        struct State {
            QMutex mutex;
            Response *response = nullptr;
        };
        Response()
            : state(std::make_shared<State>())
        {
            state->response = this;
        }
        ~Response() override
        {
            QMutexLocker lock(&state->mutex);
            state->response = nullptr;
        }
        static void deliver(const std::shared_ptr<State> &state, const QImage &image)
        {
            QMutexLocker lock(&state->mutex);
            if (!state->response)
                return;
            state->response->m_image = image;
            Q_EMIT state->response->finished();
        }
        QQuickTextureFactory *textureFactory() const override
        {
            return QQuickTextureFactory::textureFactoryForImage(m_image);
        }
        std::shared_ptr<State> state;

    private:
        QImage m_image;
    };
    CarImages *m_images;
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

/// The window of the car user interface: a background layer surface over
/// the whole output, or a plain window of the given size (WIDTHxHEIGHT).
static void placeWindow(QQuickWindow *window, Car &car, bool layerShell, const QString &windowSize)
{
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
        const QStringList size = windowSize.split(QLatin1Char('x'));
        window->resize(size.value(0).toInt() > 0 ? size.value(0).toInt() : 1280, size.value(1).toInt() > 0 ? size.value(1).toInt() : 480);
    }
}

/// Safe mode (LINAUTO_UI_SAFE_MODE=1, set by the car compositor after
/// repeated early ends): a notice without data sources of other programs.
/// Quitting asks the compositor for the full user interface.
static int runSafeMode(QGuiApplication &app, bool layerShell, const QString &windowSize)
{
    Settings settings(true);
    applyLanguage(settings.language());
    SessionState session;
    Car car;
    QQmlApplicationEngine engine;
    KLocalization::setupLocalizedContext(&engine);
    auto *ctx = engine.rootContext();
    ctx->setContextProperty(QStringLiteral("layerShell"), layerShell);
    ctx->setContextProperty(QStringLiteral("session"), &session);
    ctx->setContextProperty(QStringLiteral("car"), &car);
    ctx->setContextProperty(QStringLiteral("settings"), &settings);
    engine.load(QUrl(QStringLiteral("qrc:/linauto/SafeMode.qml")));
    if (engine.rootObjects().isEmpty())
        return 1;
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (!window)
        return 1;
    placeWindow(window, car, layerShell, windowSize);
    window->show();
    return app.exec();
}

int main(int argc, char **argv)
{
    // Before anything that may block: the compositor checks from now on.
    ShellCheck::hello();
    const bool safeMode = qEnvironmentVariable("LINAUTO_UI_SAFE_MODE") == QLatin1String("1");
    qunsetenv("LINAUTO_UI_SAFE_MODE");

    // 8 bits per colour (EGL may otherwise pick RGB565), with alpha: the
    // map of a navigation application lies below. Without the map there is
    // nothing below, and the car compositor passes the buffers to the
    // encoder without composition.
    QSurfaceFormat format = QSurfaceFormat::defaultFormat();
    format.setRedBufferSize(8);
    format.setGreenBufferSize(8);
    format.setBlueBufferSize(8);
    format.setAlphaBufferSize(8);
    QSurfaceFormat::setDefaultFormat(format);

    QGuiApplication app(argc, argv);
    app.setApplicationName(QStringLiteral("linauto-ui"));
    app.setDesktopFileName(QStringLiteral("org.linauto.ui"));
    app.setApplicationVersion(QStringLiteral(LINAUTO_UI_VERSION));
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
    QCommandLineOption densityOpt(QStringLiteral("density"), QStringLiteral("Density the car states (simulator)"), QStringLiteral("dpi"));
    parser.addOptions({windowOpt, simulateOpt, sectionOpt, screenshotOpt, delayOpt, nightOpt, densityOpt});
    parser.process(app);
    const bool layerShell = !parser.isSet(windowOpt);
    ShellCheck::answer(&app);
    if (safeMode)
        return runSafeMode(app, layerShell, parser.value(windowOpt));

    Settings settings(true);
    CarPrivacy privacy(true);
    applyLanguage(settings.language());

    SessionState session;
    Car car;
    AppModel apps(&car, &session);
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
        session.simulate({{QStringLiteral("Connected"), true},
                          {QStringLiteral("CarName"), QStringLiteral("Simulator")},
                          {QStringLiteral("CarKeys"), QStringList{QStringLiteral("simulator")}},
                          {QStringLiteral("Density"), parser.value(densityOpt).toInt()},
                          {QStringLiteral("NightMode"), parser.isSet(nightOpt)}});
        host.setForcedActive(true);
    }

    CarApps carApps(&host, &session, &settings);
    // An SMS application with screens of its own for the car replaces the
    // built-in SMS section.
    const auto smsBuiltIn = [&host, &carApps, &sms] {
        host.setSmsReplaced(carApps.installed(sms.ownerApp()));
    };
    QObject::connect(&carApps, &CarApps::countChanged, &host, smsBuiltIn);
    smsBuiltIn();
    Messengers messengers(&host, &session, &carApps, &apps, &settings);
    MusicApps musicApps(&carApps, &media, &settings);
    CarMap carMap(&car, &carApps, &settings);
    MapSurface mapSurface(&carMap);
    Knob knob;
    QObject::connect(&knob, &Knob::zoom, &carMap, &CarMap::zoom);
    // Microphone and speech of the car; without a car (simulator) the
    // names may be others.
    SpeechInput speechInput;
    speechInput.setSource(qEnvironmentVariable("LINAUTO_UI_MICROPHONE", QStringLiteral("linauto.microphone")));
    SpeechOutput speechOutput;
    speechOutput.setSink(qEnvironmentVariable("LINAUTO_UI_SPEAKER", QStringLiteral("linauto.guidance")));
    VoiceMemory voiceMemory;
    Voice voice(&speechInput, &speechOutput, &voiceMemory);
    CarVoice carVoice(&voice, &speechOutput, &host, &session, &media, &carApps, &musicApps, &settings);
    HostInterface hostInterface(&host, &session, &carApps);
    hostInterface.registerOn(QDBusConnection::sessionBus());

    Vitals vitals(&session, telephony.sims());
    const auto follow = [&host, &vitals] { vitals.setActive(host.active()); };
    QObject::connect(&host, &Host::activeChanged, &vitals, follow);
    follow();
    Diagnostics diagnostics(&session);

    QQmlApplicationEngine engine;
    qmlRegisterType<TemplateRows>("org.linauto.ui", 1, 0, "TemplateRows");
    KLocalization::setupLocalizedContext(&engine);
    engine.addImageProvider(QStringLiteral("contact"), new ContactImages(&host));
    engine.addImageProvider(QStringLiteral("carapp"), new CarAppImages(carApps.images()));
    auto *ctx = engine.rootContext();
    ctx->setContextProperty(QStringLiteral("layerShell"), layerShell);
    ctx->setContextProperty(QStringLiteral("session"), &session);
    ctx->setContextProperty(QStringLiteral("car"), &car);
    ctx->setContextProperty(QStringLiteral("apps"), &apps);
    ctx->setContextProperty(QStringLiteral("carApps"), &carApps);
    ctx->setContextProperty(QStringLiteral("messengers"), &messengers);
    ctx->setContextProperty(QStringLiteral("musicApps"), &musicApps);
    ctx->setContextProperty(QStringLiteral("carMap"), &carMap);
    ctx->setContextProperty(QStringLiteral("mapSurface"), &mapSurface);
    ctx->setContextProperty(QStringLiteral("knob"), &knob);
    ctx->setContextProperty(QStringLiteral("appList"), &appList);
    ctx->setContextProperty(QStringLiteral("settings"), &settings);
    ctx->setContextProperty(QStringLiteral("privacy"), &privacy);
    ctx->setContextProperty(QStringLiteral("media"), &media);
    ctx->setContextProperty(QStringLiteral("host"), &host);
    ctx->setContextProperty(QStringLiteral("voice"), &voice);
    ctx->setContextProperty(QStringLiteral("carVoice"), &carVoice);
    ctx->setContextProperty(QStringLiteral("vitals"), &vitals);
    ctx->setContextProperty(QStringLiteral("diagnostics"), &diagnostics);
    ctx->setContextProperty(QStringLiteral("hostInterface"), &hostInterface);
    engine.load(QUrl(QStringLiteral("qrc:/linauto/Main.qml")));
    if (engine.rootObjects().isEmpty())
        return 1;
    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (!window)
        return 1;
    hostInterface.screenshot = [window](const QString &path) {
        return window->grabWindow().save(path, "PNG");
    };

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

    placeWindow(window, car, layerShell, parser.value(windowOpt));
    mapSurface.setWindow(window, [&car, layerShell] { return layerShell ? car.pictureMargins() : QMargins(); });
    knob.setWindow(window);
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

