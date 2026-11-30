#ifndef EMERGENCY_HPP
#define EMERGENCY_HPP

#include <string>
#include "util/LocationDerivation.hpp"
#include "util/LocationQuality.hpp"
#include "util/EcefData.hpp"
#include "util/PntStatus.hpp"
#include <json/json.hpp>

using json = nlohmann::json;

struct PrevRefTn {
	std::string domain;
	std::string field;
	std::string networkName;
	std::string id;
};

struct Time {
	int year;
	int month;
	int day;
	int hour;
	int minute;
	int second;
};

struct ThirdPartyLocation {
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

struct LocationQualifier {
	int value;
};

struct Mayday {
	int type;
	Time time;
	int thirdPartyUrn;
	ThirdPartyLocation thirdPartyLocation;
	int directionToEntity;
	int rangeToEntity;
	LocationQualifier locationQualifier;
	LocationDerivation locationDerivation;
	LocationQuality locationQuality;
	int polQuantity;
};

struct Emergency {
	int emergencyType;
	int personnelInvolved;
	int positionAccuracy;
	int enhancedPositionAccuracy;
	int isolatedPersonnelPositionSource;
	PrevRefTn prevRefTn;
	Mayday mayday;
};

//PrevRefTn
inline void from_json(const json& j, PrevRefTn& prevRefTn) {
	j.at("domain").get_to(prevRefTn.domain);
	j.at("field").get_to(prevRefTn.field);
	j.at("networkName").get_to(prevRefTn.networkName);
	j.at("id").get_to(prevRefTn.id);
}

//Time
inline void from_json(const json& j, Time& time) {
	j.at("year").get_to(time.year);
	j.at("month").get_to(time.month);
	j.at("day").get_to(time.day);
	j.at("hour").get_to(time.hour);
	j.at("minute").get_to(time.minute);
	j.at("second").get_to(time.second);

}

//ThirdPartyLocation
inline void from_json(const json& j, ThirdPartyLocation& thirdPartyLocation) {
	j.at("latitude").get_to(thirdPartyLocation.latitude);
	j.at("longitude").get_to(thirdPartyLocation.longitude);
	j.at("hae").get_to(thirdPartyLocation.hae);
	j.at("circularError").get_to(thirdPartyLocation.circularError);
	j.at("linearError").get_to(thirdPartyLocation.linearError);
	j.at("course").get_to(thirdPartyLocation.course);
	j.at("speed").get_to(thirdPartyLocation.speed);
	j.at("mslAltitude").get_to(thirdPartyLocation.mslAltitude);
	j.at("ecefData").get_to(thirdPartyLocation.ecefData);
	j.at("pntStatus").get_to(thirdPartyLocation.pntStatus);
	j.at("pitchDegrees").get_to(thirdPartyLocation.pitchDegrees);
	j.at("rollDegrees").get_to(thirdPartyLocation.rollDegrees);
}

//LocationQualifier
inline void from_json(const json& j, LocationQualifier& locationQualifier) {
	j.at("value").get_to(locationQualifier.value);
}

//Mayday
inline void from_json(const json& j, Mayday& mayday) {
	j.at("type").get_to(mayday.type);
	j.at("time").get_to(mayday.time);
	j.at("thirdPartyUrn").get_to(mayday.thirdPartyUrn);
	j.at("thirdPartyLocation").get_to(mayday.thirdPartyLocation);
	j.at("directionToEntity").get_to(mayday.directionToEntity);
	j.at("rangeToEntity").get_to(mayday.rangeToEntity);
	j.at("locationQualifier").get_to(mayday.locationQualifier);
	j.at("locationDerivation").get_to(mayday.locationDerivation);
	j.at("locationQuality").get_to(mayday.locationQuality);
	j.at("polQuantity").get_to(mayday.polQuantity);
}

//Emergency
inline void from_json(const json& j, Emergency& emergency) {
	j.at("emergencyType").get_to(emergency.emergencyType);
	j.at("personnelInvolved").get_to(emergency.personnelInvolved);
	j.at("positionAccuracy").get_to(emergency.positionAccuracy);
	j.at("enhancedPositionAccuracy").get_to(emergency.enhancedPositionAccuracy);
	j.at("isolatedPersonnelPositionSource").get_to(emergency.isolatedPersonnelPositionSource);
	j.at("prevRefTn").get_to(emergency.prevRefTn);
	j.at("mayday").get_to(emergency.mayday);
}

#endif // EMERGENCY_HPP