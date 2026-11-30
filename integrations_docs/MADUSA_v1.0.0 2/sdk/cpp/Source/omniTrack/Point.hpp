#ifndef POINT_HPP
#define POINT_HPP

#include "util/EcefData.hpp"
#include "util/PntStatus.hpp"
#include <json/json.hpp>

using json = nlohmann::json;

struct Point {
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

//Point
inline void from_json(const json& j, Point& point) {
	j.at("latitude").get_to(point.latitude);
	j.at("longitude").get_to(point.longitude);
	j.at("hae").get_to(point.hae);
	j.at("circularError").get_to(point.circularError);
	j.at("linearError").get_to(point.linearError);
	j.at("course").get_to(point.course);
	j.at("speed").get_to(point.speed);
	j.at("mslAltitude").get_to(point.mslAltitude);

	j.at("ecefData").get_to(point.ecefData);
	j.at("pntStatus").get_to(point.pntStatus);

	j.at("pitchDegrees").get_to(point.pitchDegrees);
	j.at("rollDegrees").get_to(point.rollDegrees);
}

#endif // POINT_HPP