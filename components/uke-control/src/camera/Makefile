CXXFLAGS ?= -O2 -g

.PHONY: all clean
all: camera-measure

camera-measure: measure.cpp
	$(CXX) $(CPPFLAGS) $(CXXFLAGS) -std=c++20 -Wall -Wextra -Wpedantic -Werror -pthread \
	    $(shell pkg-config --cflags libcamera jsoncpp) $< $(LDFLAGS) \
	    $(shell pkg-config --libs libcamera jsoncpp) -o $@

clean:
	rm -f camera-measure
