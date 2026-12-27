// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include "cartemplate.h"

#include <QAbstractListModel>
#include <QDBusMessage>
#include <QDeadlineTimer>
#include <QElapsedTimer>
#include <QHash>
#include <QImage>
#include <QPointer>
#include <QSet>
#include <QTimer>
#include <functional>

class CarApps;
class Host;
class SessionState;
class Settings;
class QDBusServiceWatcher;
class KDesktopFile;

/// An application that registered for the car in its desktop entry
/// (X-Linauto-Car=template).
struct CarAppInfo {
    /// Desktop entry id without ".desktop".
    QString id;
    QString busName;
    QString name;
    /// X-Linauto-Icon, else Icon.
    QString icon;
    /// X-Linauto-Categories, known names only.
    QStringList categories;
    /// notifyrc name of the application (its entry in the notification
    /// settings), if it has one.
    QString notifyRc;
    /// X-Linauto-Api names the major version the host implements.
    bool compatible = true;

    /// The application shows conversations (category "messaging"): it is
    /// not offered while "do not disturb" is on.
    bool messaging() const { return categories.contains(QLatin1String("messaging")); }
    /// The application plays music (category "media"): it is a music
    /// application of the car. A messenger is not, even if it plays too.
    bool media() const { return !messaging() && categories.contains(QLatin1String("media")); }
    /// The application draws a map for the car (category "navigation").
    bool navigation() const { return !messaging() && categories.contains(QLatin1String("navigation")); }
    /// The category names of X-Linauto-Categories.
    static const QStringList &knownCategories();
    /// The icon of a desktop entry for the car: X-Linauto-Icon, else Icon.
    static QString carIcon(const KDesktopFile &file);

    /// Reads a desktop file; false if it is not a template application.
    static bool read(const QString &path, CarAppInfo &info);
    /// All template applications of the XDG data directories.
    static QList<CarAppInfo> scan();
};

/// The connection to one application: activation and Hello, calls with
/// time limits, its Invalidated signals (merged and limited), Goodbye after
/// a while without use.
class CarAppClient : public QObject
{
    Q_OBJECT

public:
    enum State { Inactive, Activating, Ready, Unresponsive, Failed };
    Q_ENUM(State)

    using Reply = std::function<void(const QDBusMessage &reply)>;

    CarAppClient(const CarAppInfo &info, CarApps *apps);
    ~CarAppClient() override;

    const CarAppInfo &info() const { return m_info; }
    State state() const { return m_state; }
    /// What the application answered to Hello.
    QVariantMap appInfo() const { return m_appInfo; }
    QString root() const;
    /// Runs done after Hello (activating the application if needed), or
    /// with the error if it failed.
    void ready(std::function<void(bool ok, const QString &error)> done);
    /// Calls a method of org.linauto.CarApp1 after Hello (activating the
    /// application if needed). done gets the reply or an error message,
    /// always on the main thread, at the latest after timeoutMs.
    void call(const QString &method, const QVariantList &args, int timeoutMs, Reply done);
    void screenClosed(const QString &path);
    /// Ends the use: Goodbye if the application is ready, forgets state.
    void goodbye();
    /// Raw template cached for a path (shown at once when opened again).
    QVariant cached(const QString &path) const { return m_cache.value(path); }
    void cache(const QString &path, const QVariant &raw);
    void forgetCache() { m_cache.clear(); m_cacheOrder.clear(); }
    /// Automatic refreshes are held back while the application does not
    /// answer.
    bool acceptsRefresh() const { return m_state != Unresponsive && m_state != Failed; }

    /// Error replies built by the client itself.
    static const QString ErrorBusy;
    static const QString ErrorUnresponsive;

Q_SIGNALS:
    void stateChanged();
    /// Merged Invalidated signals; empty: everything.
    void invalidated(const QStringList &paths);
    /// The owner of the bus name changed (application quit, crashed or
    /// restarted).
    void ownerChanged(bool present);

private Q_SLOTS:
    void onInvalidated(const QStringList &paths);

private:
    void setState(State state);
    void hello();
    void send(const QString &method, const QVariantList &args, int timeoutMs, Reply done);
    void flushInvalidated();
    void touch();

