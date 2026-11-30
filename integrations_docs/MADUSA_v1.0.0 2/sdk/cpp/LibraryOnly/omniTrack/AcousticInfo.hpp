#ifndef ACOUSTICINFO_HPP
#define ACOUSTICINFO_HPP

#include <json/json.hpp>

using json = nlohmann::json;


struct AcousticInfo {
	int reportType;
	int frequencySourceAcoustic;
	int bearingDrift;
	bool audio;
	int doppler;
	bool broadband;
	int aswRangeAccuracy;
	int range;
	int sensorIndicator;
	int bearingAccuracy;
	int depthContact;
	int sensorDepthLayer;
	int sensorDepth;
	int soundPropagationPath;
	int subConfidenceLevel;
};

//AcousticInfo
inline void from_json(const json& j, AcousticInfo& acousticInfo) {
	j.at("reportType").get_to(acousticInfo.reportType);
	j.at("frequencySourceAcoustic").get_to(acousticInfo.frequencySourceAcoustic);
	j.at("bearingDrift").get_to(acousticInfo.bearingDrift);
	j.at("audio").get_to(acousticInfo.audio);
	j.at("doppler").get_to(acousticInfo.doppler);
	j.at("broadband").get_to(acousticInfo.broadband);
	j.at("aswRangeAccuracy").get_to(acousticInfo.aswRangeAccuracy);
	j.at("range").get_to(acousticInfo.range);
	j.at("sensorIndicator").get_to(acousticInfo.sensorIndicator);
	j.at("bearingAccuracy").get_to(acousticInfo.bearingAccuracy);
	j.at("depthContact").get_to(acousticInfo.depthContact);
	j.at("sensorDepthLayer").get_to(acousticInfo.sensorDepthLayer);
	j.at("sensorDepth").get_to(acousticInfo.sensorDepth);
	j.at("soundPropagationPath").get_to(acousticInfo.soundPropagationPath);
	j.at("subConfidenceLevel").get_to(acousticInfo.subConfidenceLevel);
}

#endif // ACOUSTICINFO_HPP