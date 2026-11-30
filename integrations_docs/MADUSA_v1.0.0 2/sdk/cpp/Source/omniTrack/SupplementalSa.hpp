#ifndef SUPPLEMENTALSA_HPP
#define SUPPLEMENTALSA_HPP

#include <string>
#include "util/ObservationTime.hpp"
#include "util/EcefData.hpp"
#include "util/PntStatus.hpp"
#include "util/ActionTaken.hpp"
#include "util/LocationDerivation.hpp"
#include "util/LocationQuality.hpp"
#include <json/json.hpp>

using json = nlohmann::json;


struct ObserverLocation {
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

struct Intel {
	std::string subnet;
	int nodeNumber;
	int entityNumber;
};

struct UnitSize {
	std::string dfiduiReference;
	int indexValue;
};

struct Observation {
	ObservationTime observationTime;
	ObserverLocation observerLocation;
	int directionToEntity;
	int distanceToEntity;
	Intel intel;
	ActionTaken actionTaken;
	int iedStatus;
	UnitSize unitSize;
	bool specificTypeIsProfile;
	std::string comments;
};

struct Dimension {
	std::string dfiduiReference;
	int indexValue;
};

struct EntityType {
	std::string dfiduiReference;
	int indexValue;
};

struct EntitySubtype {
	std::string dfiduiReference;
	int indexValue;
};

struct EntitySize {
	std::string dfiduiReference;
	int indexValue;
};

struct Nationality {
	std::string dfiduiReference;
	int indexValue;
};

struct Description {
	Dimension dimension;
	EntityType entityType;
	EntitySubtype entitySubtype;
	EntitySize entitySize;
	int entityPresent;
	Nationality nationality;
	std::string staffComments;
	std::string unitDesignator;
	int quantity;
};

struct FireMission {};

struct ObstacleLocation {};

struct Strike {};

struct Threat {};

struct Nbc {};

struct Bridge {};

struct Supply {};

struct Observed {
	  ObservationTime observationTime;
	  LocationDerivation locationDerivation;
	  int eplrsRadioSetId;
	  LocationQuality locationQuality;
	  ActionTaken actionTaken;
};

struct Combat {};

struct Medevac {};

struct Delete {};

struct Ied {};

struct SupplementalSa {
	Observation observation;
	Description description;
	FireMission fireMission;
	ObstacleLocation obstacleLocation;
	Strike strike;
	Threat threat;
	Nbc nbc;
	Bridge bridge;
	Supply supply;
	Observed observed;
	Combat combat;
	Medevac medevac;
	Delete d;
	Ied ied;
	int entityDataTypeCase;
};

//ObserverLocation
inline void from_json(const json& j, ObserverLocation& observerLocation) {
	j.at("latitude").get_to(observerLocation.latitude);
	j.at("longitude").get_to(observerLocation.longitude);
	j.at("hae").get_to(observerLocation.hae);
	j.at("circularError").get_to(observerLocation.circularError);
	j.at("linearError").get_to(observerLocation.linearError);
	j.at("course").get_to(observerLocation.course);
	j.at("speed").get_to(observerLocation.speed);
	j.at("mslAltitude").get_to(observerLocation.mslAltitude);
	j.at("ecefData").get_to(observerLocation.ecefData);
	j.at("pntStatus").get_to(observerLocation.pntStatus);
	j.at("pitchDegrees").get_to(observerLocation.pitchDegrees);
	j.at("rollDegrees").get_to(observerLocation.rollDegrees);
}

//Intel
inline void from_json(const json& j, Intel& intel) {
	j.at("subnet").get_to(intel.subnet);
	j.at("nodeNumber").get_to(intel.nodeNumber);
	j.at("entityNumber").get_to(intel.entityNumber);
}

//UnitSize
inline void from_json(const json& j, UnitSize& unitSize) {
	j.at("dfiduiReference").get_to(unitSize.dfiduiReference);
	j.at("indexValue").get_to(unitSize.indexValue);
}

//Observation
inline void from_json(const json& j, Observation& observation) {
	j.at("observationTime").get_to(observation.observationTime);
	j.at("observerLocation").get_to(observation.observerLocation);
	j.at("directionToEntity").get_to(observation.directionToEntity);
	j.at("distanceToEntity").get_to(observation.distanceToEntity);
	j.at("intel").get_to(observation.intel);
	j.at("actionTaken").get_to(observation.actionTaken);
	j.at("iedStatus").get_to(observation.iedStatus);
	j.at("unitSize").get_to(observation.unitSize);
	j.at("specificTypeIsProfile").get_to(observation.specificTypeIsProfile);
	j.at("comments").get_to(observation.comments);
}

//Dimension
inline void from_json(const json& j, Dimension& dimension) {
	j.at("dfiduiReference").get_to(dimension.dfiduiReference);
	j.at("indexValue").get_to(dimension.indexValue);
}

//EntityType
inline void from_json(const json& j, EntityType& entityType) {
	j.at("dfiduiReference").get_to(entityType.dfiduiReference);
	j.at("indexValue").get_to(entityType.indexValue);
}

//EntitySubtype
inline void from_json(const json& j, EntitySubtype& entitySubtype) {
	j.at("dfiduiReference").get_to(entitySubtype.dfiduiReference);
	j.at("indexValue").get_to(entitySubtype.indexValue);
}

//EntitySize
inline void from_json(const json& j, EntitySize& entitySize) {
	j.at("dfiduiReference").get_to(entitySize.dfiduiReference);
	j.at("indexValue").get_to(entitySize.indexValue);
}

//Nationality
inline void from_json(const json& j, Nationality& nationality) {
	j.at("dfiduiReference").get_to(nationality.dfiduiReference);
	j.at("indexValue").get_to(nationality.indexValue);
}

//Description
inline void from_json(const json& j, Description& description) {
	j.at("dimension").get_to(description.dimension);
	j.at("entityType").get_to(description.entityType);
	j.at("entitySubtype").get_to(description.entitySubtype);
	j.at("entitySize").get_to(description.entitySize);
	j.at("entityPresent").get_to(description.entityPresent);
	j.at("nationality").get_to(description.nationality);
	j.at("staffComments").get_to(description.staffComments);
	j.at("unitDesignator").get_to(description.unitDesignator);
	j.at("quantity").get_to(description.quantity);
}

//FireMission
inline void from_json(const json& j, FireMission& fireMission) {
}

//ObstacleLocation
inline void from_json(const json& j, ObstacleLocation& obstacleLocation) {
}

//Strike
inline void from_json(const json& j, Strike& strike) {
}

//Threat
inline void from_json(const json& j, Threat& threat) {
}

//Nbc
inline void from_json(const json& j, Nbc& nbc) {
}

//Bridge
inline void from_json(const json& j, Bridge& bridge) {
}

//Supply
inline void from_json(const json& j, Supply& supply) {
}

//Observed
inline void from_json(const json& j, Observed& observed) {
	j.at("observationTime").get_to(observed.observationTime);
	j.at("locationDerivation").get_to(observed.locationDerivation);
	j.at("eplrsRadioSetId").get_to(observed.eplrsRadioSetId);
	j.at("locationQuality").get_to(observed.locationQuality);
	j.at("actionTaken").get_to(observed.actionTaken);
}

//Combat
inline void from_json(const json& j, Combat& combat) {
}

//Medevac
inline void from_json(const json& j, Medevac& medevac) {
}

//Delete
inline void from_json(const json& j, Delete& d) {
}

//Ied
inline void from_json(const json& j, Ied& ied) {
}

//SupplementalSa
inline void from_json(const json& j, SupplementalSa& supplementalSa) {
	j.at("observation").get_to(supplementalSa.observation);
	j.at("description").get_to(supplementalSa.description);
	j.at("fireMission").get_to(supplementalSa.fireMission);
	j.at("obstacleLocation").get_to(supplementalSa.obstacleLocation);
	j.at("strike").get_to(supplementalSa.strike);
	j.at("threat").get_to(supplementalSa.threat);
	j.at("nbc").get_to(supplementalSa.nbc);
	j.at("bridge").get_to(supplementalSa.bridge);
	j.at("supply").get_to(supplementalSa.supply);
	j.at("observed").get_to(supplementalSa.observed);
	j.at("combat").get_to(supplementalSa.combat);
	j.at("medevac").get_to(supplementalSa.medevac);
	j.at("delete").get_to(supplementalSa.d);
	j.at("ied").get_to(supplementalSa.ied);
	j.at("entityDataTypeCase").get_to(supplementalSa.entityDataTypeCase);
}

#endif // SUPPLEMENTALSA_HPP