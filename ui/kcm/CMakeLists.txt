# Settings module "Car" for Plasma (System Settings, Plasma Mobile
# settings): the same privacy and display settings as in the car.
kcmutils_add_qml_kcm(kcm_linauto SOURCES kcm.cpp INSTALL_NAMESPACE "plasma/kcms/systemsettings" DISABLE_DESKTOP_FILE_GENERATION)
target_link_libraries(kcm_linauto PRIVATE linauto-host KF6::KCMUtilsQuick KF6::CoreAddons)