    CarAppInfo m_info;
    CarApps *m_apps;
    State m_state = Inactive;
    QVariantMap m_appInfo;
    QString m_owner;
    QList<std::function<void(bool, const QString &)>> m_waiting;
    int m_inFlight = 0;
    int m_timeouts = 0;
    QDBusServiceWatcher *m_watcher;
    QTimer m_idle;
    QTimer m_invalidateTimer;
    QElapsedTimer m_lastInvalidated;
    QSet<QString> m_invalidPaths;
    bool m_invalidAll = false;
    QElapsedTimer m_floodWindow;
    int m_floodCount = 0;
    QElapsedTimer m_muted;
    QHash<QString, QVariant> m_cache;
    QStringList m_cacheOrder;
};

/// One screen of an application in the host's stack, for QML: the checked
/// template, loading state and errors; refreshes when the application
/// invalidates it, at most 4 times a second, and only while shown.
class CarScreen : public QObject
{
    Q_OBJECT
    Q_PROPERTY(QString appId READ appId CONSTANT)
    Q_PROPERTY(QString appName READ appName CONSTANT)
    Q_PROPERTY(QString path READ path NOTIFY pathChanged)
    /// The checked template (CarTemplate::screen), empty before the first
    /// answer. The rows of a list are apart from it, in sections: QML copies
    /// what it reads, and there may be a thousand of them.
    Q_PROPERTY(QVariantMap content READ head NOTIFY contentChanged)
    Q_PROPERTY(QVariantList sections READ sections NOTIFY contentChanged)
    /// Some row of the list has a preview.
    Q_PROPERTY(bool previews READ previews NOTIFY contentChanged)
    Q_PROPERTY(QString type READ type NOTIFY contentChanged)
    /// A request for the template is running.
    Q_PROPERTY(bool loading READ loading NOTIFY stateChanged)
    /// The application takes longer than 1 s.
    Q_PROPERTY(bool slow READ slow NOTIFY stateChanged)
    /// Why there is no template (shown instead of it).
    Q_PROPERTY(QString error READ error NOTIFY stateChanged)
    /// The content is old: the application quit or does not answer.
    Q_PROPERTY(bool stale READ stale NOTIFY stateChanged)
    /// Id of the action waiting for its result longer than 300 ms.
    Q_PROPERTY(QString busyAction READ busyAction NOTIFY stateChanged)
    Q_PROPERTY(bool shown READ shown WRITE setShown NOTIFY shownChanged)

public:
    CarScreen(CarApps *apps, CarAppClient *client, const QString &path);
    ~CarScreen() override;

    QString appId() const;
    QString appName() const;
    QString path() const { return m_path; }
    QVariantMap content() const { return m_content; }
    QVariantMap head() const;
    bool previews() const;
    QVariantList sections() const { return m_content.value(QStringLiteral("sections")).toList(); }
    QString type() const { return m_content.value(QStringLiteral("type")).toString(); }
    bool loading() const { return m_loading; }
    bool slow() const { return m_slow; }
    QString error() const { return m_error; }
    bool stale() const { return m_stale; }
    QString busyAction() const { return m_busyAction; }
    bool shown() const { return m_shown; }
    void setShown(bool shown);
    CarAppClient *client() const { return m_client; }

    /// Fetches the template again (also after an error).
    Q_INVOKABLE void refresh();
    /// An action of the template; row: the row it belongs to.
    Q_INVOKABLE void activate(const QString &action, const QString &row = {}, const QVariant &value = {});
    /// The user moved a row before another (empty: to the end) with the
    /// action for it; moveDone when the application has answered and its
    /// template is there, or it failed.
    Q_INVOKABLE void move(const QString &action, const QString &row, const QString &before);
    Q_INVOKABLE void submitText(const QString &field, const QString &text);
    /// The same during a pause in typing, without a sign of waiting.
    Q_INVOKABLE void typed(const QString &field, const QString &text);
    /// Shows the list for another of its accounts; kept for the next time.
    Q_INVOKABLE void chooseAccount(const QString &id);
    /// Next page of a paged list.
    Q_INVOKABLE void loadMore();
    /// Row of a list with an index, empty while it is fetched, the one
    /// before while it is fetched again (itemsChanged follows).
    Q_INVOKABLE QVariantMap item(int index);

