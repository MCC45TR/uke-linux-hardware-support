# SPDX-License-Identifier: MIT
cmake_minimum_required(VERSION 3.25)
project(uke-adreno-stats VERSION 1.0.16 LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_AUTOMOC ON)
find_package(ECM 6.0 REQUIRED NO_MODULE)
list(APPEND CMAKE_MODULE_PATH ${ECM_MODULE_PATH})
include(KDEInstallDirs6)
find_package(Qt6 6.8 CONFIG REQUIRED COMPONENTS Core)
find_package(KF6CoreAddons 6.0 CONFIG REQUIRED)
find_package(KSysGuard 6.8 CONFIG REQUIRED)
find_program(CARGO REQUIRED NAMES cargo)

set(UKE_ADRENO_STATS_SOURCE "${CMAKE_CURRENT_SOURCE_DIR}/../ukectl/src/adreno_stats.rs"
    CACHE FILEPATH "Uke Control's Adreno sampling source")
if(NOT IS_ABSOLUTE "${UKE_ADRENO_STATS_SOURCE}" OR NOT EXISTS "${UKE_ADRENO_STATS_SOURCE}")
    message(FATAL_ERROR "Adreno sampling source must be an existing absolute path")
endif()
set(rust_target "${CMAKE_CURRENT_BINARY_DIR}/rust-target")
set(rust_archive "${rust_target}/release/libuke_adreno_runtime.a")
set(cargo_environment "${CMAKE_COMMAND}" -E env
    "UKE_ADRENO_STATS_SOURCE=${UKE_ADRENO_STATS_SOURCE}" "CARGO_TARGET_DIR=${rust_target}")
set(cargo_args --offline --release --manifest-path "${CMAKE_CURRENT_SOURCE_DIR}/Cargo.toml")
add_custom_command(
    OUTPUT "${rust_archive}"
    COMMAND ${cargo_environment} "${CARGO}" build ${cargo_args}
    DEPENDS Cargo.toml src/lib.rs "${UKE_ADRENO_STATS_SOURCE}"
    VERBATIM)
add_custom_target(adreno-rust-build DEPENDS "${rust_archive}")
add_library(adreno-rust STATIC IMPORTED)
set_target_properties(adreno-rust PROPERTIES IMPORTED_LOCATION "${rust_archive}")
add_dependencies(adreno-rust adreno-rust-build)

function(add_adreno_plugin target)
    add_library(${target} MODULE qt-plugin.cpp)
    target_link_libraries(${target} PRIVATE adreno-rust Qt6::Core KF6::CoreAddons KSysGuard::SystemStats)
    target_compile_options(${target} PRIVATE -Wall -Wextra -Werror)
    target_link_options(${target} PRIVATE "LINKER:--exclude-libs,libuke_adreno_runtime.a")
    set_target_properties(${target} PROPERTIES CXX_VISIBILITY_PRESET hidden VISIBILITY_INLINES_HIDDEN ON)
endfunction()

add_adreno_plugin(uke_adreno)
install(TARGETS uke_adreno DESTINATION "${KDE_INSTALL_QTPLUGINDIR}/ksystemstats")

include(CTest)
if(BUILD_TESTING)
    add_adreno_plugin(uke_adreno_fixture)
    target_compile_definitions(uke_adreno_fixture PRIVATE UKE_ADRENO_PLUGIN_FIXTURE)
    add_executable(adreno-plugin-test qt-plugin-test.cpp)
    target_compile_options(adreno-plugin-test PRIVATE -UNDEBUG -Wall -Wextra -Werror)
    target_link_libraries(adreno-plugin-test PRIVATE Qt6::Core KF6::CoreAddons KSysGuard::SystemStats)
    add_test(NAME adreno-rust-sampling COMMAND ${cargo_environment} "${CARGO}" test ${cargo_args} --lib)
    add_test(NAME adreno-plugin-load COMMAND adreno-plugin-test $<TARGET_FILE:uke_adreno> production)
    add_test(NAME adreno-plugin-samples COMMAND adreno-plugin-test $<TARGET_FILE:uke_adreno_fixture> fixture)
endif()
