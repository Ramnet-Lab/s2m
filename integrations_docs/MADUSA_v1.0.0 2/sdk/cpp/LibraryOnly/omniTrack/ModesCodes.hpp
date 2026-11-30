#ifndef MODESCODES_HPP
#define MODESCODES_HPP

#include <string>
#include <json/json.hpp>

using json = nlohmann::json;

struct ModesCodes {
	int mode1;
	int mode2;
	int mode3;
	int mode4Interrogation;
	int mode5Interrogation;
	int mode5Nationality;
	int mode5PlatformId;
	int mode5;
	std::string modeSId;
	int modeSAddress;
	int specialCode1;
	int specialCode2;
	int specialCode3;
};

//ModesCodes
inline void from_json(const json& j, ModesCodes& modesCodes) {
	j.at("mode1").get_to(modesCodes.mode1);
	j.at("mode2").get_to(modesCodes.mode2);
	j.at("mode3").get_to(modesCodes.mode3);
	j.at("mode4Interrogation").get_to(modesCodes.mode4Interrogation);
	j.at("mode5Interrogation").get_to(modesCodes.mode5Interrogation);
	j.at("mode5Nationality").get_to(modesCodes.mode5Nationality);
	j.at("mode5PlatformId").get_to(modesCodes.mode5PlatformId);
	j.at("modeSId").get_to(modesCodes.modeSId);
	j.at("modeSAddress").get_to(modesCodes.modeSAddress);
	j.at("specialCode1").get_to(modesCodes.specialCode1);
	j.at("specialCode2").get_to(modesCodes.specialCode2);
	j.at("specialCode3").get_to(modesCodes.specialCode3);
}

#endif // MODESCODES_HPP