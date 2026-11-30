#ifndef MMSIDTG_HPP
#define MMSIDTG_HPP

#include <json/json.hpp>

using json = nlohmann::json;


struct MmsiDtg {
	int seconds;
	int nanos;
};

//MmsiDtg
inline void from_json(const json& j, MmsiDtg& mmsiDtg) {
	j.at("seconds").get_to(mmsiDtg.seconds);
	j.at("nanos").get_to(mmsiDtg.nanos);
}

#endif // MMSIDTG_HPP