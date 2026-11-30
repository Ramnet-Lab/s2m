#ifndef AISDATA_HPP
#define AISDATA_HPP

#include <string>
#include <json/json.hpp>

using json = nlohmann::json;

struct AisData {
	int aisIndex;
	int mmsiNumber;
	bool stale;
	int range;
	int bearing;
	int timestamp;
	int navigationStatus;
	bool cogValidity;
	int courseOverGround;
	bool sogValidity;
	int speedOverGround;
	bool rotValidity;
	int rateOfTurn;
	bool latLongValidity;
	int longitude;
	int latitude;
	int positionAccuracy;
	bool headingValidity;
	int trueHeading;
	int vesselLength;
	int vesselWidth;
	int imoNumber;
	std::string callSign;
	std::string name;
	int shipAndCargoType;
	int fixingDevice;
	bool etaValidity;
	int etaMonth;
	int etaDay;
	int etaHour;
	int etaMinute;
	bool draughtValidity;
	int staticDraught;
	std::string destination;
	int aisType;
	int raim;
	int radio;
	int aisVersion;
	std::string collectionType;
	std::string flag;
	std::string flagShortCode;
	std::string maneuver;
	std::string c; //json field is "class"
	std::string generalClassification;
	int grossTonnage;
	std::string individualClassification;
	std::string lifeboats;
};

//AisData
inline void from_json(const json& j, AisData& aisData) {
	j.at("aisIndex").get_to(aisData.aisIndex);
	j.at("mmsiNumber").get_to(aisData.mmsiNumber);
	j.at("stale").get_to(aisData.stale);
	j.at("range").get_to(aisData.range);
	j.at("bearing").get_to(aisData.bearing);
	j.at("timestamp").get_to(aisData.timestamp);
	j.at("navigationStatus").get_to(aisData.navigationStatus);
	j.at("cogValidity").get_to(aisData.cogValidity);
	j.at("courseOverGround").get_to(aisData.courseOverGround);
	j.at("sogValidity").get_to(aisData.sogValidity);
	j.at("speedOverGround").get_to(aisData.speedOverGround);
	j.at("rotValidity").get_to(aisData.rotValidity);
	j.at("rateOfTurn").get_to(aisData.rateOfTurn);
	j.at("latLongValidity").get_to(aisData.latLongValidity);
	j.at("longitude").get_to(aisData.longitude);
	j.at("latitude").get_to(aisData.latitude);
	j.at("positionAccuracy").get_to(aisData.positionAccuracy);
	j.at("headingValidity").get_to(aisData.headingValidity);
	j.at("trueHeading").get_to(aisData.trueHeading);
	j.at("vesselLength").get_to(aisData.vesselLength);
	j.at("vesselWidth").get_to(aisData.vesselWidth);
	j.at("imoNumber").get_to(aisData.imoNumber);
	j.at("callSign").get_to(aisData.callSign);
	j.at("name").get_to(aisData.name);
	j.at("shipAndCargoType").get_to(aisData.shipAndCargoType);
	j.at("fixingDevice").get_to(aisData.fixingDevice);
	j.at("etaValidity").get_to(aisData.etaValidity);
	j.at("etaMonth").get_to(aisData.etaMonth);
	j.at("etaDay").get_to(aisData.etaDay);
	j.at("etaHour").get_to(aisData.etaHour);
	j.at("etaMinute").get_to(aisData.etaMinute);
	j.at("draughtValidity").get_to(aisData.draughtValidity);
	j.at("staticDraught").get_to(aisData.staticDraught);
	j.at("destination").get_to(aisData.destination);
	j.at("aisType").get_to(aisData.aisType);
	j.at("raim").get_to(aisData.raim);
	j.at("radio").get_to(aisData.radio);
	j.at("aisVersion").get_to(aisData.aisVersion);
	j.at("collectionType").get_to(aisData.collectionType);
	j.at("flag").get_to(aisData.flag);
	j.at("flagShortCode").get_to(aisData.flagShortCode);
	j.at("maneuver").get_to(aisData.maneuver);
	j.at("class").get_to(aisData.c);
	j.at("generalClassification").get_to(aisData.generalClassification);
	j.at("grossTonnage").get_to(aisData.grossTonnage);
	j.at("individualClassification").get_to(aisData.individualClassification);
	j.at("lifeboats").get_to(aisData.lifeboats);
}

#endif // AISDATA_HPP