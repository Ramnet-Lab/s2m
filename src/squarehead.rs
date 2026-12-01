//! SquareHead array server WebSocket API (sw 6.5.516): outbound commands and
//! inbound message parsing. Only the messages the translator uses are typed;
//! everything else parses to `Inbound::Other` and is still recorded raw.

use serde::Deserialize;
use serde_json::{Value, json};

pub fn list_detectors(id: u64) -> Value {
    json!({ "command": "ListDetectors", "id": id })
}

pub fn get_detector_position(id: u64, detector: &str) -> Value {
    json!({ "command": "GetDetectorPosition", "id": id, "detectorIdentifier": detector })
}

pub fn init_stream(id: u64, stream: &str, detector: &str, extra: Value) -> Value {
    let mut params = json!({ "detectorIdentifier": detector });
    if let (Some(p), Value::Object(e)) = (params.as_object_mut(), extra) {
        p.extend(e);
    }
    json!({
        "command": "InitStream",
        "id": id,
        "stream": stream,
        "streamId": format!("{stream}_{detector}"),
        "parameters": params,
    })
}

/// Streams subscribed per detector. The range model only with `range_estimate`:
/// it is about 10 full direction grids a second per detector.
pub fn detector_subscriptions(detector: &str, filtered: bool, range_estimate: bool, next_id: &mut impl FnMut() -> u64) -> Vec<Value> {
    let f = json!({ "filtered": filtered });
    let mut subs = vec![
        get_detector_position(next_id(), detector),
        init_stream(next_id(), "OnDetectorPosition", detector, json!({})),
        init_stream(next_id(), "OnDetectorOrientation", detector, json!({})),
        init_stream(next_id(), "CandidateAdded", detector, f.clone()),
        init_stream(next_id(), "CandidateUpdated", detector, f.clone()),
        init_stream(next_id(), "CandidateRemoved", detector, f),
    ];
    if range_estimate {
        // The array's range model (src/range.rs). Relative directions: the
        // arrays report pan 0, so "absolute" ones are not north-referenced,
        // and candidates carry the same relative angles to look up.
        subs.push(init_stream(
            next_id(),
            "DetectorRangeEstimate",
            detector,
            json!({ "type": "ProbabilitiesToDistances", "directionOptions": "RelativeDirections" }),
        ));
    }
    subs
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub candidate_identifier: String,
    pub detector_identifier: String,
    pub time_stamp: String,
    pub absolute_azimuth: f64,
    pub absolute_elevation: f64,
    pub relative_azimuth: f64,
    pub relative_elevation: f64,
    pub confidence: f64,
    /// Present on CandidateAdded only.
    pub threshold: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Position {
    pub lat: f64,
    pub lon: f64,
    /// Altitude as reported. Datum (HAE vs MSL) not stated in the API doc.
    pub alt: f64,
}

#[derive(Debug, Clone)]
pub enum Inbound {
    Candidate(Candidate),
    CandidateRemoved { candidate: String },
    DetectorList(Vec<String>),
    DetectorAdded(String),
    DetectorPosition { detector: String, pos: Position },
    RangeEstimate { detector: String, model: crate::range::Model },
    Error { what: String, error: String },
    Other,
}

pub fn parse(v: &Value) -> Inbound {
    let what = v
        .get("stream")
        .or_else(|| v.get("command"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if v.get("ok").and_then(Value::as_bool) == Some(false) {
        let error = v.get("error").map(|e| e.to_string()).unwrap_or_default();
        return Inbound::Error { what, error };
    }
    let data = v.get("data").cloned().unwrap_or(Value::Null);
    let s = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_string);

    match what.as_str() {
        "CandidateAdded" | "CandidateUpdated" => match serde_json::from_value(data) {
            Ok(c) => Inbound::Candidate(c),
            Err(e) => Inbound::Error { what, error: format!("bad candidate: {e}") },
        },
        "CandidateRemoved" => match s("candidateIdentifier") {
            Some(candidate) => Inbound::CandidateRemoved { candidate },
            None => Inbound::Other,
        },
        "ListDetectors" => Inbound::DetectorList(
            data.get("detectorIdentifiers")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|d| d.as_str().map(str::to_string)).collect())
                .unwrap_or_default(),
        ),
        "DetectorAdded" => s("detectorIdentifier").map(Inbound::DetectorAdded).unwrap_or(Inbound::Other),
        "DetectorRangeEstimate" => match (s("detectorIdentifier"), crate::range::Model::parse(&data)) {
            (Some(detector), Some(model)) => Inbound::RangeEstimate { detector, model },
            _ => Inbound::Other,
        },
        "OnDetectorPosition" | "GetDetectorPosition" => {
            let p = data.get("position");
            let f = |k: &str| p.and_then(|p| p.get(k)).and_then(Value::as_f64);
            match (s("detectorIdentifier"), f("latDeg"), f("longDeg")) {
                (Some(detector), Some(lat), Some(lon)) => Inbound::DetectorPosition {
                    detector,
                    pos: Position { lat, lon, alt: f("altitudeMeters").unwrap_or(0.0) },
                },
                _ => Inbound::Other,
            }
        }
        _ => Inbound::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_model_stream_only_when_used() {
        let streams = |on| {
            let mut id = 0;
            detector_subscriptions("d1", true, on, &mut || { id += 1; id })
                .iter()
                .filter_map(|c| c.get("stream").and_then(|s| s.as_str()).map(String::from))
                .collect::<Vec<_>>()
        };
        assert!(!streams(false).iter().any(|s| s == "DetectorRangeEstimate"));
        assert!(streams(false).iter().any(|s| s == "CandidateUpdated"));
        assert!(streams(true).iter().any(|s| s == "DetectorRangeEstimate"));
    }

    #[test]
    fn parses_candidate_added() {
        let v = json!({"stream":"CandidateAdded","ok":true,"data":{
            "candidateIdentifier":"c1","detectorIdentifier":"d1","timeStamp":"2026-11-24T12:00:00Z",
            "azimuth":10.0,"elevation":5.0,"absoluteAzimuth":100.0,"absoluteElevation":6.0,
            "relativeAzimuth":10.0,"relativeElevation":5.0,"confidence":0.9,"threshold":0.5}});
        match parse(&v) {
            Inbound::Candidate(c) => {
                assert_eq!(c.candidate_identifier, "c1");
                assert_eq!(c.absolute_azimuth, 100.0);
                assert_eq!(c.threshold, Some(0.5));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn parses_error_and_position() {
        let e = json!({"stream":"CandidateAdded","ok":false,"error":"nope"});
        assert!(matches!(parse(&e), Inbound::Error { .. }));
        let p = json!({"stream":"OnDetectorPosition","ok":true,"data":{"detectorIdentifier":"d1",
            "position":{"latDeg":1.0,"longDeg":2.0,"altitudeMeters":3.0}}});
        assert!(matches!(parse(&p), Inbound::DetectorPosition { pos: Position { lat: 1.0, lon: 2.0, alt: 3.0 }, .. }));
    }
}
