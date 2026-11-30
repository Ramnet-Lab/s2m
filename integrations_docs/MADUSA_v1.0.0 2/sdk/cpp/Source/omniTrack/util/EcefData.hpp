#ifndef ECEFDATA_HPP
#define ECEFDATA_HPP

#include <json/json.hpp>

using json = nlohmann::json;

struct EcefData {
	int xPosition;
	int yPosition;
	int zPosition;
	int xVelocity;
	int yVelocity;
	int zVelocity;
	int xPositionError;
	int yPositionError;
	int zPositionError;
	int xVelocityError;
	int yVelocityError;
	int zVelocityError;
};

//EcefData
inline void from_json(const json& j, EcefData& e) {
	j.at("xPosition").get_to(e.xPosition);
	j.at("yPosition").get_to(e.yPosition);
	j.at("zPosition").get_to(e.zPosition);

	j.at("xVelocity").get_to(e.xVelocity);
	j.at("yVelocity").get_to(e.yVelocity);
	j.at("zVelocity").get_to(e.zVelocity);

	j.at("xPositionError").get_to(e.xPositionError);
	j.at("yPositionError").get_to(e.yPositionError);
	j.at("zPositionError").get_to(e.zPositionError);

	j.at("xVelocityError").get_to(e.xVelocityError);
	j.at("yVelocityError").get_to(e.yVelocityError);
	j.at("zVelocityError").get_to(e.zVelocityError);
}

#endif // ECEFDATA_HPP