    /// The application changed this screen.
    void invalidate();
    /// The visibility changed.
    void checkAll();
    /// Path known (root after Hello).
    void setPath(const QString &path);

Q_SIGNALS:
    void pathChanged();
    void contentChanged();
    void stateChanged();
    void shownChanged();
    void moveDone();
    /// The checked result of an action (CarTemplate::result) or a toast
    /// with an error.
    void result(const QVariantMap &result);
    /// Rows of a list with an index arrived or are to be asked for again.
    void itemsChanged(int first, int count);

private:
    /// Checks the last template again.
    void recheck();
    void fetchItems();
    void want(int page, bool now);
    /// Rows as they came, and checked.
    struct Page {
        QVariantList raw;
        QVariantList rows;
        int hidden = 0;
    };
    Page checked(const QVariantList &raw) const;
    static int rowsIn(const QList<Page> &pages);
    void fetchPages(const QList<Page> &pages, int target);
    int pagedTotal() const;
    void fetch();
    void apply(const QVariant &raw);
    void handleResult(const QVariant &raw);
    void setError(const QString &error);
    QString errorText(const QDBusMessage &reply) const;

    CarApps *m_apps;
    QPointer<CarAppClient> m_client;
    QString m_path;
    QVariant m_raw;
    // Paged list: the pages after the template, and whether there are no
    // more.
    QList<Page> m_pages;
    bool m_end = false;
    // The template they were fetched for, see m_template.
    quint64 m_pagesOf = 0;
    // List with an index: the rows as they came by position, the pages of
    // them that belong to the template shown, the pages wanted, the newest
    // last, and whether one is being fetched.
    QHash<int, QVariant> m_items;
    QSet<int> m_currentPages;
    QList<int> m_wantedPages;
    bool m_fetchingItems = false;
    int m_fetchedPage = -1;
    QVariantMap m_content;
    bool m_loading = false;
    bool m_slow = false;
    bool m_stale = false;
    bool m_dirty = false;
    bool m_shown = false;
    bool m_loadingMore = false;
    QString m_error;
    QString m_busyAction;
    QTimer m_slowTimer;
    QTimer m_busyTimer;
    QTimer m_rateTimer;
    /// When the templates of the last second were fetched.
    QList<qint64> m_fetches;
    quint64 m_generation = 0;
    // The template was asked for before the application knew of a move.
    quint64 m_moved = 0;
    /// Moves without an answer, and whether one of them was accepted.
    int m_moves = 0;
    bool m_accepted = false;
    /// The template after the last move is there, maybe not all its pages.
    bool m_movedShown = false;
    void finishMoves();
    // Counts the templates shown: pages belong to one of them.
    quint64 m_template = 0;
};

/// Images of applications: fetched with GetImage (or read from a local file),
/// decoded off the main thread with limits, kept in a cache of 32 MiB.
class CarImages : public QObject
{
    Q_OBJECT

public:
    using Done = std::function<void(const QImage &)>;
    explicit CarImages(CarApps *apps);
    /// source: "<app id>/<rev>/<percent-encoded id>" or "<app id>/file/<percent-encoded path>".
    /// Call on the main thread; done runs on the main thread.
    void fetch(const QString &source, const QSize &size, Done done);
    void clear();

private:
    void finish(const QString &key, const QImage &image);
    void start();

    struct Job {
        QString key;
        QString appId;
        QString id;
        QString file;
        int sizePx;
    };
    CarApps *m_apps;
    QHash<QString, QImage> m_cache;
    QStringList m_order;
    qint64 m_bytes = 0;
    QHash<QString, QList<Done>> m_waiting;
    QList<Job> m_queue;
    int m_running = 0;
};

/// The template applications for the car user interface: the list of
/// applications (model), their clients and open screens, the context sent
/// with every GetScreen. Active only while a car is connected; on leaving,
/// every application gets Goodbye and nothing of theirs is kept.
class CarApps : public QAbstractListModel
{
    Q_OBJECT
    Q_PROPERTY(int count READ count NOTIFY countChanged)
    Q_PROPERTY(QVariantMap context READ context NOTIFY contextChanged)
    /// The application whose screens the car shows (set by QML).
    Q_PROPERTY(QString frontApp READ frontApp WRITE setFrontApp NOTIFY frontAppChanged)

public:
    enum Roles { AppIdRole = Qt::UserRole + 1, NameRole, IconRole, StateRole, CompatibleRole };

    CarApps(Host *host, SessionState *session, Settings *settings, QObject *parent = nullptr);
    ~CarApps() override;

    int rowCount(const QModelIndex &parent = {}) const override;
    QVariant data(const QModelIndex &index, int role) const override;
    QHash<int, QByteArray> roleNames() const override;
    /// Applications offered now (without those hidden by "do not disturb").
    int count() const { return m_shown.size(); }

