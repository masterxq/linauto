# Speech output (linauto-speech) and the sounds of words, which the car user
# interface compares names by.
find_package(Qt6 REQUIRED COMPONENTS Core DBus Multimedia)
find_package(onnxruntime REQUIRED)
find_package(PkgConfig REQUIRED)
pkg_check_modules(EspeakNg REQUIRED IMPORTED_TARGET espeak-ng)

add_library(linauto-phonemes STATIC phonemes.cpp)
set_target_properties(linauto-phonemes PROPERTIES POSITION_INDEPENDENT_CODE ON)
target_include_directories(linauto-phonemes PUBLIC ${CMAKE_CURRENT_SOURCE_DIR})
target_link_libraries(linauto-phonemes PUBLIC Qt6::Core PRIVATE PkgConfig::EspeakNg)

add_library(linauto-textfrontend STATIC textfrontend.cpp)
target_link_libraries(linauto-textfrontend PUBLIC linauto-phonemes)

add_executable(linauto-speech main.cpp speechservice.cpp voicemodel.cpp)
target_link_libraries(linauto-speech PRIVATE linauto-textfrontend Qt6::DBus Qt6::Multimedia onnxruntime::onnxruntime)
install(TARGETS linauto-speech RUNTIME DESTINATION ${KDE_INSTALL_LIBEXECDIR} COMPONENT speech)
install(FILES data/lexicon.tsv DESTINATION ${KDE_INSTALL_DATADIR}/linauto/speech COMPONENT speech)
configure_file(org.linauto.Speech.service.in org.linauto.Speech.service @ONLY)
install(FILES ${CMAKE_CURRENT_BINARY_DIR}/org.linauto.Speech.service DESTINATION ${KDE_INSTALL_DBUSSERVICEDIR} COMPONENT speech)

if(BUILD_TESTING)
    enable_testing()
    add_subdirectory(tests)
endif()
