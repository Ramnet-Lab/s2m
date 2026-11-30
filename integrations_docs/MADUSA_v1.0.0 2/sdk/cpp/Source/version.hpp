#ifndef SDK_VERSION_HPP
#define SDK_VERSION_HPP

#define VERSION_MAJOR 1
#define VERSION_MINOR 0
#define VERSION_PATCH 0

#include <string>
#include<iostream>

#define VERSION_STRING "1.0.0"
//Update version number in Client Library User Guide.md & MedusaClientLibrary.hpp comments.

namespace MedusaClientLibrary {
	constexpr int version_major = VERSION_MAJOR;
	constexpr int version_minor = VERSION_MINOR;
	constexpr int version_patch = VERSION_PATCH;
	constexpr const char* version_string = VERSION_STRING;

	//option to build dynamically
	inline std::string get_version_dynamic() {
		return std::to_string(version_major) + "." +
			std::to_string(version_minor) + "." +
			std::to_string(version_patch);
	}
}

#endif