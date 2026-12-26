# SPDX-License-Identifier: LGPL-2.1-or-later
# liblinauto-car: application side of org.linauto.CarApp1 for Qt applications.
# Builds on its own or as part of the linauto user interface.
cmake_minimum_required(VERSION 3.22)
project(linauto-car VERSION 1.2.0 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)

include(GNUInstallDirs)
include(CMakePackageConfigHelpers)

find_package(Qt6 6.6 REQUIRED COMPONENTS Core Gui DBus)

option(LINAUTO_CAR_DEMO "Build the example application" ON)

set(LINAUTO_CAR_INTERFACES
    ${CMAKE_CURRENT_SOURCE_DIR}/../data/dbus/org.linauto.CarApp1.xml
    ${CMAKE_CURRENT_SOURCE_DIR}/../data/dbus/org.linauto.Host1.xml
    ${CMAKE_CURRENT_SOURCE_DIR}/../data/dbus/org.linauto.Navigation1.xml
    ${CMAKE_CURRENT_SOURCE_DIR}/../data/dbus/org.linauto.Vehicle1.xml)

add_library(linauto-car STATIC
    src/carappservice.cpp
    src/templates.cpp
    include/linauto-car/carappservice.h
    include/linauto-car/templates.h
    include/linauto-car/linauto-car.h)
add_library(Linauto::Car ALIAS linauto-car)
set_target_properties(linauto-car PROPERTIES POSITION_INDEPENDENT_CODE ON EXPORT_NAME Car)
target_include_directories(linauto-car PUBLIC
    $<BUILD_INTERFACE:${CMAKE_CURRENT_SOURCE_DIR}/include>
    $<INSTALL_INTERFACE:${CMAKE_INSTALL_INCLUDEDIR}>)
target_link_libraries(linauto-car PUBLIC Qt6::Core Qt6::Gui Qt6::DBus)

install(TARGETS linauto-car EXPORT LinautoCarTargets
    ARCHIVE DESTINATION ${CMAKE_INSTALL_LIBDIR} COMPONENT carlib)
install(DIRECTORY include/linauto-car DESTINATION ${CMAKE_INSTALL_INCLUDEDIR} COMPONENT carlib)
install(FILES ${LINAUTO_CAR_INTERFACES} DESTINATION ${CMAKE_INSTALL_DATADIR}/dbus-1/interfaces COMPONENT carlib)
install(EXPORT LinautoCarTargets NAMESPACE Linauto:: DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/LinautoCar COMPONENT carlib)
configure_package_config_file(LinautoCarConfig.cmake.in ${CMAKE_CURRENT_BINARY_DIR}/LinautoCarConfig.cmake
    INSTALL_DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/LinautoCar)
write_basic_package_version_file(${CMAKE_CURRENT_BINARY_DIR}/LinautoCarConfigVersion.cmake COMPATIBILITY SameMajorVersion)
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/LinautoCarConfig.cmake ${CMAKE_CURRENT_BINARY_DIR}/LinautoCarConfigVersion.cmake
    DESTINATION ${CMAKE_INSTALL_LIBDIR}/cmake/LinautoCar COMPONENT carlib)

if(LINAUTO_CAR_DEMO)
    add_subdirectory(examples/demo)
endif()
