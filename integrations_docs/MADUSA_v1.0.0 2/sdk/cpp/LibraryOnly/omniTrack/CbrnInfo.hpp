#ifndef CBRNINFO_HPP
#define CBRNINFO_HPP

#include <string>
#include <json/json.hpp>

using json = nlohmann::json;


struct ChemicalData {
	std::string source;
};

struct BiologicalData {
	std::string source;
};

struct RadiologicalData {
	std::string source;
};

struct CbrnInfo {
	ChemicalData chemicalData;
	BiologicalData biologicalData;
	RadiologicalData radiologicalData;
	int detectionTypeCase;
};

//ChemicalData
inline void from_json(const json& j, ChemicalData& chemicalData) {
	j.at("source").get_to(chemicalData.source);
}

//BiologicalData
inline void from_json(const json& j, BiologicalData& biologicalData) {
	j.at("source").get_to(biologicalData.source);
}

//RadiologicalData
inline void from_json(const json& j, RadiologicalData& radiologicalData) {
	j.at("source").get_to(radiologicalData.source);
}

//CbrnInfo
inline void from_json(const json& j, CbrnInfo& cbrnInfo) {
	j.at("chemicalData").get_to(cbrnInfo.chemicalData);
	j.at("biologicalData").get_to(cbrnInfo.biologicalData);
	j.at("radiologicalData").get_to(cbrnInfo.radiologicalData);
	j.at("detectionTypeCase").get_to(cbrnInfo.detectionTypeCase);
}

#endif // CBRNINFO_HPP