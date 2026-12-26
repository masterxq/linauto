# Settings module "Car" for Plasma (System Settings, Plasma Mobile
# settings): the settings that exist only in the car.
# A module plugin, loaded at run time.
set(BUILD_SHARED_LIBS ON)
set(CMAKE_LIBRARY_OUTPUT_DIRECTORY ${CMAKE_BINARY_DIR}/plugins)
kcmutils_add_qml_kcm(kcm_linauto SOURCES kcm.cpp vehicleaccess.cpp voicepractice.cpp INSTALL_NAMESPACE "plasma/kcms/systemsettings" DISABLE_DESKTOP_FILE_GENERATION)
target_link_libraries(kcm_linauto PRIVATE linauto-host KF6::KCMUtilsQuick KF6::CoreAddons)
set_target_properties(kcm_linauto PROPERTIES PREFIX "")
