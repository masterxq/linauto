cmake_minimum_required(VERSION 3.22)
project(linauto-ui VERSION 0.19.3 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(ECM 6.0 REQUIRED NO_MODULE)
list(APPEND CMAKE_MODULE_PATH ${ECM_MODULE_PATH})
include(KDEInstallDirs)

find_package(Qt6 6.6 REQUIRED COMPONENTS Core Gui Qml Quick DBus)
find_package(KF6 6.8 REQUIRED COMPONENTS I18n Config People KCMUtils CoreAddons)
find_package(LayerShellQt 6 REQUIRED)

# tuxling: extensions for the tuxling system. The user interface is a layer
# surface of the car compositor without navigation of its own toward the
# phone shell; back navigation of applications runs through the compositor
# (Cargo feature "tuxling"). Extension sources go into the build only with
# this option.
option(TUXLING "Build with the tuxling extensions" OFF)
option(BUILD_TESTING "Build the tests" ON)

add_definitions(-DTRANSLATION_DOMAIN="linauto" -DLINAUTO_UI_VERSION="${PROJECT_VERSION}")

# Speech output and the sounds of words.
add_subdirectory(../speech speech)

# Data sources, visibility in the car and settings: everything without QML, shared
# by the car user interface, the settings module and the tests.
add_library(linauto-host STATIC
    src/core/phonenumber.cpp
    src/core/settings.cpp
    src/core/privacy.cpp
    src/core/applist.cpp
    src/core/contacts.cpp
    src/core/sms.cpp
    src/core/callhistory.cpp
    src/core/simidentities.cpp
    src/core/sims.cpp
    src/core/vitals.cpp
    src/core/diagnostics.cpp
    src/core/telephony.cpp
    src/core/media.cpp
    src/core/notifications.cpp
    src/core/session.cpp
    src/core/car.cpp
    src/core/appmodel.cpp
    src/core/host.cpp
    src/core/dbustypes.cpp
    src/core/cartemplate.cpp
    src/core/carapps.cpp
    src/core/templaterows.cpp
    src/core/hostinterface.cpp
    src/core/messengers.cpp
    src/core/musicapps.cpp
    src/core/carmap.cpp
    src/core/nameindex.cpp
    src/core/voicecommands.cpp
    src/core/voicememory.cpp
    src/core/speechinput.cpp
    src/core/speechoutput.cpp
    src/core/voice.cpp
    src/core/carvoice.cpp
)
set_target_properties(linauto-host PROPERTIES POSITION_INDEPENDENT_CODE ON)
target_include_directories(linauto-host PUBLIC src/core)
target_link_libraries(linauto-host PUBLIC Qt6::Core Qt6::Gui Qt6::DBus Qt6::Qml KF6::I18n KF6::ConfigCore KF6::People KF6::PeopleBackend linauto-phonemes)
if(TUXLING)
    target_compile_definitions(linauto-host PUBLIC TUXLING)
endif()

add_executable(linauto-ui src/main.cpp src/shellcheck.cpp src/mapsurface.cpp src/knob.cpp)
qt_add_resources(linauto-ui "qml"
    PREFIX "/linauto"
    BASE qml
    FILES
        qml/Main.qml
        qml/SafeMode.qml
        qml/Theme.qml
        qml/Rail.qml
        qml/ProjectionRail.qml
        qml/TopBar.qml
        qml/HomePage.qml
        qml/PhonePage.qml
        qml/MessagesPage.qml
        qml/AppChooser.qml
        qml/NotificationsPage.qml
        qml/MediaPage.qml
        qml/MediaPlayer.qml
        qml/AppsPage.qml
        qml/SettingsPage.qml
        qml/CallBanner.qml
        qml/Toast.qml
        qml/ReplySheet.qml
        qml/Card.qml
        qml/CarButton.qml
        qml/ListRow.qml
        qml/Avatar.qml
        qml/Segmented.qml
        qml/TabRow.qml
        qml/CarIcon.qml
        qml/SimIcon.qml
        qml/PhoneBattery.qml
        qml/Reception.qml
        qml/InfoCard.qml
        qml/LetterBar.qml
        qml/UnreadBadge.qml
        qml/AccountBar.qml
        qml/AccountChip.qml
        qml/AccountList.qml
        qml/DiagnosticsPage.qml
        qml/icons/car.svg
        qml/icons/bolt.svg
        qml/Cover.qml
        qml/EmptyNote.qml
        qml/CarAppPage.qml
        qml/TemplateView.qml
        qml/TemplateList.qml
        qml/SearchField.qml
        qml/TemplateRow.qml
        qml/TemplateTile.qml
        qml/TemplatePane.qml
        qml/TemplateMessage.qml
        qml/TemplateTabs.qml
        qml/TemplateConversation.qml
        qml/AppImage.qml
        qml/CarKeyboard.qml
        qml/VoiceSheet.qml
        qml/VoiceButton.qml
        qml/MapPage.qml
        qml/MapHole.qml
        qml/KnobFrame.qml
        qml/SpeedCard.qml
        qml/TurnCard.qml
        qml/TurnBar.qml
        qml/TripCard.qml
        qml/ManeuverArrow.qml
        qml/ArrowShape.qml
        qml/LaneRow.qml
        qml/Glyphs.js
        qml/icons/navigation.svg
        qml/qmldir
)
target_link_libraries(linauto-ui PRIVATE linauto-host Qt6::Quick Qt6::Qml KF6::I18nQml LayerShellQt::Interface)
install(TARGETS linauto-ui RUNTIME DESTINATION ${KDE_INSTALL_BINDIR})

# Checking tool for applications with car templates.
add_executable(linauto-app-check src/appcheck.cpp)
target_link_libraries(linauto-app-check PRIVATE linauto-host)
install(TARGETS linauto-app-check RUNTIME DESTINATION ${KDE_INSTALL_BINDIR} COMPONENT carlib)

add_subdirectory(kcm)

# Library and example application for applications with car templates.
add_subdirectory(../car car)

ki18n_install(po)

if(BUILD_TESTING)
    find_package(Qt6 REQUIRED COMPONENTS Test)
    enable_testing()
    add_subdirectory(tests)
endif()
