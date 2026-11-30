#ifndef LOCATIONQUALITY_HPP
#define LOCATIONQUALITY_HPP

#include <json/json.hpp>

using json = nlohmann::json;

struct LocationQuality {
	int value;
};

//LocationQuality
inline void from_json(const json& j, LocationQuality& locationQuality) {
	j.at("value").get_to(locationQuality.value);
}

#endif // LOCATIONQUALITY_HPP