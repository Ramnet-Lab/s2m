#ifndef ACTIONS_HPP
#define ACTIONS_HPP

#include <json/json.hpp>

using json = nlohmann::json;


struct Actions {};

//Actions
inline void from_json(const json& j, Actions& actions) {
}

#endif // ACTIONS_HPP