#ifndef INTELINFO_HPP
#define INTELINFO_HPP

#include <string>
#include "util/AisData.hpp"
#include "util/MmsiDtg.hpp"
#include "util/MidLocation.hpp"
#include "util/MidDtg.hpp"
#include "util/EcefData.hpp"
#include "util/PntStatus.hpp"
#include <json/json.hpp>

using json = nlohmann::json;


struct MidData {
	std::string mids;
	std::string appName;
	std::string domain;
	std::string contentLanguage;
	std::string ipAddress;
	std::string platformBrowser;
	std::string platformBrowserVersion;
	std::string platformCarrier;
	std::string platformDevice;
	std::string platformDeviceModel;
	std::string platformDeviceType;
	std::string platformOs;
	std::string platformOsVersion;
	std::string sourceType;
	std::string ua;
	std::string wifiBssid;
	std::string wifiSsid;
};

struct MmsiLocation {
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

struct VesselPassengers {
	int mmsi;
	std::string mid;
	MmsiLocation mmsiLocation;
	MmsiDtg mmsiDtg;
	MidLocation midLocation;
	MidDtg midDtg;
	int distance;
	int deltaSec;
};

struct IcaoLocation {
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

struct CorrelatedIcao {
	std::string icao;
	std::string mid;
	IcaoLocation icaoLocation;
	MmsiDtg mmsiDtg;
	MidLocation midLocation;
	MidDtg midDtg;
	int numEvents;
};

struct IntelInfo {
	AisData aisData;
	MidData midData;
	VesselPassengers vesselPassengers;
	CorrelatedIcao correlatedIcao;
};

//MidData
inline void from_json(const json& j, MidData& midData) {
	j.at("mids").get_to(midData.mids);
	j.at("appName").get_to(midData.appName);
	j.at("domain").get_to(midData.domain);
	j.at("contentLanguage").get_to(midData.contentLanguage);
	j.at("ipAddress").get_to(midData.ipAddress);
	j.at("platformBrowser").get_to(midData.platformBrowser);
	j.at("platformBrowserVersion").get_to(midData.platformBrowserVersion);
	j.at("platformCarrier").get_to(midData.platformCarrier);
	j.at("platformDevice").get_to(midData.platformDevice);
	j.at("platformDeviceModel").get_to(midData.platformDeviceModel);
	j.at("platformDeviceType").get_to(midData.platformDeviceType);
	j.at("platformOs").get_to(midData.platformOs);
	j.at("platformOsVersion").get_to(midData.platformOsVersion);
	j.at("sourceType").get_to(midData.sourceType);
	j.at("ua").get_to(midData.ua);
	j.at("wifiBssid").get_to(midData.wifiBssid);
	j.at("wifiSsid").get_to(midData.wifiSsid);
}

//MmsiLocation 
inline void from_json(const json& j, MmsiLocation& mmsiLocation) {
	j.at("latitude").get_to(mmsiLocation.latitude);
	j.at("longitude").get_to(mmsiLocation.longitude);
	j.at("hae").get_to(mmsiLocation.hae);
	j.at("circularError").get_to(mmsiLocation.circularError);
	j.at("linearError").get_to(mmsiLocation.linearError);
	j.at("course").get_to(mmsiLocation.course);
	j.at("speed").get_to(mmsiLocation.speed);
	j.at("mslAltitude").get_to(mmsiLocation.mslAltitude);
	j.at("ecefData").get_to(mmsiLocation.ecefData);
	j.at("pntStatus").get_to(mmsiLocation.pntStatus);
	j.at("pitchDegrees").get_to(mmsiLocation.pitchDegrees);
	j.at("rollDegrees").get_to(mmsiLocation.rollDegrees);
}

//VesselPassengers
inline void from_json(const json& j, VesselPassengers& vesselPassengers) {
	j.at("mmsi").get_to(vesselPassengers.mmsi);
	j.at("mid").get_to(vesselPassengers.mid);
	j.at("mmsiLocation").get_to(vesselPassengers.mmsiLocation);
	j.at("mmsiDtg").get_to(vesselPassengers.mmsiDtg);
	j.at("midLocation").get_to(vesselPassengers.midLocation);
	j.at("midDtg").get_to(vesselPassengers.midDtg);
	j.at("distance").get_to(vesselPassengers.distance);
	j.at("deltaSec").get_to(vesselPassengers.deltaSec);
}

//IcaoLocation
inline void from_json(const json& j, IcaoLocation& icaoLocation) {
	j.at("latitude").get_to(icaoLocation.latitude);
	j.at("longitude").get_to(icaoLocation.longitude);
	j.at("hae").get_to(icaoLocation.hae);
	j.at("circularError").get_to(icaoLocation.circularError);
	j.at("linearError").get_to(icaoLocation.linearError);
	j.at("course").get_to(icaoLocation.course);
	j.at("speed").get_to(icaoLocation.speed);
	j.at("mslAltitude").get_to(icaoLocation.mslAltitude);
	j.at("ecefData").get_to(icaoLocation.ecefData);
	j.at("pntStatus").get_to(icaoLocation.pntStatus);
	j.at("pitchDegrees").get_to(icaoLocation.pitchDegrees);
	j.at("rollDegrees").get_to(icaoLocation.rollDegrees);
}

//CorrelatedIcao
inline void from_json(const json& j, CorrelatedIcao& correlatedIcao) {
	j.at("icao").get_to(correlatedIcao.icao);
	j.at("mid").get_to(correlatedIcao.mid);
	j.at("icaoLocation").get_to(correlatedIcao.icaoLocation);
	j.at("mmsiDtg").get_to(correlatedIcao.mmsiDtg);
	j.at("midLocation").get_to(correlatedIcao.midLocation);
	j.at("midDtg").get_to(correlatedIcao.midDtg);
	j.at("numEvents").get_to(correlatedIcao.numEvents);
}

//IntelInfo
inline void from_json(const json& j, IntelInfo& intelInfo) {
	j.at("aisData").get_to(intelInfo.aisData);
	j.at("midData").get_to(intelInfo.midData);
	j.at("vesselPassengers").get_to(intelInfo.vesselPassengers);
	j.at("correlatedIcao").get_to(intelInfo.correlatedIcao);
}

#endif // INTELINFO_HPP