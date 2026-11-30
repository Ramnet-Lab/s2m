#ifndef ELINTINFO_HPP
#define ELINTINFO_HPP

#include <json/json.hpp>

using json = nlohmann::json;


struct TimeFirstSeen {
	int seconds;
	int nanos;
};

struct TimeLastSeen {
	int seconds;
	int nanos;
};

struct MispeFeatureVector {
	int pulseCount;
	int sampleWindow;
};

struct DfData {
	int lineOfBearing;
	int platformAltitude;
	int platformHeading;
	int platformLatitude;
	int platformLongitude;
	int platformPitch;
	int platformRoll;
};

struct GeoLocation {
	int latitude;
	int longitude;
	int altitude;
	int semiMajorAxis;
	int semiMinorAxis;
	int orientation;
};

struct Deviation {
	int minFreq;
	int maxFreq;
	int minPri;
	int maxPri;
	int minPw;
	int maxPw;
	int priClock;
	int avgSlope;
	int minSlope;
	int maxSlope;
};

struct ModulationOnPulse {
	int mopType;
	int avgSlope;
	int minSlope;
	int maxSlope;
};

struct ElintInfo {
	int emitterNumber;
	int amplitude;
	int beamwidth;
	int avgGri;
	int parentEmitter;
	int priType;
	int avgPulseWidth;
	int avgRf;
	bool scanFlagsValid;
	int rfType;
	int reportType;
	int scanPeriod;
	int pulseCount;
	int trainCount;
	TimeFirstSeen timeFirstSeen;
	TimeLastSeen timeLastSeen;
	MispeFeatureVector mispeFeatureVector;
	DfData dfData;
	GeoLocation geoLocation;
	Deviation deviation;
	ModulationOnPulse modulationOnPulse;
};

//TimeFirstSeen
inline void from_json(const json& j, TimeFirstSeen& timeFirstSeen) {
	j.at("seconds").get_to(timeFirstSeen.seconds);
	j.at("nanos").get_to(timeFirstSeen.nanos);
}

//TimeLastSeen
inline void from_json(const json& j, TimeLastSeen& timeLastSeen) {
	j.at("seconds").get_to(timeLastSeen.seconds);
	j.at("nanos").get_to(timeLastSeen.nanos);
}

//MispeFeatureVector
inline void from_json(const json& j, MispeFeatureVector& mispeFeatureVector) {
	j.at("pulseCount").get_to(mispeFeatureVector.pulseCount);
	j.at("sampleWindow").get_to(mispeFeatureVector.sampleWindow);
}

//DfData
inline void from_json(const json& j, DfData& dfData) {
	j.at("lineOfBearing").get_to(dfData.lineOfBearing);
	j.at("platformAltitude").get_to(dfData.platformAltitude);
	j.at("platformHeading").get_to(dfData.platformHeading);
	j.at("platformLatitude").get_to(dfData.platformLatitude);
	j.at("platformLongitude").get_to(dfData.platformLongitude);
	j.at("platformPitch").get_to(dfData.platformPitch);
	j.at("platformRoll").get_to(dfData.platformRoll);
}

//GeoLocation
inline void from_json(const json& j, GeoLocation& geoLocation) {
	j.at("latitude").get_to(geoLocation.latitude);
	j.at("longitude").get_to(geoLocation.longitude);
	j.at("altitude").get_to(geoLocation.altitude);
	j.at("semiMajorAxis").get_to(geoLocation.semiMajorAxis);
	j.at("semiMinorAxis").get_to(geoLocation.semiMinorAxis);
	j.at("orientation").get_to(geoLocation.orientation);
}

//Deviation
inline void from_json(const json& j, Deviation& deviation) {
	j.at("minFreq").get_to(deviation.minFreq);
	j.at("maxFreq").get_to(deviation.maxFreq);
	j.at("minPri").get_to(deviation.minPri);
	j.at("maxPri").get_to(deviation.maxPri);
	j.at("minPw").get_to(deviation.minPw);
	j.at("maxPw").get_to(deviation.maxPw);
	j.at("priClock").get_to(deviation.priClock);
	j.at("avgSlope").get_to(deviation.avgSlope);
	j.at("minSlope").get_to(deviation.minSlope);
	j.at("maxSlope").get_to(deviation.maxSlope);
}

//ModulationOnPulse
inline void from_json(const json& j, ModulationOnPulse& modulationOnPulse) {
	j.at("mopType").get_to(modulationOnPulse.mopType);
	j.at("avgSlope").get_to(modulationOnPulse.avgSlope);
	j.at("minSlope").get_to(modulationOnPulse.minSlope);
	j.at("maxSlope").get_to(modulationOnPulse.maxSlope);
}

//ElintInfo
inline void from_json(const json& j, ElintInfo& elintInfo) {
	j.at("emitterNumber").get_to(elintInfo.emitterNumber);
	j.at("amplitude").get_to(elintInfo.amplitude);
	j.at("beamwidth").get_to(elintInfo.beamwidth);
	j.at("avgGri").get_to(elintInfo.avgGri);
	j.at("parentEmitter").get_to(elintInfo.parentEmitter);
	j.at("priType").get_to(elintInfo.priType);
	j.at("avgPulseWidth").get_to(elintInfo.avgPulseWidth);
	j.at("avgRf").get_to(elintInfo.avgRf);
	j.at("scanFlagsValid").get_to(elintInfo.scanFlagsValid);
	j.at("rfType").get_to(elintInfo.rfType);
	j.at("reportType").get_to(elintInfo.reportType);
	j.at("scanPeriod").get_to(elintInfo.scanPeriod);
	j.at("pulseCount").get_to(elintInfo.pulseCount);
	j.at("trainCount").get_to(elintInfo.trainCount);
	j.at("timeFirstSeen").get_to(elintInfo.timeFirstSeen);
	j.at("timeLastSeen").get_to(elintInfo.timeLastSeen);
	j.at("mispeFeatureVector").get_to(elintInfo.mispeFeatureVector);
	j.at("dfData").get_to(elintInfo.dfData);
	j.at("geoLocation").get_to(elintInfo.geoLocation);
	j.at("deviation").get_to(elintInfo.deviation);
	j.at("modulationOnPulse").get_to(elintInfo.modulationOnPulse);
}

#endif // ELINTINFO_HPP