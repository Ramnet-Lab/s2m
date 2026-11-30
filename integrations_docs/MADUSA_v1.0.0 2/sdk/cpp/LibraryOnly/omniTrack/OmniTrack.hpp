#include <json/json.hpp>
#include "TrackIdentity.hpp"
#include "Point.hpp"
#include "TrackIndicators.hpp"
#include "ModesCodes.hpp"
#include "Discort.hpp"
#include "Emergency.hpp"
#include "Parametric.hpp"
#include "SupplementalSa.hpp"
#include "RadarInfo.hpp"
#include "CbrnInfo.hpp"
#include "SpaceInfo.hpp"
#include "CorrelationInfo.hpp"
#include "BansheeInfo.hpp"
#include "ElintInfo.hpp"
#include "AcousticInfo.hpp"
#include "IntelInfo.hpp"
#include "Actions.hpp"

using json = nlohmann::json;

struct OmniTrack {
    TrackIdentity trackIdentity;
    Point point;
    TrackIndicators trackIndicators;
    ModesCodes modesCodes;
    Discort discort;
    Emergency emergency;
    Parametric parametric;
    SupplementalSa supplementalSa;
    RadarInfo radarInfo;
    CbrnInfo cbrnInfo;
    SpaceInfo spaceInfo;
    CorrelationInfo correlationInfo;
    BansheeInfo bansheeInfo;
    ElintInfo elintInfo;
    AcousticInfo acousticInfo;
    IntelInfo intelInfo;
    Actions actions;
};

inline void from_json(const json& j, OmniTrack& o) {
    j.at("trackIdentity").get_to(o.trackIdentity);
    j.at("point").get_to(o.point);
    j.at("trackIndicators").get_to(o.trackIndicators);
    j.at("modesCodes").get_to(o.modesCodes);
    j.at("discort").get_to(o.discort);
    j.at("emergency").get_to(o.emergency);
    j.at("parametric").get_to(o.parametric);
    j.at("supplementalSa").get_to(o.supplementalSa);
    j.at("radarInfo").get_to(o.radarInfo);
    j.at("cbrnInfo").get_to(o.cbrnInfo);
    j.at("spaceInfo").get_to(o.spaceInfo);
    j.at("correlationInfo").get_to(o.correlationInfo);
    j.at("bansheeInfo").get_to(o.bansheeInfo);
    j.at("elintInfo").get_to(o.elintInfo);
    j.at("acousticInfo").get_to(o.acousticInfo);
    j.at("intelInfo").get_to(o.intelInfo);
    j.at("actions").get_to(o.actions);
}