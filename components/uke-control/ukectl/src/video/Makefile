CXX ?= c++
PKG_CONFIG ?= pkg-config

packages := gstreamer-base-1.0 gstreamer-video-1.0 gstreamer-allocators-1.0 egl glesv2
inputs := egl_nv12.cpp gst_egl_nv12.cpp

libgstukeeglnv12.so: $(inputs) egl_nv12.hpp
	@test -n "$(VERSION)"
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -std=c++20 -fPIC -shared $(LDFLAGS) \
		'-DUKE_VERSION="$(VERSION)"' $(shell $(PKG_CONFIG) --cflags $(packages)) \
		$(inputs) -o $@ $(shell $(PKG_CONFIG) --libs $(packages))

.PHONY: clean
clean:
	rm -f libgstukeeglnv12.so
