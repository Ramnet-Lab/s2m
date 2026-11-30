#ifndef OBSERVATIONTIME_HPP
#define OBSERVATIONTIME_HPP

#include <json/json.hpp>

using json = nlohmann::json;


struct ObservationTime {
	int year;
	int month;
	int day;
	int hour;
	int minute;
	int second;
};

//ObservationTime
inline void from_json(const json& j, ObservationTime& observationTime) {
	j.at("year").get_to(observationTime.year);
	j.at("month").get_to(observationTime.month);
	j.at("day").get_to(observationTime.day);
	j.at("hour").get_to(observationTime.hour);
	j.at("minute").get_to(observationTime.minute);
	j.at("second").get_to(observationTime.second);
}

#endif // OBSERVATIONTIME_HPP