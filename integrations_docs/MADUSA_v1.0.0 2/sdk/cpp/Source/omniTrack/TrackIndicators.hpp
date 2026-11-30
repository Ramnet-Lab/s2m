#ifndef TRACKINDICATORS_HPP
#define TRACKINDICATORS_HPP

#include <string>
#include "util/EcefData.hpp"
#include "util/PntStatus.hpp"
#include <json/json.hpp>

using json = nlohmann::json;


struct VehicleCount {
	int strengthNumberVehicles;
	int strengthPercentTracked;
};

struct TimeFunction {
	int timeFunction;
	int hour;
	int minute;
};

struct DatumError {
	std::string dfiduiReference;
	int indexValue;
};

struct SubAmp {
	int subDataReport;
	int subConfidenceLevel;
	int subLaunchCapability;
	int subDepthContact;
	int subSensor;
	DatumError datumError;
};

struct AltitudeSource {
	int value;
};

struct TrackIndicators {
	bool exercise;
	bool simulated;
	bool specialInterest;
	bool specialProcess;
	bool forcetell;
	bool emergency;
	int trackQuality;
	int strength;
	bool idDifference;
	VehicleCount vehicleCount;
	TimeFunction timeFunction;
	SubAmp subAmp;
	bool highInterest;
	int trackQuality2;
	bool missionAssignmentObjective;
	bool ppliTrackNumberIdentity;
	AltitudeSource altitudeSource;
};

//VehicleCount
inline void from_json(const json& j, VehicleCount& vehicleCount) {
	j.at("strengthNumberVehicles").get_to(vehicleCount.strengthNumberVehicles);
	j.at("strengthPercentTracked").get_to(vehicleCount.strengthPercentTracked);
}

//TimeFunction
inline void from_json(const json& j, TimeFunction& timeFunction) {
	j.at("timeFunction").get_to(timeFunction.timeFunction);
	j.at("hour").get_to(timeFunction.hour);
	j.at("minute").get_to(timeFunction.minute);
}

//DatumError
inline void from_json(const json& j, DatumError& datumError) {
	j.at("dfiduiReference").get_to(datumError.dfiduiReference);
	j.at("indexValue").get_to(datumError.indexValue);
}

//SubAmp
inline void from_json(const json& j, SubAmp& subAmp) {
	j.at("subDataReport").get_to(subAmp.subDataReport);
	j.at("subConfidenceLevel").get_to(subAmp.subConfidenceLevel);
	j.at("subLaunchCapability").get_to(subAmp.subLaunchCapability);
	j.at("subDepthContact").get_to(subAmp.subDepthContact);
	j.at("subSensor").get_to(subAmp.subSensor);
	j.at("datumError").get_to(subAmp.datumError);
}

//AltitudeSource
inline void from_json(const json& j, AltitudeSource& altitudeSource) {
	j.at("value").get_to(altitudeSource.value);
}

//TrackIndicators
inline void from_json(const json& j, TrackIndicators& trackIndicators) {
	j.at("exercise").get_to(trackIndicators.exercise);
	j.at("simulated").get_to(trackIndicators.simulated);
	j.at("specialInterest").get_to(trackIndicators.specialInterest);
	j.at("specialProcess").get_to(trackIndicators.specialProcess);
	j.at("forcetell").get_to(trackIndicators.forcetell);
	j.at("emergency").get_to(trackIndicators.emergency);
	j.at("trackQuality").get_to(trackIndicators.trackQuality);
	j.at("strength").get_to(trackIndicators.strength);
	j.at("idDifference").get_to(trackIndicators.idDifference);
	j.at("vehicleCount").get_to(trackIndicators.vehicleCount);
	j.at("timeFunction").get_to(trackIndicators.timeFunction);
	j.at("subAmp").get_to(trackIndicators.subAmp);
	j.at("highInterest").get_to(trackIndicators.highInterest);
	j.at("trackQuality2").get_to(trackIndicators.trackQuality2);
	j.at("missionAssignmentObjective").get_to(trackIndicators.missionAssignmentObjective);
	j.at("ppliTrackNumberIdentity").get_to(trackIndicators.ppliTrackNumberIdentity);
	j.at("altitudeSource").get_to(trackIndicators.altitudeSource);
}

#endif // TRACKINDICATORS_HPP