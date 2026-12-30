find_program(DBUS_RUN_SESSION dbus-run-session)
foreach(test settingstest sourcestest hosttest telephonytest voicetest)
    add_executable(${test} ${test}.cpp)
    target_link_libraries(${test} PRIVATE linauto-host Qt6::Test)
    # hosttest checks the notification watcher on a private session bus,
    # telephonytest calls through a ModemManager made up there.
    if(test MATCHES "^(hosttest|telephonytest)$" AND DBUS_RUN_SESSION)
        add_test(NAME ${test} COMMAND ${DBUS_RUN_SESSION} -- $<TARGET_FILE:${test}>)
    else()
        add_test(NAME ${test} COMMAND ${test})
    endif()
    set_tests_properties(${test} PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
endforeach()

# The interface between host and applications over a private session bus.
add_executable(carappstest carappstest.cpp)
target_link_libraries(carappstest PRIVATE linauto-host Linauto::Car Qt6::Test)
target_compile_definitions(carappstest PRIVATE LINAUTO_DBUS_DIR="${CMAKE_CURRENT_SOURCE_DIR}/../../data/dbus")
if(DBUS_RUN_SESSION)
    add_test(NAME carappstest COMMAND ${DBUS_RUN_SESSION} -- $<TARGET_FILE:carappstest>)
    set_tests_properties(carappstest PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
endif()

# Lists of applications in a window without a display.
add_executable(listtest listtest.cpp ../src/knob.cpp)
target_include_directories(listtest PRIVATE ../src)
target_link_libraries(listtest PRIVATE linauto-host Qt6::Quick KF6::I18nQml Qt6::Test)
target_compile_definitions(listtest PRIVATE TEST_QML="${CMAKE_CURRENT_SOURCE_DIR}/listtest.qml")
add_test(NAME listtest COMMAND listtest)
set_tests_properties(listtest PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")

# The map with the card of the trip, against an application made up here.
add_executable(maptest maptest.cpp ../src/knob.cpp)
target_include_directories(maptest PRIVATE ../src)
target_link_libraries(maptest PRIVATE linauto-host Linauto::Car Qt6::Quick KF6::I18nQml Qt6::Test)
target_compile_definitions(maptest PRIVATE TEST_QML="${CMAKE_CURRENT_SOURCE_DIR}/maptest.qml")
add_test(NAME maptest COMMAND maptest)
set_tests_properties(maptest PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")

# Every text in every language.
add_test(NAME catalogtest COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/check-catalog.sh ${CMAKE_CURRENT_SOURCE_DIR}/..)
