find_program(DBUS_RUN_SESSION dbus-run-session)
foreach(test settingstest sourcestest hosttest voicetest)
    add_executable(${test} ${test}.cpp)
    target_link_libraries(${test} PRIVATE linauto-host Qt6::Test)
    # hosttest checks the notification watcher on a private session bus.
    if(test STREQUAL "hosttest" AND DBUS_RUN_SESSION)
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

# Every text in every language.
add_test(NAME catalogtest COMMAND sh ${CMAKE_CURRENT_SOURCE_DIR}/check-catalog.sh ${CMAKE_CURRENT_SOURCE_DIR}/..)
