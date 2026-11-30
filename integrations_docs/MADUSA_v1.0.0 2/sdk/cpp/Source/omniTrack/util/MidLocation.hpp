#ifndef MIDLOCATION_HPP
#define MIDLOCATION_HPP

#include "EcefData.hpp"
#include "PntStatus.hpp"
#include <json/json.hpp>

using json = nlohmann::json;

struct MidLocation
{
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

// MidLocation
inline void from_json(const json &j, MidLocation &midLocation)
{
	j.at("latitude").get_to(midLocation.latitude);
	j.at("longitude").get_to(midLocation.longitude);
	j.at("hae").get_to(midLocation.hae);
	j.at("circularError").get_to(midLocation.circularError);
	j.at("linearError").get_to(midLocation.linearError);
	j.at("course").get_to(midLocation.course);
	j.at("speed").get_to(midLocation.speed);
	j.at("mslAltitude").get_to(midLocation.mslAltitude);
	j.at("ecefData").get_to(midLocation.ecefData);
	j.at("pntStatus").get_to(midLocation.pntStatus);
	j.at("pitchDegrees").get_to(midLocation.pitchDegrees);
	j.at("rollDegrees").get_to(midLocation.rollDegrees);
}

#endif // MIDLOCATION_HPP