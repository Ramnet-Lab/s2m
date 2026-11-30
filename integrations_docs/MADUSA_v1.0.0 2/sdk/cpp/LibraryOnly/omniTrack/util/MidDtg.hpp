#ifndef MIDDTG_HPP
#define MIDDTG_HPP

#include <json/json.hpp>

using json = nlohmann::json;


struct MidDtg {
	int seconds;
	int nanos;
};

//MidDtg
inline void from_json(const json& j, MidDtg& midDtg) {
	j.at("seconds").get_to(midDtg.seconds);
	j.at("nanos").get_to(midDtg.nanos);
}

#endif // MIDDTG_HPP