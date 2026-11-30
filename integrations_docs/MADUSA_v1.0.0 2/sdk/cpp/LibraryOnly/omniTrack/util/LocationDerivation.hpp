#ifndef LOCATIONDERIVATION_HPP
#define LOCATIONDERIVATION_HPP

#include <json/json.hpp>

using json = nlohmann::json;

struct LocationDerivation {
	int value;
};

//LocationDerivation
inline void from_json(const json& j, LocationDerivation& locationDerivation) {
	j.at("value").get_to(locationDerivation.value);
}

#endif // LOCATIONDERIVATION_HPP