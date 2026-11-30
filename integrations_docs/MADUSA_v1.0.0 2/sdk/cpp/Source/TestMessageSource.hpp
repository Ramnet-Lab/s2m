/*
Public declarations of Sample Data for the Medusa 3 SDK C++ library.
This header is installed/exposed as part of the library's public API.
*/

#ifndef MEDUSACLIENTDATASAMPLES_HPP
#define MEDUSACLIENTDATASAMPLES_HPP

#pragma once

// Standard Libs
#include <string>
#include <map>
#include <cstdlib>
#include <json/json.hpp>
#include <chrono>
#include <string>
#include <ctime>
#include <iomanip>
#include <iostream>
#include <sstream>

namespace MedusaClientTestMessageSource
{
    /*********Sample Tracks **************/
    // Track object, containing full sample fields.
    const std::string sample_track_one_as_str = R"(
    [
        {
            "Track": {
            "AcousticInfo": null,
            "Actions": null,
            "BansheeInfo": null,
            "CbrnInfo": null,
            "CorrelationInfo": null,
            "Discort": null,
            "ElintInfo": null,
            "Emergency": null,
            "ImageData": [],
            "IntelInfo": null,
            "ModesCodes": null,
            "Parametric": null,
            "Point": {
                "circularError": 64.1597728729248,
                "course": 146.60003662109375,
                "ecefData": {
                    "xPosition": 1484481.5643008878,
                    "xVelocity": -11.843920490262597,
                    "yPosition": -4468701.503371563,
                    "yVelocity": -26.08469341783232,
                    "zPosition": 4331709.578967341,
                    "zVelocity": 14.556462378637049
                },
                "hae": 381.23682022094727,
                "latitude": 42.6113882605449,
                "linearError": 110.37911987304688,
                "longitude": -71.62375608892215,
                "mslAltitude": 409.8141174316406,
                "speed": 20.08928680419922
            },
            "RadarInfo": null,
            "SpaceInfo": null,
            "SupplementalSa": null,
            "ThreatInfo": [],
            "trackIdentity": { "environment": 1, "identity": 6 },
            "trackIndicators": { "trackQuality": 7 }
            },
            "aliases": [
            {
                "domain": "Operator",
                "field": "Callsign",
                "id": "SDK Track 1"
            }
            ]
        }
    ]
    )";

    // Track object, mirroring the structure of getSampleTrack, but populated with different, plausible values
    const std::string sample_track_two_as_str = R"(
    [
        {
            "Track": {
            "AcousticInfo": null,
            "Actions": null,
            "BansheeInfo": null,
            "CbrnInfo": null,
            "CorrelationInfo": null,
            "Discort": null,
            "ElintInfo": null,
            "Emergency": null,
            "ImageData": [],
            "IntelInfo": null,
            "ModesCodes": null,
            "Parametric": null,
            "Point": {
                "CircularError": null,
                "Course": null,
                "EcefData": null,
                "Hae": null,
                "Latitude": 42.57630982353951,
                "LinearError": null,
                "Longitude": -71.61005462499749,
                "MslAltitude": null,
                "PitchDegrees": null,
                "PntStatus": null,
                "RollDegrees": null,
                "Speed": 5.5
            },
            "RadarInfo": null,
            "SpaceInfo": null,
            "SupplementalSa": null,
            "ThreatInfo": [],
            "TrackIdentity": null,
            "TrackIndicators": null
            },
            "aliases": [
            {
                "domain": "Operator",
                "field": "Callsign",
                "id": "SDK Track 2"
            }
            ]
        }
    ]
    )";

    // Track object, Sample used by Medusa Client Manager Team
    const std::string sample_track_three_as_str = R"(
    [
        {
            "Track": {
            "AcousticInfo": null,
            "Actions": null,
            "BansheeInfo": null,
            "CbrnInfo": null,
            "CorrelationInfo": null,
            "Discort": null,
            "ElintInfo": null,
            "Emergency": null,
            "ImageData": [],
            "IntelInfo": null,
            "ModesCodes": null,
            "Parametric": null,
            "Point": {
                "circularError": 64.1597728729248,
                "course": 146.60003662109375,
                "ecefData": {
                    "xPosition": 1484481.5643008878,
                    "xVelocity": -11.843920490262597,
                    "yPosition": -4468701.503371563,
                    "yVelocity": -26.08469341783232,
                    "zPosition": 4331709.578967341,
                    "zVelocity": 14.556462378637049
                },
                "hae": 381.23682022094727,
                "latitude": 42.6113882605449,
                "linearError": 110.37911987304688,
                "longitude": -71.62375608892215,
                "mslAltitude": 409.8141174316406,
                "speed": 20.089
            },
            "RadarInfo": null,
            "SpaceInfo": null,
            "SupplementalSa": null,
            "ThreatInfo": [],
            "TrackIdentity": null,
            "TrackIndicators": null
            },
            "aliases": [
                {
                    "domain": "Operator",
                    "field": "Callsign",
                    "id": "SDK Track 3"
                }
            ]
        }
    ]
    )";

    // Minimal Track that only includes trackIdentity.environment and trackIdentity.identity. All other fields are omitted from payload.
    const std::string sample_minimal_track_as_str = R"(
        [
            { 
                "Track":
                {
                    "TrackIdentity": {
                        "environment": 3,
                        "identity": 2
                    },
                    "Point": {
                        "circularError": 64.1597,
                        "course": 146.60003,
                        "ecefData": null,
                        "hae": 381.23682022094727,
                        "latitude": 42.6113882605449,
                        "linearError": 0,
                        "longitude": -71.62375608892215,
                        "mslAltitude": 0,
                        "speed": 0
                    }
                },
                "aliases":
                [
                    { 
                        "domain":"Operator",
                        "field":"Callsign",
                        "id":"SDK Track Min"
                    }
                ]
            }
        ]
    )";
    /*********End Sample Tracks **************/

    /*********Sample Devices******************/
    const std::string sample_device_one_as_str = R"(
        [
            {
                "equipment": {
                    "recordInfo": {
                        "oid": {
                            "table": 0,
                            "row": 0
                        },
                        "lastInfo": {
                            "seconds": 1,
                            "nanos": 0
                        },
                        "recordStatus": 0,
                        "countryCode": "string",
                        "allegiance": "string",
                        "name": "client_1",
                        "opStatus": "Operational",
                        "function": "string",
                        "point": {
                            "latitude": 42.57630982353951,
                            "longitude": -71.61005462499749,
                            "hae": 0,
                            "circularError": 0,
                            "linearError": 0,
                            "course": 0,
                            "speed": 0,
                            "mslAltitude": 0,
                            "ecefData": {
                                "xPosition": 0,
                                "yPosition": 0,
                                "zPosition": 0,
                                "xVelocity": 0,
                                "yVelocity": 0,
                                "zVelocity": 0,
                                "xPositionError": 0,
                                "yPositionError": 0,
                                "zPositionError": 0,
                                "xVelocityError": 0,
                                "yVelocityError": 0,
                                "zVelocityError": 0
                            },
                            "pntStatus": {
                                "gdop": 0,
                                "fom": 0,
                                "tfom": 0,
                                "gnssSatellitesUsed": 0,
                                "gnssReceiverLocked": true,
                                "pitchAngleStdDev": 0,
                                "rollAngleStdDev": 0,
                                "trueHdgAngleStdDev": 0,
                                "detailedGnssReceiverStatus": {
                                    "jammerDetected": true,
                                    "imuCommunicationFail": true,
                                    "headingStatus": 0
                                },
                                "gpsStatus": {
                                    "systemTimeSource": true,
                                    "imuBitFail": true,
                                    "gpsBitFail": true,
                                    "systemMode": 0,
                                    "navQuality": 0
                                },
                                "navAidingSource": 0
                            },
                            "pitchDegrees": 0,
                            "rollDegrees": 0
                        }
                    },
                    "equipmentNumber": 1
                },
                "actions": {}
            }
        ]
    )";

    const std::string sample_device_two_as_str = R"(
        [
            {
                 "equipment": {
                    "recordInfo": {
                        "oid": {
                            "table": 0,
                            "row": 0
                        },
                        "lastInfo": {
                            "seconds": 2,
                            "nanos": 0
                        },
                        "recordStatus": 0,
                        "countryCode": "string",
                        "allegiance": "string",
                        "name": "client_2",
                        "opStatus": "Operational",
                        "function": "string",
                        "point": {
                            "latitude": 42.57630982353951,
                            "longitude": -71.61005462499749,
                            "hae": 0,
                            "circularError": 0,
                            "linearError": 0,
                            "course": 0,
                            "speed": 0,
                            "mslAltitude": 0,
                            "ecefData": {
                                "xPosition": 0,
                                "yPosition": 0,
                                "zPosition": 0,
                                "xVelocity": 0,
                                "yVelocity": 0,
                                "zVelocity": 0,
                                "xPositionError": 0,
                                "yPositionError": 0,
                                "zPositionError": 0,
                                "xVelocityError": 0,
                                "yVelocityError": 0,
                                "zVelocityError": 0
                            },
                            "pntStatus": {
                                "gdop": 0,
                                "fom": 0,
                                "tfom": 0,
                                "gnssSatellitesUsed": 0,
                                "gnssReceiverLocked": true,
                                "pitchAngleStdDev": 0,
                                "rollAngleStdDev": 0,
                                "trueHdgAngleStdDev": 0,
                                "detailedGnssReceiverStatus": {
                                    "jammerDetected": true,
                                    "imuCommunicationFail": true,
                                    "headingStatus": 0
                                },
                                "gpsStatus": {
                                    "systemTimeSource": true,
                                    "imuBitFail": true,
                                    "gpsBitFail": true,
                                    "systemMode": 0,
                                    "navQuality": 0
                                },
                                "navAidingSource": 0
                            },
                            "pitchDegrees": 0,
                            "rollDegrees": 0
                        }
                    },
                    "equipmentNumber": 2
                },
                "actions": {}
            }
        ]
    )";

    const std::string sample_device_three_as_str = R"(
        [
            {
                 "equipment": {
                    "recordInfo": {
                        "oid": {
                            "table": 0,
                            "row": 0
                        },
                        "lastInfo": {
                            "seconds": 2,
                            "nanos": 0
                        },
                        "recordStatus": 0,
                        "countryCode": "string",
                        "allegiance": "string",
                        "name": "client_3",
                        "opStatus": "Operational",
                        "function": "string",
                        "point": {
                            "latitude": 42.57630982353952,
                            "longitude": -71.61005462499750,
                            "hae": 0,
                            "circularError": 0,
                            "linearError": 0,
                            "course": 0,
                            "speed": 0,
                            "mslAltitude": 0,
                            "ecefData": {
                                "xPosition": 0,
                                "yPosition": 0,
                                "zPosition": 0,
                                "xVelocity": 0,
                                "yVelocity": 0,
                                "zVelocity": 0,
                                "xPositionError": 0,
                                "yPositionError": 0,
                                "zPositionError": 0,
                                "xVelocityError": 0,
                                "yVelocityError": 0,
                                "zVelocityError": 0
                            },
                            "pntStatus": {
                                "gdop": 0,
                                "fom": 0,
                                "tfom": 0,
                                "gnssSatellitesUsed": 0,
                                "gnssReceiverLocked": true,
                                "pitchAngleStdDev": 0,
                                "rollAngleStdDev": 0,
                                "trueHdgAngleStdDev": 0,
                                "detailedGnssReceiverStatus": {
                                    "jammerDetected": true,
                                    "imuCommunicationFail": true,
                                    "headingStatus": 0
                                },
                                "gpsStatus": {
                                    "systemTimeSource": true,
                                    "imuBitFail": true,
                                    "gpsBitFail": true,
                                    "systemMode": 0,
                                    "navQuality": 0
                                },
                                "navAidingSource": 0
                            },
                            "pitchDegrees": 0,
                            "rollDegrees": 0
                        }
                    },
                    "equipmentNumber": 3
                },
                "actions": {}
            }
        ]
    )";

    const std::string sample_minimal_device_as_str = R"(
        [
            {
                "equipment": {
                    "recordInfo": {},
                    "equipmentNumber": 4
                },
                "actions": {}
            }
        ]
    )";

    const std::string sample_raw_ninja_device_as_str = R"()";
    
    /*********End Sample Devices******************/

    /***************HELPER FUNCTIONS**************/

    /**
     * @brief Get the Sample Tracks map
     *
     * @return std::map<int, std::string> the map of sample Tracks
     */
    inline std::map<int, std::string> getSampleTracks()
    {
        std::map<int, std::string> sample_tracks_map;

        sample_tracks_map[1] = nlohmann::json::parse(sample_track_one_as_str).dump();
        sample_tracks_map[2] = nlohmann::json::parse(sample_track_two_as_str).dump();
        sample_tracks_map[3] = nlohmann::json::parse(sample_track_three_as_str).dump();
        sample_tracks_map[4] = nlohmann::json::parse(sample_minimal_track_as_str).dump();
        // std::cout << "sample track[]: " << sample_tracks_map[1];

        return sample_tracks_map;
    }

    /**
     * @brief Get a Sample Track at a given key
     *
     * @param key integer key for value in map, optional - default value of 1
     * @return std::string JSON Track object
     */
    inline std::string getTrackAt(int key=1)
    {
        return getSampleTracks()[key];
    }

    /**
     * @brief Get the Sample Devices map
     *
     * @return std::map<int, std::string> the map of sample Devices
     */
    inline std::map<int, std::string> getSampleDevices()
    {
        std::map<int, std::string> sample_devices_map;

        sample_devices_map[1] = nlohmann::json::parse(sample_device_one_as_str).dump();
        sample_devices_map[2] = nlohmann::json::parse(sample_device_two_as_str).dump();
        sample_devices_map[3] = nlohmann::json::parse(sample_device_three_as_str).dump();
        sample_devices_map[4] = nlohmann::json::parse(sample_minimal_device_as_str).dump();
        // std::cout << "sample device[]: " << sample_devices_map[1];

        return sample_devices_map;
    }

    /**
     * @brief Get a Sample Device at a given key
     *
     * @param key integer key for value in map, optional - default value of 1
     * @return std::string JSON Device object
     */
    inline std::string getDeviceAt(int key=1)
    {
        return getSampleDevices()[key];
    }
}

#endif // MEDUSACLIENTDATASAMPLES_HPP