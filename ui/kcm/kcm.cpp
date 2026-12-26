// SPDX-License-Identifier: GPL-3.0-or-later
#include "musicapps.h"
#include "settings.h"
#include "vehicleaccess.h"
#include "voicepractice.h"

#include <KPluginFactory>
#include <KQuickConfigModule>

#include <utility>

/// Settings module: what exists only in the car (colours, language,
/// reading aloud, voice commands, the music, who reads its position). What the car display shows is part of the notification
/// settings. Changes apply at once, the car user interface follows them.
class LinautoKcm : public KQuickConfigModule
{
    Q_OBJECT
    Q_PROPERTY(Settings *settings READ settings CONSTANT)
    /// The music applications installed for the car: id, name, icon.
    Q_PROPERTY(QVariantList musicApps READ musicApps CONSTANT)
    /// The voice commands to practise; made when their page opens.
    Q_PROPERTY(VoicePractice *practice READ practice NOTIFY practiceChanged)
    /// The applications that read the position of the car.
    Q_PROPERTY(VehicleAccess *vehicle READ vehicle CONSTANT)

public:
    LinautoKcm(QObject *parent, const KPluginMetaData &data, const QVariantList &args)
        : KQuickConfigModule(parent, data)
        , m_settings(new Settings(false, this))
        , m_vehicle(new VehicleAccess(this))
    {
        setButtons(NoAdditionalButton);
        // systemsettings://kcm_linauto/vehicle opens the page of the
        // applications, also in settings that are open already.
        m_openVehicle = args.contains(VehiclePage);
        connect(this, &KQuickConfigModule::activationRequested, this, [this](const QVariantList &args) {
            if (args.contains(VehiclePage))
                openVehicle();
        });
    }

    Settings *settings() const { return m_settings; }
    QVariantList musicApps() const { return MusicApps::installed(); }

    VehicleAccess *vehicle() const { return m_vehicle; }
    Q_INVOKABLE void openVehicle()
    {
        // The page may be the one that is open.
        while (depth() > 1)
            pop();
        push(QStringLiteral("VehiclePage.qml"));
    }
    /// The main page is there: goes on to the page asked for.
    Q_INVOKABLE void ready()
    {
        if (std::exchange(m_openVehicle, false))
            openVehicle();
    }

    VoicePractice *practice() const { return m_practice; }
    Q_INVOKABLE void openVoice()
    {
        if (!m_practice) {
            m_practice = new VoicePractice(m_settings, this);
            Q_EMIT practiceChanged();
        }
        push(QStringLiteral("VoicePage.qml"));
    }

Q_SIGNALS:
    void practiceChanged();

private:
    static inline const QVariant VehiclePage = QStringLiteral("vehicle");

    VoicePractice *m_practice = nullptr;
    Settings *m_settings;
    VehicleAccess *m_vehicle;
    bool m_openVehicle = false;
};

K_PLUGIN_CLASS_WITH_JSON(LinautoKcm, "kcm_linauto.json")

#include "kcm.moc"
