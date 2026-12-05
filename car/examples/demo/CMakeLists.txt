# SPDX-License-Identifier: CC0-1.0
# Example application of org.linauto.CarApp1: started by D-Bus activation,
# without a window, with test data only.
add_executable(linauto-car-demo main.cpp)
target_link_libraries(linauto-car-demo PRIVATE Linauto::Car)
install(TARGETS linauto-car-demo RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR} COMPONENT demo)
configure_file(org.linauto.CarDemo.service.in ${CMAKE_CURRENT_BINARY_DIR}/org.linauto.CarDemo.service @ONLY)
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/org.linauto.CarDemo.service DESTINATION ${CMAKE_INSTALL_DATADIR}/dbus-1/services COMPONENT demo)
install(FILES org.linauto.CarDemo.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications COMPONENT demo)
