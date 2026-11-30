#ifndef ACTIONTAKEN_HPP
#define ACTIONTAKEN_HPP

#include <string>
#include <json/json.hpp>

using json = nlohmann::json;


struct ActionTaken {
	std::string dfiduiReference;
	int indexValue;
};

//ActionTaken
inline void from_json(const json& j, ActionTaken& actionTaken) {
	j.at("dfiduiReference").get_to(actionTaken.dfiduiReference);
	j.at("indexValue").get_to(actionTaken.indexValue);
}

#endif // ACTIONTAKEN_HPP