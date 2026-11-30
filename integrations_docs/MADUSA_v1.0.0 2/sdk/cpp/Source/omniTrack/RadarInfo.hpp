#ifndef RADARINFO_HPP
#define RADARINFO_HPP

#include "util/AisData.hpp"
#include <json/json.hpp>

using json = nlohmann::json;


struct Status {
	bool targetAcquiring1Min;
	bool targetTrackingStarted;
	bool targetTrackingMatch;
	bool targetTrackingLost;
	bool targetAcquisitionManual;
	bool targetLost;
	bool targetNoDisplay;
	bool targetFixedObject;
	bool targetDangerous;
	bool targetGuard;
	bool targetAckDangerous;
};

struct ArpaData {
	Status status;
	int count;
	int targetCcrpDist;
	int targetCcrpBear;
	int targetAntDist;
	int targetAntBear;
	int targetSpeed;
	int targetCourse;
	int targetRSpeed;
	int targetRCourse;
	int targetCpa;
	int targetTcpa;
	int targetBcr;
	int targetBct;
	int antennaNumber;
};

struct Position {
	int x;
	int y;
	int z;
};

struct Velocity {
	int x;
	int y;
	int z;
};

struct PositionError {
	int x;
	int y;
	int z;
};

struct VelocityError {
	int x;
	int y;
	int z;
};

struct DetectionData {
	int id;
	int type;
	int dopplerVelocity;
	int radarCrossSection;
	int status;
	int timeSinceLast;
	int ageSeconds;
	Position position;
	Velocity velocity;
	PositionError positionError;
	VelocityError velocityError;
};

struct TrackPlotStatus {
	bool ghostTrack;
	bool faultyCoincidence;
	bool multiplePlotAssociations;
	bool doubtfulPlotTrackAssociation;
	bool aircraftManeuvering;
	bool primaryTrack;
	bool combinedTrack;
	bool confirmedTrack;
};

struct RadarInfo {
	ArpaData arpaData;
	AisData aisData;
	DetectionData detectionData;
	TrackPlotStatus trackPlotStatus;
};

//Status
inline void from_json(const json& j, Status& status) {
	j.at("targetAcquiring1Min").get_to(status.targetAcquiring1Min);
	j.at("targetTrackingStarted").get_to(status.targetTrackingStarted);
	j.at("targetTrackingMatch").get_to(status.targetTrackingMatch);
	j.at("targetTrackingLost").get_to(status.targetTrackingLost);
	j.at("targetAcquisitionManual").get_to(status.targetAcquisitionManual);
	j.at("targetLost").get_to(status.targetLost);
	j.at("targetNoDisplay").get_to(status.targetNoDisplay);
	j.at("targetFixedObject").get_to(status.targetFixedObject);
	j.at("targetDangerous").get_to(status.targetDangerous);
	j.at("targetGuard").get_to(status.targetGuard);
	j.at("targetAckDangerous").get_to(status.targetAckDangerous);
}

//ArpaData
inline void from_json(const json& j, ArpaData& arpaData) {
	j.at("status").get_to(arpaData.status);
	j.at("count").get_to(arpaData.count);
	j.at("targetCcrpDist").get_to(arpaData.targetCcrpDist);
	j.at("targetCcrpBear").get_to(arpaData.targetCcrpBear);
	j.at("targetAntDist").get_to(arpaData.targetAntDist);
	j.at("targetAntBear").get_to(arpaData.targetAntBear);
	j.at("targetSpeed").get_to(arpaData.targetSpeed);
	j.at("targetCourse").get_to(arpaData.targetCourse);
	j.at("targetRSpeed").get_to(arpaData.targetRSpeed);
	j.at("targetRCourse").get_to(arpaData.targetRCourse);
	j.at("targetCpa").get_to(arpaData.targetCpa);
	j.at("targetTcpa").get_to(arpaData.targetTcpa);
	j.at("targetBcr").get_to(arpaData.targetBcr);
	j.at("targetBct").get_to(arpaData.targetBct);
	j.at("antennaNumber").get_to(arpaData.antennaNumber);
}

//Position
inline void from_json(const json& j, Position& position) {
	j.at("x").get_to(position.x);
	j.at("y").get_to(position.y);
	j.at("z").get_to(position.z);
}

//Velocity
inline void from_json(const json& j, Velocity& velocity) {
	j.at("x").get_to(velocity.x);
	j.at("y").get_to(velocity.y);
	j.at("z").get_to(velocity.z);
}

//PositionError
inline void from_json(const json& j, PositionError& positionError) {
	j.at("x").get_to(positionError.x);
	j.at("y").get_to(positionError.y);
	j.at("z").get_to(positionError.z);
}

//VelocityError
inline void from_json(const json& j, VelocityError& velocityError) {
	j.at("x").get_to(velocityError.x);
	j.at("y").get_to(velocityError.y);
	j.at("z").get_to(velocityError.z);
}

//DetectionData
inline void from_json(const json& j, DetectionData& detectionData) {
	j.at("id").get_to(detectionData.id);
	j.at("type").get_to(detectionData.type);
	j.at("dopplerVelocity").get_to(detectionData.dopplerVelocity);
	j.at("radarCrossSection").get_to(detectionData.radarCrossSection);
	j.at("status").get_to(detectionData.status);
	j.at("timeSinceLast").get_to(detectionData.timeSinceLast);
	j.at("ageSeconds").get_to(detectionData.ageSeconds);
	j.at("position").get_to(detectionData.position);
	j.at("velocity").get_to(detectionData.velocity);
	j.at("positionError").get_to(detectionData.positionError);
	j.at("velocityError").get_to(detectionData.velocityError);
}

//TrackPlotStatus
inline void from_json(const json& j, TrackPlotStatus& trackPlotStatus) {
	j.at("ghostTrack").get_to(trackPlotStatus.ghostTrack);
	j.at("faultyCoincidence").get_to(trackPlotStatus.faultyCoincidence);
	j.at("multiplePlotAssociations").get_to(trackPlotStatus.multiplePlotAssociations);
	j.at("doubtfulPlotTrackAssociation").get_to(trackPlotStatus.doubtfulPlotTrackAssociation);
	j.at("aircraftManeuvering").get_to(trackPlotStatus.aircraftManeuvering);
	j.at("primaryTrack").get_to(trackPlotStatus.primaryTrack);
	j.at("combinedTrack").get_to(trackPlotStatus.combinedTrack);
	j.at("confirmedTrack").get_to(trackPlotStatus.confirmedTrack);
}

//RadarInfo
inline void from_json(const json& j, RadarInfo& radarInfo) {
	j.at("arpaData").get_to(radarInfo.arpaData);
	j.at("aisData").get_to(radarInfo.aisData);
	j.at("detectionData").get_to(radarInfo.detectionData);
	j.at("trackPlotStatus").get_to(radarInfo.trackPlotStatus);
}


#endif // RADARINFO_HPP