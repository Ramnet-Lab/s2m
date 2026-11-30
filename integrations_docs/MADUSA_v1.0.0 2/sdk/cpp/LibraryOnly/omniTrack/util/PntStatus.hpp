#ifndef PNTSTATUS_HPP
#define PNTSTATUS_HPP

#include <json/json.hpp>

using json = nlohmann::json;

struct DetailedGnssReceiverStatus {
	bool jammerDetected;
	bool imuCommunicationFail;
	int headingStatus;
};

struct GpsStatus {
	bool systemTimeSource;
	bool imuBitFail;
	bool gpsBitFail;
	int systemMode;
	int navQuality;
};

struct PntStatus {
	int gdop;
	int fom;
	int tfom;
	int gnssSatellitesUsed;
	bool gnssReceiverLocked;
	int pitchAngleStdDev;
	int rollAngleStdDev;
	int trueHdgAngleStdDev;
	DetailedGnssReceiverStatus detailedGnssReceiverStatus;
	GpsStatus gpsStatus;
	int navAidingSource;
};

//DetailedGnssReceiverStatus
inline void from_json(const json& j, DetailedGnssReceiverStatus& d) {
	j.at("jammerDetected").get_to(d.jammerDetected);
	j.at("imuCommunicationFail").get_to(d.imuCommunicationFail);
	j.at("headingStatus").get_to(d.headingStatus);
}

//GpsStatus
inline void from_json(const json& j, GpsStatus& g) {
	j.at("systemTimeSource").get_to(g.systemTimeSource);
	j.at("imuBitFail").get_to(g.imuBitFail);
	j.at("gpsBitFail").get_to(g.gpsBitFail);
	j.at("systemMode").get_to(g.systemMode);
	j.at("navQuality").get_to(g.navQuality);
}

//PntStatus
inline void from_json(const json& j, PntStatus& p) {
	j.at("gdop").get_to(p.gdop);
	j.at("fom").get_to(p.fom);
	j.at("tfom").get_to(p.tfom);
	j.at("gnssSatellitesUsed").get_to(p.gnssSatellitesUsed);
	j.at("gnssReceiverLocked").get_to(p.gnssReceiverLocked);
	j.at("pitchAngleStdDev").get_to(p.pitchAngleStdDev);
	j.at("rollAngleStdDev").get_to(p.rollAngleStdDev);
	j.at("trueHdgAngleStdDev").get_to(p.trueHdgAngleStdDev);
	j.at("detailedGnssReceiverStatus").get_to(p.detailedGnssReceiverStatus);
	j.at("gpsStatus").get_to(p.gpsStatus);
	j.at("navAidingSource").get_to(p.navAidingSource);
}

#endif // PNTSTATUS_HPP