#ifndef Parametric_HPP
#define Parametric_HPP

#include <string>
#include <json/json.hpp>

using json = nlohmann::json;


struct Fix {};

struct AreaOfProbability {
	int squareCircle;
	int majorAxis;
	int minorAxis;
	int axisOrientation;
};

struct OriginOfBearing {
	std::string domain;
	std::string field;
	std::string networkName;
	std::string id;
};

struct LineOfBearing {
	int bearing;
	OriginOfBearing originOfBearing;
	int accuracyDegrees;
	int typeOfBearing;
	int elevationAngle;
	int sectorWidth;

};

struct Frequency {
	int frequencyHertz;
	int multiplier;
};

struct Upper {
	int frequencyHertz;
	int multiplier;
};

struct Lower {
	int frequencyHertz;
	int multiplier;
};

struct Range {
	Upper upper;
	Lower lower;
};

struct ObservationTimeParametric {
	int hour;
	int minute;
	int second;
	int milliSecond;
};

struct NationalityAliance {
	std::string dfiduiReference;
	int indexValue;
};

struct NationalityAliance1 {
	std::string dfiduiReference;
	int indexValue;
};

struct EmitterFunction {
	std::string dfiduiReference;
	int indexValue;
};

struct Emitter {
	int pulseRepetitionFrequency;
	int pulseRepetitionInterval;
	int pulseWidth;
	int jitter;
	int scan;
	int primaryAntennaScanRate;
	int primaryAntennaScanPeriod;
	int secondaryAntennaScanRate;
	int polarization;
	int jammerReceivedSignalLevel;
	EmitterFunction emitterFunction;
	int modulation;
	bool uniqueEmitterIndicator;
	int broadClassification;
	int amplifyingCharacteristics;
	bool agileEmitter;
	int esLockOn;
};

struct Parametric {
	Fix fix;
	AreaOfProbability areaOfProbability;
	LineOfBearing lineOfBearing;
	Frequency frequency;
	Range range;
	std::string emitterNumberOctal;
	int emitterConfidence;
	int warTimeMode;
	int platformConfidence;
	ObservationTimeParametric observationTimeParametric;
	NationalityAliance nationalityAliance;
	NationalityAliance1 nationalityAliance1;
	int localDiscreteIdentifier;
	std::string observedCallsign;
	Emitter emitter;
	int threat;
	int source;
	bool ewacResponseIndicator;
	int reportTypeCase;
	int frequencyTypeCase;
};

//Fix
inline void from_json(const json& j, Fix& fix) {
}

//AreaOfProbability
inline void from_json(const json& j, AreaOfProbability& areaOfProbability) {
	j.at("squareCircle").get_to(areaOfProbability.squareCircle);
	j.at("majorAxis").get_to(areaOfProbability.majorAxis);
	j.at("minorAxis").get_to(areaOfProbability.minorAxis);
	j.at("axisOrientation").get_to(areaOfProbability.axisOrientation);
}

//OriginOfBearing
inline void from_json(const json& j, OriginOfBearing& originOfBearing) {
	j.at("domain").get_to(originOfBearing.domain);
	j.at("field").get_to(originOfBearing.field);
	j.at("networkName").get_to(originOfBearing.networkName);
	j.at("id").get_to(originOfBearing.id);
}

//LineOfBearing
inline void from_json(const json& j, LineOfBearing& lineOfBearing) {
	j.at("bearing").get_to(lineOfBearing.bearing);
	j.at("originOfBearing").get_to(lineOfBearing.originOfBearing);
	j.at("accuracyDegrees").get_to(lineOfBearing.accuracyDegrees);
	j.at("typeOfBearing").get_to(lineOfBearing.typeOfBearing);
	j.at("elevationAngle").get_to(lineOfBearing.elevationAngle);
	j.at("sectorWidth").get_to(lineOfBearing.sectorWidth);
}

//Frequency
inline void from_json(const json& j, Frequency& frequency) {
	j.at("frequencyHertz").get_to(frequency.frequencyHertz);
	j.at("multiplier").get_to(frequency.multiplier);
}

//Upper
inline void from_json(const json& j, Upper& upper) {
	j.at("frequencyHertz").get_to(upper.frequencyHertz);
	j.at("multiplier").get_to(upper.multiplier);
}

