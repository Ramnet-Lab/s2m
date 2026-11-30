#ifndef CORRELATIONINFO_HPP
#define CORRELATIONINFO_HPP

#include <json/json.hpp>

using json = nlohmann::json;


struct CorrelationInfo {
	int state;
};

//CorrelationInfo
inline void from_json(const json& j, CorrelationInfo& correlationInfo) {
	j.at("state").get_to(correlationInfo.state);
}

#endif // CORRELATIONINFO_HPP