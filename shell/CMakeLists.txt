cmake_minimum_required(VERSION 3.22)
project(linauto-shell VERSION 0.1.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

find_package(Qt6 6.5 REQUIRED COMPONENTS Core Gui Qml Quick DBus)
include(GNUInstallDirs)

# moblix: extensions for the moblix system. The shell consists of layer
# surfaces without navigation of its own; back navigation of applications
# runs through the compositor (Cargo feature "moblix"). QML files of
# extensions go into the resources only with this option.
option(MOBLIX "Build with the moblix extensions" OFF)
set(LINAUTO_SHELL_MOBLIX_QML)

add_executable(linauto-shell
    src/main.cpp
    src/sessionstate.cpp
    src/car.cpp
    src/appmodel.cpp
)
qt_add_resources(linauto-shell "qml"
    PREFIX "/linauto"
    BASE qml
    FILES
        qml/main.qml
        qml/Rail.qml
        qml/Home.qml
        qml/CarColors.qml
        ${LINAUTO_SHELL_MOBLIX_QML}
)
if(MOBLIX)
    target_compile_definitions(linauto-shell PRIVATE MOBLIX)
endif()
target_link_libraries(linauto-shell PRIVATE Qt6::Core Qt6::Gui Qt6::Qml Qt6::Quick Qt6::DBus)
install(TARGETS linauto-shell RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