//Lower
inline void from_json(const json& j, Lower& lower) {
	j.at("frequencyHertz").get_to(lower.frequencyHertz);
	j.at("multiplier").get_to(lower.multiplier);
}

//Range
inline void from_json(const json& j, Range& range) {
	j.at("upper").get_to(range.upper);
	j.at("lower").get_to(range.lower);
}

//ObservationTimeParametric
inline void from_json(const json& j, ObservationTimeParametric& observationTimeParametric) {
	j.at("hour").get_to(observationTimeParametric.hour);
	j.at("minute").get_to(observationTimeParametric.minute);
	j.at("second").get_to(observationTimeParametric.second);
	j.at("milliSecond").get_to(observationTimeParametric.milliSecond);
}

//NationalityAliance
inline void from_json(const json& j, NationalityAliance& nationalityAliance) {
	j.at("dfiduiReference").get_to(nationalityAliance.dfiduiReference);
	j.at("indexValue").get_to(nationalityAliance.indexValue);
}

//NationalityAliance1
inline void from_json(const json& j, NationalityAliance1& nationalityAliance1) {
	j.at("dfiduiReference").get_to(nationalityAliance1.dfiduiReference);
	j.at("indexValue").get_to(nationalityAliance1.indexValue);
}

//EmitterFunction
inline void from_json(const json& j, EmitterFunction& emitterFunction) {
	j.at("dfiduiReference").get_to(emitterFunction.dfiduiReference);
	j.at("indexValue").get_to(emitterFunction.indexValue);
}

//Emitter
inline void from_json(const json& j, Emitter& emitter) {
	j.at("pulseRepetitionFrequency").get_to(emitter.pulseRepetitionFrequency);
	j.at("pulseRepetitionInterval").get_to(emitter.pulseRepetitionInterval);
	j.at("pulseWidth").get_to(emitter.pulseWidth);
	j.at("jitter").get_to(emitter.jitter);
	j.at("scan").get_to(emitter.scan);
	j.at("primaryAntennaScanRate").get_to(emitter.primaryAntennaScanRate);
	j.at("primaryAntennaScanPeriod").get_to(emitter.primaryAntennaScanPeriod);
	j.at("secondaryAntennaScanRate").get_to(emitter.secondaryAntennaScanRate);
	j.at("polarization").get_to(emitter.polarization);
	j.at("jammerReceivedSignalLevel").get_to(emitter.jammerReceivedSignalLevel);
	j.at("emitterFunction").get_to(emitter.emitterFunction);
	j.at("modulation").get_to(emitter.modulation);
	j.at("uniqueEmitterIndicator").get_to(emitter.uniqueEmitterIndicator);
	j.at("broadClassification").get_to(emitter.broadClassification);
	j.at("amplifyingCharacteristics").get_to(emitter.amplifyingCharacteristics);
	j.at("agileEmitter").get_to(emitter.agileEmitter);
	j.at("esLockOn").get_to(emitter.esLockOn);
}

//Parametric
inline void from_json(const json& j, Parametric& parametric) {
	j.at("fix").get_to(parametric.fix);
	j.at("areaOfProbability").get_to(parametric.areaOfProbability);
	j.at("lineOfBearing").get_to(parametric.lineOfBearing);
	j.at("frequency").get_to(parametric.frequency);
	j.at("range").get_to(parametric.range);
	j.at("emitterNumberOctal").get_to(parametric.emitterNumberOctal);
	j.at("emitterConfidence").get_to(parametric.emitterConfidence);
	j.at("warTimeMode").get_to(parametric.warTimeMode);
	j.at("platformConfidence").get_to(parametric.platformConfidence);
	j.at("observationTime").get_to(parametric.observationTimeParametric);
	j.at("nationalityAliance").get_to(parametric.nationalityAliance);
	j.at("nationalityAliance1").get_to(parametric.nationalityAliance1);
	j.at("localDiscreteIdentifier").get_to(parametric.localDiscreteIdentifier);
	j.at("observedCallsign").get_to(parametric.observedCallsign);
	j.at("emitter").get_to(parametric.emitter);
	j.at("threat").get_to(parametric.threat);
	j.at("source").get_to(parametric.source);
	j.at("ewacResponseIndicator").get_to(parametric.ewacResponseIndicator);
	j.at("reportTypeCase").get_to(parametric.reportTypeCase);
	j.at("frequencyTypeCase").get_to(parametric.frequencyTypeCase);
}

#endif // Parametric_HPP