// SPDX-License-Identifier: GPL-3.0-or-later
#include "settings.h"

#include <KPluginFactory>
#include <KQuickConfigModule>

/// Settings module: what exists only in the car (colours, language,
/// reading aloud). What the car display shows is part of the notification
/// settings. Changes apply at once, the car user interface follows them.
class LinautoKcm : public KQuickConfigModule
{
    Q_OBJECT
    Q_PROPERTY(Settings *settings READ settings CONSTANT)

public:
    LinautoKcm(QObject *parent, const KPluginMetaData &data)
        : KQuickConfigModule(parent, data)
        , m_settings(new Settings(false, this))
    {
        setButtons(NoAdditionalButton);
    }

    Settings *settings() const { return m_settings; }

private:
    Settings *m_settings;
};

K_PLUGIN_CLASS_WITH_JSON(LinautoKcm, "kcm_linauto.json")

#include "kcm.moc"
