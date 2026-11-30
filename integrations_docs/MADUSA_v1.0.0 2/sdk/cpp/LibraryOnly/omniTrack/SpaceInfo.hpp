#ifndef SPACEINFO_HPP
#define SPACEINFO_HPP

#include <string>
#include "util/EcefData.hpp"
#include "util/PntStatus.hpp"
#include <json/json.hpp>

using json = nlohmann::json;


struct LaunchPoint {
	int latitude;
	int longitude;
	int hae;
	int circularError;
	int linearError;
	int course;
	int speed;
	int mslAltitude;
	EcefData ecefData;
	PntStatus pntStatus;
	int pitchDegrees;
	int rollDegrees;
};

struct ImpactPoint {
	int latitude;
	int longitude;
	int hae;
	int circularError;
	int linearError;
	int course;
	int speed;
	int mslAltitude;
	EcefData ecefData;
	PntStatus pntStatus;
	int pitchDegrees;
	int rollDegrees;
};

struct SpaceAmplification {
	std::string dfiduiReference;
	int indexValue;
};

struct SpaceInfo {
	LaunchPoint launchPoint;
	ImpactPoint impactPoint;
	SpaceAmplification spaceAmplification;
	bool rocketIndicator;
	bool lostTrackIndicator;
	bool boostIndicator;
	bool cooperativeTrackIndicator;
	int amplificationConfidence;
	int amplificationConfidenceAmbiguity;
	bool maneuveringIndicator;
	int dataIndicator;
	int significantObjectIndicator;
};

//LaunchPoint
inline void from_json(const json& j, LaunchPoint& launchPoint) {
	j.at("latitude").get_to(launchPoint.latitude);
	j.at("longitude").get_to(launchPoint.longitude);
	j.at("hae").get_to(launchPoint.hae);
	j.at("circularError").get_to(launchPoint.circularError);
	j.at("linearError").get_to(launchPoint.linearError);
	j.at("course").get_to(launchPoint.course);
	j.at("speed").get_to(launchPoint.speed);
	j.at("mslAltitude").get_to(launchPoint.mslAltitude);
	j.at("ecefData").get_to(launchPoint.ecefData);
	j.at("pntStatus").get_to(launchPoint.pntStatus);
	j.at("pitchDegrees").get_to(launchPoint.pitchDegrees);
	j.at("rollDegrees").get_to(launchPoint.rollDegrees);
}

//ImpactPoint
inline void from_json(const json& j, ImpactPoint& impactPoint) {
	j.at("latitude").get_to(impactPoint.latitude);
	j.at("longitude").get_to(impactPoint.longitude);
	j.at("hae").get_to(impactPoint.hae);
	j.at("circularError").get_to(impactPoint.circularError);
	j.at("linearError").get_to(impactPoint.linearError);
	j.at("course").get_to(impactPoint.course);
	j.at("speed").get_to(impactPoint.speed);
	j.at("mslAltitude").get_to(impactPoint.mslAltitude);
	j.at("ecefData").get_to(impactPoint.ecefData);
	j.at("pntStatus").get_to(impactPoint.pntStatus);
	j.at("pitchDegrees").get_to(impactPoint.pitchDegrees);
	j.at("rollDegrees").get_to(impactPoint.rollDegrees);
}

//SpaceAmplification
inline void from_json(const json& j, SpaceAmplification& spaceAmplification) {
	j.at("dfiduiReference").get_to(spaceAmplification.dfiduiReference);
	j.at("indexValue").get_to(spaceAmplification.indexValue);
}

//SpaceInfo
inline void from_json(const json& j, SpaceInfo& spaceInfo) {
	j.at("launchPoint").get_to(spaceInfo.launchPoint);
	j.at("impactPoint").get_to(spaceInfo.impactPoint);
	j.at("spaceAmplification").get_to(spaceInfo.spaceAmplification);
	j.at("rocketIndicator").get_to(spaceInfo.rocketIndicator);
	j.at("lostTrackIndicator").get_to(spaceInfo.lostTrackIndicator);
	j.at("boostIndicator").get_to(spaceInfo.boostIndicator);
	j.at("cooperativeTrackIndicator").get_to(spaceInfo.cooperativeTrackIndicator);
	j.at("amplificationConfidence").get_to(spaceInfo.amplificationConfidence);
	j.at("amplificationConfidenceAmbiguity").get_to(spaceInfo.amplificationConfidenceAmbiguity);
	j.at("maneuveringIndicator").get_to(spaceInfo.maneuveringIndicator);
	j.at("dataIndicator").get_to(spaceInfo.dataIndicator);
	j.at("significantObjectIndicator").get_to(spaceInfo.significantObjectIndicator);
}

#endif // SPACEINFO_HPP