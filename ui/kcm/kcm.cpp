// SPDX-License-Identifier: GPL-3.0-or-later
#include "messengers.h"
#include "musicapps.h"
#include "settings.h"
#include "voicepractice.h"

#include <KPluginFactory>
#include <KQuickConfigModule>

/// Settings module: what exists only in the car (colours, language,
/// reading aloud, voice commands, the messenger of the messages place,
/// the music). What the car display shows is part of the notification
/// settings. Changes apply at once, the car user interface follows them.
class LinautoKcm : public KQuickConfigModule
{
    Q_OBJECT
    Q_PROPERTY(Settings *settings READ settings CONSTANT)
    /// The messengers installed for the car: id, name, icon.
    Q_PROPERTY(QVariantList messengers READ messengers CONSTANT)
    /// The music applications installed for the car: id, name, icon.
    Q_PROPERTY(QVariantList musicApps READ musicApps CONSTANT)
    /// The voice commands to practise; made when their page opens.
    Q_PROPERTY(VoicePractice *practice READ practice NOTIFY practiceChanged)

public:
    LinautoKcm(QObject *parent, const KPluginMetaData &data)
        : KQuickConfigModule(parent, data)
        , m_settings(new Settings(false, this))
    {
        setButtons(NoAdditionalButton);
    }

    Settings *settings() const { return m_settings; }
    QVariantList messengers() const { return Messengers::installed(); }
    QVariantList musicApps() const { return MusicApps::installed(); }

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
    VoicePractice *m_practice = nullptr;
    Settings *m_settings;
};

K_PLUGIN_CLASS_WITH_JSON(LinautoKcm, "kcm_linauto.json")

#include "kcm.moc"
