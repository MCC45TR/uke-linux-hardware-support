cmake_minimum_required(VERSION 3.22)
project(uke-control-qt VERSION 1.113.0 LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
include(GNUInstallDirs)
include(CTest)
find_package(Qt6 6.6 REQUIRED COMPONENTS Widgets Qml Quick QuickControls2 Network Nfc Concurrent DBus)
find_package(ECM 6.6 REQUIRED NO_MODULE)
set(CMAKE_MODULE_PATH ${ECM_MODULE_PATH})
include(ECMFindQmlModule)
ecm_find_qmlmodule(org.kde.kirigami 2.20 REQUIRED)
find_package(KF6KirigamiAddons 1.9 REQUIRED)
ecm_find_qmlmodule(org.kde.kirigamiaddons.formcard REQUIRED)
ecm_find_qmlmodule(org.kde.desktop REQUIRED)
find_package(KF6WidgetsAddons 6.6 REQUIRED)
find_package(KF6IconThemes 6.6 REQUIRED)
find_package(KF6ConfigWidgets 6.6 REQUIRED)
find_package(KF6I18n 6.8 REQUIRED)
find_package(PkgConfig REQUIRED)
find_package(LayerShellQt 6.6 REQUIRED)
pkg_check_modules(DRM REQUIRED IMPORTED_TARGET libdrm)
pkg_check_modules(PWQUALITY REQUIRED IMPORTED_TARGET pwquality)
find_package(Threads REQUIRED)
find_package(ZLIB REQUIRED)
find_program(CARGO_EXECUTABLE cargo REQUIRED)
find_program(RUSTC_EXECUTABLE rustc REQUIRED)
set(native_source "${CMAKE_CURRENT_SOURCE_DIR}/native")
set(native_target "${CMAKE_CURRENT_BINARY_DIR}/native-target")
option(UKE_FEDORA_SPAWN_COMPAT "Use the stable glibc spawn chdir alias in Fedora RPMs" OFF)
set(native_cargo "${CARGO_EXECUTABLE}")
if(UKE_FEDORA_SPAWN_COMPAT)
  find_program(RUSTC_EXECUTABLE rustc REQUIRED)
  set(spawn_compat_object "${CMAKE_CURRENT_BINARY_DIR}/posix-spawn-compat.o")
  add_custom_command(
    OUTPUT "${spawn_compat_object}"
    COMMAND "${RUSTC_EXECUTABLE}" --edition=2021 --crate-type=lib --emit=obj
            -C panic=abort -C opt-level=2 -C relocation-model=pic
            -o "${spawn_compat_object}" "${native_source}/posix-spawn-compat.rs"
    DEPENDS "${native_source}/posix-spawn-compat.rs"
    VERBATIM)
  set(native_cargo "${CMAKE_COMMAND}" -E env "UKE_SPAWN_COMPAT_OBJECT=${spawn_compat_object}"
      "CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=${native_source}/posix-spawn-linker.sh"
      "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=${native_source}/posix-spawn-linker.sh"
      "${CARGO_EXECUTABLE}")
endif()
file(GLOB_RECURSE native_sources CONFIGURE_DEPENDS "${native_source}/src/*.rs")
set(shared_client "${CMAKE_CURRENT_SOURCE_DIR}/../uke-control/ukectl")
file(GLOB_RECURSE shared_sources CONFIGURE_DEPENDS "${shared_client}/src/*.rs")
set(native_library "${native_target}/release/libuke_control_qt_native.a")
set(kernel_status "${native_target}/release/uke-kernel-status")
set(miracast_dispatcher "${native_target}/release/miracast-name-dispatcher")
set(native_helpers
  "${native_target}/release/application-control"
  "${native_target}/release/charge-thresholds"
  "${native_target}/release/display-white-balance"
  "${native_target}/release/quick-setting"
  "${native_target}/release/frequency-control"
  "${native_target}/release/kernel-information"
  "${native_target}/release/miracast-session"
  "${native_target}/release/package-task"
  "${native_target}/release/resource-control"
  "${native_target}/release/waydroid-installer"
  "${native_target}/release/wet-touch-filter")
add_custom_command(
  OUTPUT "${native_library}" ${native_helpers} "${kernel_status}" "${miracast_dispatcher}"
  COMMAND ${native_cargo} build --offline --release --target-dir "${native_target}"
  DEPENDS "${native_source}/Cargo.toml" ${native_sources}
          ${spawn_compat_object} "${native_source}/posix-spawn-linker.sh"
          "${shared_client}/Cargo.toml" "${shared_client}/data/action-catalog.json" ${shared_sources}
  WORKING_DIRECTORY "${native_source}"
  VERBATIM)
add_custom_target(uke-qt-native-build ALL DEPENDS "${native_library}" ${native_helpers} "${kernel_status}" "${miracast_dispatcher}")
add_library(uke-qt-native STATIC IMPORTED)
set_target_properties(uke-qt-native PROPERTIES IMPORTED_LOCATION "${native_library}")
add_dependencies(uke-qt-native uke-qt-native-build)
target_link_libraries(uke-qt-native INTERFACE ZLIB::ZLIB PkgConfig::DRM)
if(UKE_FEDORA_SPAWN_COMPAT)
  target_link_options(uke-qt-native INTERFACE "LINKER:--wrap=posix_spawn_file_actions_addchdir" "${spawn_compat_object}")
  set_property(TARGET uke-qt-native APPEND PROPERTY INTERFACE_LINK_DEPENDS "${spawn_compat_object}")
endif()
add_library(uke-resource-source STATIC src/resource-source.cpp src/resource-source.hpp src/application-source.cpp src/application-source.hpp)
target_link_libraries(uke-resource-source PUBLIC Qt6::Core PRIVATE uke-qt-native ${CMAKE_DL_LIBS})
target_compile_options(uke-resource-source PRIVATE -Wall -Wextra -Wpedantic)
add_library(uke-qt-model STATIC src/model-data.cpp src/model-data.hpp src/native-client.cpp src/native-frequency.cpp src/frequency-source.hpp src/navigation.cpp src/navigation.hpp src/bridge.cpp src/bridge.hpp src/settings.hpp src/settings.cpp src/local-ai-session.hpp src/local-ai-session.cpp src/immersive-media.hpp src/immersive-media.cpp src/hdr-conversion.hpp src/hdr-conversion.cpp src/pressure-task.hpp src/pressure-task.cpp src/miracast-discovery.cpp src/miracast-discovery.hpp src/hardware-controls.cpp src/charge-telemetry.hpp src/charge-telemetry.cpp src/device-information.cpp src/support-report.cpp src/kwin-fallback.cpp src/shader-shortcuts.cpp src/thp-shortcuts.cpp src/cpu-boost-shortcut.hpp src/cpu-boost-shortcut.cpp src/desktop-shortcut.hpp src/desktop-shortcut.cpp src/fex-shortcut.hpp src/fex-shortcut.cpp src/fex-shortcut-settings.cpp src/remote-desktop.cpp src/face-unlock.cpp src/face-enrollment-preview.hpp src/audio-outputs.cpp src/audio-outputs.hpp src/audio-priorities.hpp src/audio-priorities.cpp src/settings-packages.cpp src/changelog.cpp src/system-errors.cpp src/settings-topics.cpp src/history.cpp src/kernel-sections.cpp src/nfc-reader.hpp src/nfc-reader.cpp src/kernel-manager.hpp src/kernel-manager.cpp src/waydroid-manager.hpp src/waydroid-manager.cpp)
target_link_libraries(uke-qt-model PUBLIC uke-resource-source Qt6::Core Qt6::Quick Qt6::Network Qt6::Nfc Qt6::Concurrent KF6::I18n Threads::Threads PRIVATE Qt6::DBus KF6::ConfigCore uke-qt-native ${CMAKE_DL_LIBS})
target_compile_options(uke-qt-model PRIVATE -Wall -Wextra -Wpedantic)
target_sources(uke-qt-model PRIVATE src/disk-settings.cpp)
target_sources(uke-qt-model PRIVATE src/splash-settings.hpp src/splash-settings.cpp)
target_sources(uke-qt-model PRIVATE src/usb-session.hpp src/boot-selector-settings.cpp src/boot-selector-settings.hpp)
set(qt_model_source "${CMAKE_CURRENT_SOURCE_DIR}/qt-model")
set(qt_model_target "${CMAKE_CURRENT_BINARY_DIR}/qt-model-target")
set(qt_model_export "${qt_model_target}/export")
set(qt_model_include "${qt_model_export}/crates/uke-control-qt-model/include")
set(qt_model_library "${qt_model_target}/release/libuke_control_qt_model.a")
set(qt_model_headers
    "${qt_model_include}/uke-control-qt-model/src/theme_icons.cxxqt.h"
    "${qt_model_include}/uke-control-qt-model/src/time_plot.cxxqt.h")
file(GLOB_RECURSE qt_model_sources CONFIGURE_DEPENDS
     "${qt_model_source}/src/*.rs" "${qt_model_source}/include/*.h")
add_custom_command(
  OUTPUT "${qt_model_library}" ${qt_model_headers}
  COMMAND "${CMAKE_COMMAND}" -E env "QMAKE=$<TARGET_FILE:Qt6::qmake>"
          "CXX_QT_EXPORT_DIR=${qt_model_export}" "CXX_QT_EXPORT_CRATE_uke-control-qt-model=1"
          "${CARGO_EXECUTABLE}" build --offline --release --target-dir "${qt_model_target}"
  DEPENDS "${qt_model_source}/Cargo.toml" "${qt_model_source}/build.rs" ${qt_model_sources}
          "${native_source}/src/plot.rs"
  WORKING_DIRECTORY "${qt_model_source}"
  VERBATIM)
add_custom_target(uke-qt-rust-model-build DEPENDS "${qt_model_library}" ${qt_model_headers})
add_library(uke-qt-rust-model STATIC IMPORTED)
set_target_properties(uke-qt-rust-model PROPERTIES IMPORTED_LOCATION "${qt_model_library}")
add_dependencies(uke-qt-rust-model uke-qt-rust-model-build)
add_library(uke-qt-icons STATIC src/theme-icons.cpp src/theme-icons.hpp)
add_dependencies(uke-qt-icons uke-qt-rust-model-build)
target_include_directories(uke-qt-icons PUBLIC "${qt_model_include}")
target_link_libraries(uke-qt-icons PUBLIC Qt6::Gui KF6::IconThemes PRIVATE uke-qt-rust-model ${CMAKE_DL_LIBS})
target_compile_options(uke-qt-icons PRIVATE -Wall -Wextra -Wpedantic)
add_library(uke-qt-plot-support OBJECT src/time-plot-qt.cpp)
add_dependencies(uke-qt-plot-support uke-qt-rust-model-build)
target_include_directories(uke-qt-plot-support PUBLIC "${qt_model_include}")
target_link_libraries(uke-qt-plot-support PUBLIC Qt6::Quick uke-qt-rust-model KF6::I18n ${CMAKE_DL_LIBS})
target_compile_options(uke-qt-plot-support PRIVATE -Wall -Wextra -Wpedantic)
set(qt_entry_source "${native_source}/desktop-entry.rs")
set(qt_entry_object "${CMAKE_CURRENT_BINARY_DIR}/uke-qt-desktop-entry.o")
add_custom_command(
  OUTPUT "${qt_entry_object}"
  COMMAND "${RUSTC_EXECUTABLE}" --crate-name uke_control_qt_entry --edition=2021
          --crate-type=lib --emit=obj -C panic=abort -C opt-level=2 -C relocation-model=pic
          -o "${qt_entry_object}" "${qt_entry_source}"
  DEPENDS "${qt_entry_source}"
  VERBATIM)
set_source_files_properties("${qt_entry_object}" PROPERTIES GENERATED TRUE EXTERNAL_OBJECT TRUE)
add_executable(uke-control-qt "${qt_entry_object}" src/qt-toolkit.cpp src/display-overlay.cpp)
target_compile_definitions(uke-control-qt PRIVATE UKE_CONTROL_QT_VERSION=\"${PROJECT_VERSION}\")
target_link_libraries(uke-control-qt PRIVATE Qt6::DBus KF6::ConfigCore uke-qt-model uke-qt-icons uke-qt-plot-support Qt6::Widgets Qt6::Quick Qt6::Qml Qt6::QuickControls2 KF6::IconThemes KF6::ConfigWidgets KF6::I18n KF6::I18nQml LayerShellQt::Interface)
qt_policy(SET QTP0001 NEW)
set(qml_files Main.qml PageSurface.qml KeyboardPage.qml AreaPage.qml TileGrid.qml TileColumns.qml SettingsTile.qml CatalogPage.qml ActionRow.qml GuidePage.qml RequestFields.qml SliderField.qml ObservationView.qml UpdateStatusView.qml ReviewSheet.qml SafeText.qml TopicPage.qml InformationCard.qml InformationFact.qml InformationGrid.qml ChargingPanel.qml FlashlightPanel.qml ColorWheel.qml NotificationLedPanel.qml InfraredPanel.qml DisplayPreferencesPanel.qml AboutUke.qml DisplayLinkPanel.qml DisplayPlanPanel.qml StoragePartitions.qml SettingsSection.qml SettingsNote.qml SelectionCard.qml SystemUpdatePanel.qml ChangelogView.qml SystemErrorsView.qml BootSelection.qml PreferenceEditor.qml BatteryHistoryView.qml SettingsSearchPage.qml NfcView.qml UsbRoleView.qml KernelManagerView.qml PerformanceView.qml FrequencyControls.qml SensorView.qml MetricChart.qml WaydroidPage.qml ResourceView.qml ApplicationProfiles.qml RuntimePowerPanel.qml ReportInspector.qml KwinFallbackPanel.qml RemoteDesktopPanel.qml AudioOutputsPanel.qml AudioPrioritiesPanel.qml ShaderShortcutPanel.qml LocalAiPanel.qml ImmersiveMediaPanel.qml HdrConversionPanel.qml PressureTaskPanel.qml FexShortcutPanel.qml FaceUnlockPanel.qml StorageCopyPanel.qml ThpShortcutPanel.qml CpuBoostShortcutPanel.qml)
list(APPEND qml_files SplashPanel.qml BootSelectorPanel.qml SettingsIndex.qml SettingsLinks.qml)
list(TRANSFORM qml_files PREPEND "src/qml/")
foreach(qml_file IN LISTS qml_files)
  get_filename_component(qml_name "${qml_file}" NAME)
  set_source_files_properties("${qml_file}" PROPERTIES QT_RESOURCE_ALIAS "${qml_name}")
endforeach()
set(face_figures front blink turn center closer light hold solo)
list(TRANSFORM face_figures PREPEND "src/qml/face/")
list(TRANSFORM face_figures APPEND ".svg")
foreach(figure IN LISTS face_figures)
  get_filename_component(figure_name "${figure}" NAME)
  set_source_files_properties("${figure}" PROPERTIES QT_RESOURCE_ALIAS "face/${figure_name}")
endforeach()
qt_add_resources(uke-control-qt uke-changelog PREFIX "/uke-control-qt" FILES changelog/index.json)
set_source_files_properties(src/qml/poco-logo.svg PROPERTIES QT_RESOURCE_ALIAS "poco-logo.svg")
set(qml_artwork src/qml/poco-logo.svg ${face_figures})
qt_add_qml_module(uke-control-qt URI org.uke.ControlQt VERSION 1.0 QML_FILES ${qml_files} RESOURCES ${qml_artwork})
install(TARGETS uke-control-qt RUNTIME DESTINATION ${CMAKE_INSTALL_BINDIR})
install(FILES data/org.uke.ControlQt.desktop DESTINATION ${CMAKE_INSTALL_DATADIR}/applications)
install(FILES data/org.uke.ControlQt.svg DESTINATION ${CMAKE_INSTALL_DATADIR}/icons/hicolor/scalable/apps)
ki18n_install(po)
install(PROGRAMS ${native_helpers} DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt)
install(FILES data/uke-miracast.xml data/uke-miracast-receive.xml DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/firewalld/zones)
install(PROGRAMS "${miracast_dispatcher}" DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/NetworkManager/dispatcher.d RENAME 90-uke-miracast-name)
install(FILES data/org.senemos.uke.qt-charge-thresholds.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/org.senemos.uke.qt-package-task.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/org.senemos.uke.qt-kernel-information.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/org.senemos.uke.qt-boot-selector.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
add_executable(boot-selector-settings src/boot-selector-helper.cpp)
target_compile_options(boot-selector-settings PRIVATE -Wall -Wextra -Wpedantic)
install(TARGETS boot-selector-settings RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt)
install(FILES data/org.senemos.uke.waydroid-installer.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/uke-waydroid-install@.service DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/systemd/system)
install(FILES data/org.senemos.uke.frequency-control.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/org.senemos.uke.wet-touch-filter.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/org.senemos.uke.display-white-balance.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/org.senemos.uke.quick-setting.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/50-uke-quick-setting.rules DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/rules.d)
install(FILES data/uke-display-white-balance.service DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/systemd/system)
install(FILES data/org.senemos.uke.resource-control.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(PROGRAMS "${kernel_status}" DESTINATION ${CMAKE_INSTALL_BINDIR})
if(BUILD_TESTING)
  add_test(NAME qt-rust-model COMMAND ${native_cargo} test --offline --release --target-dir "${native_target}")
  set_tests_properties(qt-rust-model PROPERTIES WORKING_DIRECTORY "${native_source}" TIMEOUT 120)
  add_test(NAME qt-face-enrollment-status COMMAND Qt6::qmltestrunner
      -import "${CMAKE_CURRENT_SOURCE_DIR}/tests/face/mocks"
      -input "${CMAKE_CURRENT_SOURCE_DIR}/tests/face/tst_face.qml")
  add_test(NAME qt-wet-touch-filter COMMAND Qt6::qmltestrunner -input "${CMAKE_CURRENT_SOURCE_DIR}/tests/qml")
  add_test(NAME qt-first-face-setup COMMAND Qt6::qmltestrunner
      -import "${CMAKE_CURRENT_SOURCE_DIR}/tests/setup/mocks"
      -input "${CMAKE_CURRENT_SOURCE_DIR}/tests/setup/tst_setup.qml")
  set_tests_properties(qt-wet-touch-filter qt-face-enrollment-status qt-first-face-setup PROPERTIES
      ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_QUICK_CONTROLS_STYLE=org.kde.desktop"
      TIMEOUT 15)
  set(UKE_CONTROL_TEST_FIXTURE "${CMAKE_CURRENT_SOURCE_DIR}/tests/fixtures/tui.json" CACHE FILEPATH "Bounded simulation fixture for standalone frontend tests")
  find_package(Qt6 REQUIRED COMPONENTS Test)
  add_executable(uke-helper-process-tests tests/helper-process.cpp)
  target_link_libraries(uke-helper-process-tests PRIVATE Qt6::Test)
  add_test(NAME qt-helper-process COMMAND uke-helper-process-tests)
  add_executable(uke-control-resource-tests tests/resources.cpp)
  target_link_libraries(uke-control-resource-tests PRIVATE uke-resource-source Qt6::Test)
  add_test(NAME qt-kernel-resources COMMAND uke-control-resource-tests)
  add_executable(uke-control-kernel-manager-tests tests/kernel-manager.cpp)
  target_link_libraries(uke-control-kernel-manager-tests PRIVATE uke-qt-model uke-qt-plot-support Qt6::Test Qt6::Widgets)
  add_test(NAME qt-kernel-manager COMMAND uke-control-kernel-manager-tests)
  set_tests_properties(qt-kernel-manager PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
  # Keep the previous native view regression tests during migration. The shipped
  # executable uses the Kirigami frontend and does not link this widget library.
  add_library(uke-qt-ui STATIC src/ui.cpp src/ui.hpp)
  target_link_libraries(uke-qt-ui PUBLIC uke-qt-model Qt6::Widgets KF6::WidgetsAddons KF6::IconThemes KF6::ConfigWidgets)
  set(UKE_CONTROL_SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/../uke-control" CACHE PATH
      "Uke Control source for the legacy plan comparison test")
  pkg_check_modules(UKE_CLIENT_JSON REQUIRED IMPORTED_TARGET jsoncpp)
  add_library(uke-qt-plan-reference STATIC
    "${UKE_CONTROL_SOURCE}/src/client.cpp" "${UKE_CONTROL_SOURCE}/src/client-catalog.cpp")
  target_include_directories(uke-qt-plan-reference PUBLIC "${UKE_CONTROL_SOURCE}/src")
  target_link_libraries(uke-qt-plan-reference PRIVATE PkgConfig::UKE_CLIENT_JSON)
  add_executable(uke-control-qt-tests tests/smoke.cpp)
  target_link_libraries(uke-control-qt-tests PRIVATE uke-qt-ui uke-qt-plan-reference Qt6::Test)
  target_compile_definitions(uke-control-qt-tests PRIVATE FIXTURE_PATH="${UKE_CONTROL_TEST_FIXTURE}")
  add_test(NAME qt-fixture-smoke COMMAND uke-control-qt-tests)
  set_tests_properties(qt-fixture-smoke PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
  add_test(NAME qt-cli-policy COMMAND bash "${CMAKE_CURRENT_SOURCE_DIR}/tests/cli-smoke.sh" "$<TARGET_FILE:uke-control-qt>" "${PROJECT_VERSION}")
  add_executable(uke-control-splash-tests tests/splash.cpp src/splash-settings.cpp src/splash-settings.hpp)
  target_link_libraries(uke-control-splash-tests PRIVATE Qt6::Qml Qt6::Quick Qt6::Test)
  target_compile_definitions(uke-control-splash-tests PRIVATE UKE_SPLASH_PANEL="${CMAKE_CURRENT_SOURCE_DIR}/src/qml/SplashPanel.qml")
  add_test(NAME qt-splash-settings COMMAND uke-control-splash-tests)
  set_tests_properties(qt-splash-settings PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
  add_executable(uke-control-boot-selector-tests tests/boot-selector.cpp)
  target_link_libraries(uke-control-boot-selector-tests PRIVATE uke-qt-model Qt6::Qml Qt6::Quick Qt6::Test)
  target_compile_definitions(uke-control-boot-selector-tests PRIVATE
      UKE_BOOT_SELECTOR_PANEL="${CMAKE_CURRENT_SOURCE_DIR}/src/qml/BootSelectorPanel.qml")
  add_test(NAME qt-shared-boot-settings COMMAND uke-control-boot-selector-tests)
  set_tests_properties(qt-shared-boot-settings PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_CONTROLS_STYLE=Basic")
  add_executable(uke-control-qt-appearance-tests tests/appearance.cpp)
  target_link_libraries(uke-control-qt-appearance-tests PRIVATE Qt6::Test Qt6::Gui)
  add_dependencies(uke-control-qt-appearance-tests uke-control-qt)
  add_test(NAME qt-native-appearance COMMAND uke-control-qt-appearance-tests)
  set_tests_properties(qt-native-appearance PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen")
  add_executable(uke-control-kirigami-tests tests/kirigami.cpp)
  qt_add_resources(uke-control-kirigami-tests uke-changelog-test PREFIX "/uke-control-qt" FILES changelog/index.json)
  qt_add_qml_module(uke-control-kirigami-tests URI org.uke.ControlQtTest VERSION 1.0 QML_FILES ${qml_files} RESOURCES ${qml_artwork})
  target_link_libraries(uke-control-kirigami-tests PRIVATE Qt6::DBus KF6::ConfigCore uke-qt-model uke-qt-icons uke-qt-plot-support Qt6::Test Qt6::Widgets Qt6::Quick Qt6::Qml Qt6::QuickControls2 KF6::IconThemes KF6::ConfigWidgets KF6::I18n KF6::I18nQml)
  target_compile_definitions(uke-control-kirigami-tests PRIVATE FIXTURE_PATH="${UKE_CONTROL_TEST_FIXTURE}" UKE_CONTROL_QT_VERSION="${PROJECT_VERSION}")
  add_test(NAME qt-kirigami COMMAND uke-control-kirigami-tests)
  add_test(NAME qt-information-helper COMMAND bash "${CMAKE_CURRENT_SOURCE_DIR}/tests/information-helper.sh" "${native_target}/release/kernel-information")
  add_test(NAME qt-information-firmware-records
    COMMAND ${native_cargo} test --offline --release --target-dir "${native_target}" --bin kernel-information)
  set_tests_properties(qt-information-firmware-records PROPERTIES WORKING_DIRECTORY "${native_source}")
  # Both Cargo tests reuse the native target directory.
  set_tests_properties(qt-rust-model qt-information-firmware-records PROPERTIES RESOURCE_LOCK uke-qt-native-cargo)
  set_tests_properties(qt-kirigami PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software")
  set_tests_properties(qt-kirigami PROPERTIES TIMEOUT 90)
  add_library(uke-waydroid-install-reference STATIC src/waydroid-install.cpp src/waydroid-install.hpp)
  target_link_libraries(uke-waydroid-install-reference PUBLIC Qt6::Core)
  target_compile_options(uke-waydroid-install-reference PRIVATE -Wall -Wextra -Wpedantic)
  add_executable(uke-waydroid-installer-reference src/waydroid-installer-helper.cpp)
  target_link_libraries(uke-waydroid-installer-reference PRIVATE uke-waydroid-install-reference)
  target_compile_options(uke-waydroid-installer-reference PRIVATE -Wall -Wextra -Wpedantic)
  add_executable(uke-waydroid-installer-tests tests/waydroid-installer.cpp)
  target_link_libraries(uke-waydroid-installer-tests PRIVATE uke-qt-model uke-waydroid-install-reference Qt6::Test Qt6::Gui)
  add_test(NAME waydroid-installer COMMAND uke-waydroid-installer-tests)
  add_test(NAME waydroid-installer-cli COMMAND bash "${CMAKE_CURRENT_SOURCE_DIR}/tests/waydroid-cli.sh"
      "${native_target}/release/waydroid-installer" "$<TARGET_FILE:uke-waydroid-installer-reference>" "${PROJECT_VERSION}")
  install(TARGETS uke-control-qt-tests uke-control-qt-appearance-tests uke-control-kirigami-tests uke-control-kernel-manager-tests uke-waydroid-installer-tests uke-control-resource-tests
          RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt/tests)
  install(PROGRAMS tests/run-installed.sh tests/cli-smoke.sh
          DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt/tests)
  install(FILES tests/fixtures/tui.json
          DESTINATION ${CMAKE_INSTALL_DATADIR}/uke-control-qt/tests)
endif()

pkg_check_modules(SYSTEMD REQUIRED IMPORTED_TARGET libsystemd)
add_executable(root-encryption src/root-encryption.cpp)
target_link_libraries(root-encryption PRIVATE pam)
install(TARGETS root-encryption RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt)
install(FILES data/org.senemos.uke.root-encryption.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/uke-root-encryption DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/pam.d)
add_executable(usb-protection src/usb-protection.cpp)
target_link_libraries(usb-protection PRIVATE PkgConfig::SYSTEMD)
install(TARGETS usb-protection RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt)
install(FILES data/org.senemos.uke.usb-protection.policy DESTINATION ${CMAKE_INSTALL_DATADIR}/polkit-1/actions)
install(FILES data/uke-usb-protection.service DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/systemd/system)
if(BUILD_TESTING)
  add_executable(usb-protection-tests tests/usb-protection.cpp)
  add_test(NAME usb-protection COMMAND usb-protection-tests)
endif()

# The image composer opts in only on first-run ext4 Plasma images.
add_library(uke_first_setup MODULE src/first-setup-plugin.cpp)
target_link_libraries(uke_first_setup PRIVATE KF6::ConfigCore Qt6::Qml Qt6::Quick PkgConfig::PWQUALITY)
set(first_setup_dir ${CMAKE_INSTALL_LIBDIR}/qt6/qml/org/uke/FirstSetup)
install(TARGETS uke_first_setup LIBRARY DESTINATION ${first_setup_dir})
install(FILES data/first-setup/qmldir DESTINATION ${first_setup_dir})
install(PROGRAMS data/first-setup/first-setup-ready DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt)
set(first_setup_package ${CMAKE_INSTALL_DATADIR}/plasma/packages/org.uke.plasmasetup.encryption)
install(FILES data/first-setup/encryption/metadata.json DESTINATION ${first_setup_package})
install(FILES data/first-setup/encryption/main.qml DESTINATION ${first_setup_package}/contents/ui)
set(first_face_package ${CMAKE_INSTALL_DATADIR}/plasma/packages/org.uke.plasmasetup.face)
install(FILES data/first-setup/face/metadata.json DESTINATION ${first_face_package})
install(FILES data/first-setup/face/main.qml DESTINATION ${first_face_package}/contents/ui)
install(FILES data/first-setup/org.uke.FirstFace.desktop DESTINATION /etc/xdg/autostart)
set(first_apps_package ${CMAKE_INSTALL_DATADIR}/plasma/packages/org.uke.plasmasetup.apps)
install(FILES data/first-setup/apps/metadata.json DESTINATION ${first_apps_package})
install(FILES data/first-setup/apps/main.qml DESTINATION ${first_apps_package}/contents/ui)
add_executable(first-setup-apps src/first-setup-apps.cpp)
install(TARGETS first-setup-apps RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt)
install(FILES data/first-setup/uke-first-apps.socket data/first-setup/uke-first-apps@.service
        DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/systemd/system)
install(FILES data/first-setup/uke-first-encryption.socket data/first-setup/uke-first-encryption@.service
        DESTINATION ${CMAKE_INSTALL_PREFIX}/lib/systemd/system)
if(BUILD_TESTING)
  add_executable(first-setup-tests tests/first-setup.cpp)
  target_link_libraries(first-setup-tests PRIVATE KF6::ConfigCore)
  add_test(NAME first-setup-enrollment COMMAND first-setup-tests)
endif()

# Share native workers with the on-demand Plasma panel.
add_library(uke_quick_controls MODULE src/quick-controls.cpp src/usb-session.hpp src/miracast-discovery.cpp src/miracast-discovery.hpp)
target_link_libraries(uke_quick_controls PRIVATE KF6::IconThemes Qt6::Quick KF6::I18n Qt6::Gui Qt6::Qml Qt6::DBus uke-qt-native Threads::Threads ${CMAKE_DL_LIBS})
target_link_options(uke_quick_controls PRIVATE "LINKER:--exclude-libs,ALL" "LINKER:--gc-sections")
set(quick_controls_dir ${CMAKE_INSTALL_LIBDIR}/qt6/qml/org/uke/QuickControls)
install(TARGETS uke_quick_controls LIBRARY DESTINATION ${quick_controls_dir})
install(FILES data/quick-controls/qmldir DESTINATION ${quick_controls_dir})
install(DIRECTORY src/plasma-applet/ DESTINATION ${CMAKE_INSTALL_DATADIR}/plasma/plasmoids/org.senemos.uke.controls)
if(BUILD_TESTING)
  add_executable(panel-vrr-tests tests/panel-vrr.cpp)
  target_link_libraries(panel-vrr-tests PRIVATE Qt6::Core)
  add_test(NAME qt-panel-vrr COMMAND panel-vrr-tests)
  add_test(NAME qt-plasma-controls COMMAND Qt6::qmltestrunner -input "${CMAKE_CURRENT_SOURCE_DIR}/tests/plasma")
  set_tests_properties(qt-plasma-controls PROPERTIES ENVIRONMENT "QT_QPA_PLATFORM=offscreen;QT_QUICK_BACKEND=software;QT_QPA_PLATFORMTHEME=generic")
endif()

add_executable(motion-screen src/motion-screen.cpp)
target_link_libraries(motion-screen PRIVATE Qt6::Core Qt6::DBus)
if(BUILD_TESTING)
  find_program(DBUS_DAEMON_EXECUTABLE dbus-daemon REQUIRED)
  add_executable(uke-motion-owner-tests tests/motion-owner.cpp)
  target_link_libraries(uke-motion-owner-tests PRIVATE Qt6::Test Qt6::DBus)
  target_compile_definitions(uke-motion-owner-tests PRIVATE DBUS_DAEMON="${DBUS_DAEMON_EXECUTABLE}"
    MOTION_HELPER="$<TARGET_FILE:motion-screen>")
  add_dependencies(uke-motion-owner-tests motion-screen)
  add_test(NAME qt-motion-owner COMMAND uke-motion-owner-tests)
  set_tests_properties(qt-motion-owner PROPERTIES TIMEOUT 45)
endif()
install(TARGETS motion-screen DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt)
install(FILES data/uke-motion-screen.service DESTINATION lib/systemd/user)

# The wallpaper only receives light levels. Authentication stays in Plasma's worker.
add_library(uke_face_light MODULE src/face-light-plugin.cpp)
target_link_libraries(uke_face_light PRIVATE KF6::ConfigCore KF6::ConfigGui KF6::ConfigQml Qt6::Network Qt6::Qml)
set(light_dir ${CMAKE_INSTALL_LIBDIR}/qt6/qml/org/uke/FaceLight)
install(TARGETS uke_face_light LIBRARY DESTINATION ${light_dir})
install(FILES data/face-light/qmldir DESTINATION ${light_dir})
set(light_package ${CMAKE_INSTALL_DATADIR}/plasma/wallpapers/org.senemos.uke.facelight)
install(FILES data/face-light/metadata.json DESTINATION ${light_package})
install(FILES data/face-light/contents/ui/main.qml data/face-light/contents/ui/Light.qml
        DESTINATION ${light_package}/contents/ui)
add_executable(face-brightness src/face-brightness.cpp)
target_link_libraries(face-brightness PRIVATE Qt6::DBus)
install(TARGETS face-brightness RUNTIME DESTINATION ${CMAKE_INSTALL_LIBEXECDIR}/uke-control-qt)
if(BUILD_TESTING)
  add_executable(face-light-tests tests/face-light.cpp)
  target_link_libraries(face-light-tests PRIVATE KF6::ConfigCore)
  add_test(NAME face-light-settings COMMAND face-light-tests)
endif()
