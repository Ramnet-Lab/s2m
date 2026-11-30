#ifndef DISCORT_HPP
#define DISCORT_HPP

#include <string>
#include "util/EcefData.hpp"
#include "util/PntStatus.hpp"
#include <json/json.hpp>

using json = nlohmann::json;


struct Oid {
	int table;
	int row;
};

struct Rid {
	int table;
	int row;
};

struct Correlation {
	Oid oid;
	Rid rid;
	int status;
	int content;
	bool highInterest;
	bool isOwnship;
};

struct ShipData {
	std::string flag;
	std::string sconum;
	std::string vessel;
	std::string srVessel;
	std::string mmsi;
	std::string srMmsi;
	std::string imo;
	std::string srImo;
	std::string route;
	int length;
	int width;
	int draught;
	std::string callsign;
	std::string srCallsign;

};

struct LandData {
	int pinNumber;
	std::string beNumber;
	std::string facility;
	std::string platform;
	std::string nickname;
};

struct TerminalData {
	int terminal;
	std::string trackId;
	std::string altId;
};

struct Lob {
	int angle;
	int error;
};

struct Sym {
	int index;
	int hp;
	int mg;
	int ma;
	int ttr;
	int j;
	int uj;
};

struct FormulationData {
	int sensorId;
	int systemId;
	std::string collectorType;
	Lob lob;
	Sym sym;
	int operation;
};

struct Center {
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

struct ErrorEllipse {
	Center center;
	int major;
	int minor;
	int angle;
	int height;
};

struct Discort {
	Correlation correlation;
	ShipData shipData;
	LandData landData;
	TerminalData terminalData;
	FormulationData formulationData;
	ErrorEllipse errorEllipse;
	int platformDataCase;
};

//Oid
inline void from_json(const json& j, Oid& oid) {
	j.at("table").get_to(oid.table);
	j.at("row").get_to(oid.row);
}

//Rid
inline void from_json(const json& j, Rid& rid) {
	j.at("table").get_to(rid.table);
	j.at("row").get_to(rid.row);
}

//Correlation
inline void from_json(const json& j, Correlation& correlation) {
	j.at("oid").get_to(correlation.oid);
	j.at("rid").get_to(correlation.rid);
	j.at("status").get_to(correlation.status);
	j.at("content").get_to(correlation.content);
	j.at("highInterest").get_to(correlation.highInterest);
	j.at("isOwnship").get_to(correlation.isOwnship);
}

//ShipData
inline void from_json(const json& j, ShipData& shipData) {
	j.at("flag").get_to(shipData.flag);
	j.at("sconum").get_to(shipData.sconum);
	j.at("vessel").get_to(shipData.vessel);
	j.at("srVessel").get_to(shipData.srVessel);
	j.at("mmsi").get_to(shipData.mmsi);
	j.at("srMmsi").get_to(shipData.srMmsi);
	j.at("imo").get_to(shipData.imo);
	j.at("srImo").get_to(shipData.srImo);
	j.at("route").get_to(shipData.route);
	j.at("length").get_to(shipData.length);
	j.at("width").get_to(shipData.width);
	j.at("draught").get_to(shipData.draught);
	j.at("callsign").get_to(shipData.callsign);
	j.at("srCallsign").get_to(shipData.srCallsign);
}

//LandData
inline void from_json(const json& j, LandData& landData) {
	j.at("pinNumber").get_to(landData.pinNumber);
	j.at("beNumber").get_to(landData.beNumber);
	j.at("facility").get_to(landData.facility);
	j.at("platform").get_to(landData.platform);
	j.at("nickname").get_to(landData.nickname);
}

//TerminalData
inline void from_json(const json& j, TerminalData& terminalData) {
	j.at("terminal").get_to(terminalData.terminal);
	j.at("trackId").get_to(terminalData.trackId);
	j.at("altId").get_to(terminalData.altId);
}

//Lob
inline void from_json(const json& j, Lob& lob) {
	j.at("angle").get_to(lob.angle);
	j.at("error").get_to(lob.error);
}

//Sym
inline void from_json(const json& j, Sym& sym) {
	j.at("index").get_to(sym.index);
	j.at("hp").get_to(sym.hp);
	j.at("mg").get_to(sym.mg);
	j.at("ma").get_to(sym.ma);
	j.at("ttr").get_to(sym.ttr);
	j.at("j").get_to(sym.j);
	j.at("uj").get_to(sym.uj);
}

//FormulationData
inline void from_json(const json& j, FormulationData& formulationData) {
	j.at("sensorId").get_to(formulationData.sensorId);
	j.at("systemId").get_to(formulationData.systemId);
	j.at("collectorType").get_to(formulationData.collectorType);
	j.at("lob").get_to(formulationData.lob);
	j.at("sym").get_to(formulationData.sym);
	j.at("operation").get_to(formulationData.operation);
}

//Center
inline void from_json(const json& j, Center& center) {
	j.at("latitude").get_to(center.latitude);
	j.at("longitude").get_to(center.longitude);
	j.at("hae").get_to(center.hae);
	j.at("circularError").get_to(center.circularError);
	j.at("linearError").get_to(center.linearError);
	j.at("course").get_to(center.course);
	j.at("speed").get_to(center.speed);
	j.at("mslAltitude").get_to(center.mslAltitude);
	j.at("ecefData").get_to(center.ecefData);
	j.at("pntStatus").get_to(center.pntStatus);
	j.at("pitchDegrees").get_to(center.pitchDegrees);
	j.at("rollDegrees").get_to(center.rollDegrees);
}

//ErrorEllipse
inline void from_json(const json& j, ErrorEllipse& errorEllipse) {
	j.at("center").get_to(errorEllipse.center);
	j.at("major").get_to(errorEllipse.major);
	j.at("minor").get_to(errorEllipse.minor);
	j.at("angle").get_to(errorEllipse.angle);
	j.at("height").get_to(errorEllipse.height);
}

//Discort
inline void from_json(const json& j, Discort& discort) {
	j.at("correlation").get_to(discort.correlation);
	j.at("shipData").get_to(discort.shipData);
	j.at("landData").get_to(discort.landData);
	j.at("terminalData").get_to(discort.terminalData);
	j.at("formulationData").get_to(discort.formulationData);
	j.at("errorEllipse").get_to(discort.errorEllipse);
	j.at("platformDataCase").get_to(discort.platformDataCase);
}

#endif // DISCORT_HPP