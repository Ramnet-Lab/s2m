#ifndef TRACKIDENTITY_HPP
#define TRACKIDENTITY_HPP

#include <string>
#include <json/json.hpp>

using json = nlohmann::json;


struct PlatformType {
	std::string dfiduiReference;
	int indexValue;
};

struct SpecificType {
	std::string dfiduiReference;
	int indexValue;
};

struct Activity {
	std::string dfiduiReference;
	int indexValue;
};

struct SimulationType {
	int kind;
	int domain;
	int country;
	int category;
	int subcategory;
	int specific;
};

struct CivilianType {
	std::string icaoTypeCode;
};

struct TrackIdentity {
	int environment;
	int identity;
	PlatformType platformType;
	SpecificType specificType;
	Activity activity;
	std::string milstd2525;
	SimulationType simulationType;
	CivilianType civilianType;
	std::string milstd2525D;
};

//PlatformType
inline void from_json(const json& j, PlatformType& platformType) {
	j.at("dfiduiReference").get_to(platformType.dfiduiReference);
	j.at("indexValue").get_to(platformType.indexValue);
}

//SpecificType
inline void from_json(const json& j, SpecificType& specificType) {
	j.at("dfiduiReference").get_to(specificType.dfiduiReference);
	j.at("indexValue").get_to(specificType.indexValue);
}

//Activity
inline void from_json(const json& j, Activity& activity) {
	j.at("dfiduiReference").get_to(activity.dfiduiReference);
	j.at("indexValue").get_to(activity.indexValue);
}

//SimulationType
inline void from_json(const json& j, SimulationType& simulationType) {
	j.at("kind").get_to(simulationType.kind);
	j.at("domain").get_to(simulationType.domain);
	j.at("country").get_to(simulationType.country);
	j.at("category").get_to(simulationType.category);
	j.at("subcategory").get_to(simulationType.subcategory);
	j.at("specific").get_to(simulationType.specific);
}

//CivilianType
inline void from_json(const json& j, CivilianType& civilianType) {
	j.at("icaoTypeCode").get_to(civilianType.icaoTypeCode);
}

//TrackIdentity
inline void from_json(const json& j, TrackIdentity& trackIdentity) {
	j.at("environment").get_to(trackIdentity.environment);
	j.at("identity").get_to(trackIdentity.identity);
	j.at("platformType").get_to(trackIdentity.platformType);
	j.at("specificType").get_to(trackIdentity.specificType);
	j.at("activity").get_to(trackIdentity.activity);
	j.at("milstd2525").get_to(trackIdentity.milstd2525);
	j.at("simulationType").get_to(trackIdentity.simulationType);
	j.at("civilianType").get_to(trackIdentity.civilianType);
	j.at("milstd2525D").get_to(trackIdentity.milstd2525D);
}

#endif // TRACKIDENTITY_HPP