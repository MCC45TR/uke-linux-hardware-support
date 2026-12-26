# SPDX-License-Identifier: MIT
CXX ?= c++
PKG_CONFIG ?= pkg-config
CXXFLAGS += -std=c++20 -Wall -Wextra -Wpedantic
vision = gstreamer-app-1.0 gstreamer-video-1.0 opencv4 openssl libsystemd

all: face-unlock pam_uke_face_unlock.so

face-unlock: src/daemon.cpp src/protocol.cpp src/recognition.cpp src/protocol.hpp src/recognition.hpp src/liveness.hpp src/vault.hpp src/lowlight.hpp src/fast_capture.hpp src/fill.hpp
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) $(shell $(PKG_CONFIG) --cflags $(vision)) $(filter %.cpp,$^) $(LDFLAGS) $(shell $(PKG_CONFIG) --libs $(vision)) -o $@

pam_uke_face_unlock.so: src/pam.cpp src/protocol.cpp src/protocol.hpp
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -fPIC -shared $(shell $(PKG_CONFIG) --cflags pam libsystemd) $(filter %.cpp,$^) $(LDFLAGS) $(shell $(PKG_CONFIG) --libs pam libsystemd) -o $@

.PHONY: all
