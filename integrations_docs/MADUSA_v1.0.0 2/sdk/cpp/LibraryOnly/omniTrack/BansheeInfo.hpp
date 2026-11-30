#ifndef BANSHEEINFO_HPP
#define BANSHEEINFO_HPP

#include <json/json.hpp>

using json = nlohmann::json;


struct BansheeInfo {
	int swarmId;
	int nodeId;
};

//BansheeInfo
inline void from_json(const json& j, BansheeInfo& bansheeInfo) {
	j.at("swarmId").get_to(bansheeInfo.swarmId);
	j.at("nodeId").get_to(bansheeInfo.nodeId);
}

#endif // BANSHEEINFO_HPP