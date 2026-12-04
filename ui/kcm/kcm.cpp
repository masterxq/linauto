// SPDX-License-Identifier: GPL-3.0-or-later
#include "applist.h"
#include "session.h"
#include "settings.h"

#include <KPluginFactory>
#include <KQuickConfigModule>

/// Settings module: privacy rules (also looser ones), display, "do not
/// disturb". Changes apply at once, the car user interface follows them.
class LinautoKcm : public KQuickConfigModule
{
    Q_OBJECT
    Q_PROPERTY(Settings *settings READ settings CONSTANT)
    Q_PROPERTY(AppList *apps READ apps CONSTANT)
    Q_PROPERTY(SessionState *session READ session CONSTANT)

public:
    LinautoKcm(QObject *parent, const KPluginMetaData &data)
        : KQuickConfigModule(parent, data)
        , m_settings(new Settings(false, this))
        , m_apps(new AppList(m_settings, this))
        , m_session(new SessionState(this))
    {
        setButtons(NoAdditionalButton);
    }

    Settings *settings() const { return m_settings; }
    AppList *apps() const { return m_apps; }
    SessionState *session() const { return m_session; }

private:
    Settings *m_settings;
    AppList *m_apps;
    SessionState *m_session;
};

K_PLUGIN_CLASS_WITH_JSON(LinautoKcm, "kcm_linauto.json")

#include "kcm.moc"