    QVariantMap context() const;
    /// The context for one application: with the account chosen in it.
    QVariantMap contextFor(const QString &appId) const;
    void setAccount(const QString &appId, const QString &account);
    QVariantMap helloArgs() const;
    QString frontApp() const { return m_frontApp; }
    void setFrontApp(const QString &appId);
    /// The application that stays in use while the car is connected,
    /// whatever is shown: the navigation.
    QString keptApp() const { return m_keptApp; }
    void setKeptApp(const QString &appId) { m_keptApp = appId; }

    /// Opens a screen of an application; an empty path is its root. The
    /// screen belongs to CarApps until close().
    Q_INVOKABLE CarScreen *open(const QString &appId, const QString &path);
    Q_INVOKABLE void close(CarScreen *screen);
    /// Whether appId is a template application that is offered now.
    Q_INVOKABLE bool has(const QString &appId) const;
    Q_INVOKABLE QString name(const QString &appId) const;
    /// The offered applications of the category "messaging" that can be
    /// used.
    QList<CarAppInfo> messaging() const;
    /// The offered applications of the category "media" that can be used.
    QList<CarAppInfo> media() const;
    /// The offered applications of the category "navigation" that can be
    /// used.
    QList<CarAppInfo> navigation() const;
    /// Ends the use of an application whose screens are closed; it quits
    /// if nothing else needs it.
    Q_INVOKABLE void release(const QString &appId);
    /// Whether a usable template application with this id is installed,
    /// offered at the moment or not.
    bool installed(const QString &appId) const;
    /// Asks the application for the screen of a conversation; answers with
    /// conversationResolved or conversationFailed.
    Q_INVOKABLE void resolveConversation(const QString &appId, const QString &conversationId);
    /// Size of the visible area in logical pixels and whether it is wide.
    Q_INVOKABLE void setDisplay(int width, int height, qreal density, bool wide);

    /// Host1.Open: shows at once if the caller owns the application's bus
    /// name and the application is in front, else asks the user.
    void requestOpen(const QString &appId, const QString &path, const QString &caller);

    CarAppClient *client(const QString &appId) const;
    /// Screens of the application at these paths (all for none) fetch
    /// again when shown.
    void invalidateScreens(CarAppClient *client, const QStringList &paths);
    CarImages *images() const { return m_images; }
    Host *host() const { return m_host; }
    /// Options for CarTemplate for an application: its visibility in the
    /// car (from Host) and image sources.
    CarTemplate::Options options(const CarAppInfo &info) const;
    const CarTemplate::Limits &limits() const { return m_limits; }
    bool active() const { return m_active; }
    void setActive(bool active);

    /// Time limits of the calls (ms).
    static constexpr int HelloTimeout = 10000;
    static constexpr int CallTimeout = 5000;
    static constexpr int SlowAfter = 1000;
    /// Shorter in the tests.
    static inline int IdleGoodbye = 5 * 60 * 1000;

Q_SIGNALS:
    void countChanged();
    void contextChanged();
    void frontAppChanged();
    /// The screens of an application are no longer valid (car gone).
    void reset();
    void conversationResolved(const QString &appId, const QString &path);
    void conversationFailed(const QString &appId, const QString &conversationId);
    /// Show path of appId now (stack: root, path).
    void openRequested(const QString &appId, const QString &path);
    /// The user is asked whether to show path of appId.
    void openAsked(const QString &appId, const QString &path, const QString &appName);
    /// The visibility settings changed: screens check their content again.
    void visibilityChanged();

private:
    void load();
    void emitStateChanged(CarAppClient *client);
    /// Whether the application is offered: messaging applications are not
    /// while "do not disturb" is on.
    bool offered(const CarAppClient *client) const;
    /// Applies offered() to the list and closes screens of applications
    /// that are no longer offered.
    void updateShown();

    Host *m_host;
    SessionState *m_session;
    Settings *m_settings;
    CarImages *m_images;
    CarTemplate::Limits m_limits;
    QList<CarAppClient *> m_clients;
    /// The rows of the model: the offered applications of m_clients.
    QList<CarAppClient *> m_shown;
    QList<QPointer<CarScreen>> m_screens;
    QString m_frontApp;
    QString m_keptApp;
    bool m_active = false;
    int m_width = 1280;
    int m_height = 480;
    qreal m_density = 1;
    bool m_wide = true;
};
