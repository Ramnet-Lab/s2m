# S2M: SquareHead to MEDUSA translator

Translate the SquareHead array server WebSocket JSON API (`integrations_docs/array_server-doc_sw-6.5.516.html`, sw 6.5.516) into tracks for MEDUSA C2: MEDUSA 3 REST (client SDK 1.0.0), plus CoT and generic REST JSON.

## Decisions so far

- Outputs: MEDUSA 3 REST per the client SDK (`integrations_docs/MADUSA_v1.0.0 2`), CoT and generic REST JSON.
- Use `absoluteAzimuth` / `absoluteElevation` (true north / true horizon). Requires node orientation mode other than `UseRelative`.
- Single-node position: `DetectorRangeEstimate` range probabilities projected along the az/el ray.
  `horiz = r*cos(el)`, `alt = sensor_alt + r*sin(el)`. Clip to ground and altitude ceiling, renormalize, report best range with `ce`/`le` from the distribution spread.
- Multi-node (2+ correlated nodes) gives a true 3D fix. Correlation and fusion live in s2m (decided 2026-11-30) so MEDUSA gets one track per drone, never one per node or a ghost: unambiguous pairing only, time-confirmed, Kalman filter with sound delay compensation (343 m/s). See README "Fusion".
- Single-node camera cue: bearing ray bounded to a segment, converted to a pan/tilt search arc per distributed camera.
- Single-node search box and bearing accuracy model (sigma vs elevation) from DiscoToCam (`integrations_docs/discotocam`, submodule).
- Rust (tokio), TOML config. Crate in repo root; see README.md.

## Open questions (MEDUSA side)

- [x] REST: ingest endpoint, schema, auth? `POST /api/v1/Tracks?instanceID=&category=`, OmniTrack JSON array, JWT Bearer (from the SDK; see README "Sending to MEDUSA").
- [ ] JWT for our deployment, and the Client Manager host/port.
- [ ] Category for an acoustic sensor: the SDK lists only UI, RADAR and EOIR (s2m defaults to RADAR).
- [ ] What makes repeated POSTs update one track rather than create new ones: the alias (`Operator`/`Callsign` = s2m uid), `instanceID`, or something else? Critical for no ghost tracks in MEDUSA.
- [ ] How is a track removed? No delete in the SDK; what is MEDUSA's age-out time?
- [ ] `TrackIdentity.environment` / `identity` codes for an unknown small UAV (s2m sends 1/1).
- [ ] Is `Parametric.lineOfBearing` displayed? Units and meaning of `accuracyDegrees`, `sectorWidth`, `typeOfBearing`.
- [ ] `circularError` / `linearError`: 1 sigma, CEP or 95 %? (s2m sends 1 sigma.) Is `mslAltitude` required (s2m sends 0)?
- [ ] Update rate MEDUSA wants per track (s2m: `[fuse] interval_s`, 0.5 s), REST or the WebSocket.
- [ ] Register the nodes as MEDUSA devices (`POST /api/v1/devices`) so they show on the map?
- [ ] Does MEDUSA triangulate bearings from multiple sensors itself? (s2m now does.)
- [ ] Can MEDUSA cue a camera from a bearing/line, or only from a point?
- [ ] CoT: which types, transport (UDP multicast / TCP), port MEDUSA listens on?

## Open questions (SquareHead side)

- [ ] Capture native CoT the nodes already send to TAK (default `239.2.3.1:6969`) and decode: `type`, `ce`/`le`, `<detail>`, how the point moves. Tells us how one node places its icon today.
- [ ] Node layout: one array server (IP) per node, or one server with several `detectorIdentifier`s?
- [ ] How is the access token passed on connect (not in the doc)?
- [ ] Units of az/el fields (assumed degrees; confirm from live data).
- [ ] Are nodes time-synced (NTP/PTP via `SetTimeSyncSettings`)? Target 10 ms or better.
- [ ] Node north alignment and surveyed positions.

## Build tasks (v1)

1. [~] Recorder (`--record`, done; run against real node pending): connect to a node, run `ListDetectors`, init Candidate streams, `OnDetectorPosition`, `OnDetectorOrientation`, `GeoPosition`, `Heartbeat`, and `DetectorRangeEstimate` with each `type` / `directionSummary` combo; log every raw frame to JSONL. Run with a drone or test source up. Not yet subscribed: `GeoPosition`, `Heartbeat`, other `DetectorRangeEstimate` combos.
2. [x] Replay tool: feed recorded JSONL back through the pipeline.
3. [ ] Decode `DetectorRangeEstimate` data format from recordings (schema is undocumented); work out how to link it to candidates (likely by direction).
4. [x] WebSocket ingest (one connection per array server, auto-reconnect) and normalized detection model. Tested against mock server only.
5. [~] Kalman filter per fused track: done. Single-node range is still the fixed assumed range (or the last fused range); range distribution to 3D point once `DetectorRangeEstimate` is understood.
6. [x] CoT output over UDP (default `a-u-A-M-F-Q`, multicast `239.2.3.1:6969`; TCP not yet); delete/stale on `CandidateRemoved`.
7. [x] REST JSON output (generic configurable POST).
8. [x] MEDUSA REST output (`[medusa]`, `src/medusa.rs`). Not yet run against a real Client Manager.
9. [x] Multi-node correlation and fusion (`src/fuse.rs`).

## Dashboard

- [x] Copied Network Status dashboard into `dashboard/`; S2M tab for sensor registration, per-sensor status and live raw-stream inspect.
- [ ] Inspect view for translated output (what goes to MEDUSA), not only raw frames.
- [ ] Set per-sensor surveyed position from the S2M tab (API supports it, UI does not yet).
- [ ] Dashboard `sensor_poller` and GPS sampling open their own WebSocket to each sensor besides s2m's; confirm the arrays accept multiple clients.

## Later (depends on MEDUSA answers)

- [ ] Multi-node simulator for replay (synthetic drone paths, fake SquareHead frames with acoustic delay). `samples/gen_two_node.py` covers one drone; the fusion tests synthesize more. DiscoToCam's `discovair-sim` serves fake arrays on the real WebSocket API and may be reusable.
- [ ] Two nodes, two drones: pairings are usually ambiguous at low elevation, so s2m reports bearings. Resolving it from motion over time (multi-hypothesis) if needed.
- [ ] Measure bearing accuracy versus elevation on real nodes to replace the `[bearing]` model tables.
- [ ] Single-node camera arc cues: per-camera pan/tilt arc, required FOV, sweep plan, camera ranking; camera YAML config.
- [ ] Point cues from fused tracks with slew lead prediction.
- [ ] Optional direct camera control adapter (ONVIF PTZ).

## Findings from live AS8 node (2026-11-25, ws://10.2.60.228:8888/api/v2)
- Connects with no token; server answers `{"authorized":"Admin access"}`. A second client can connect alongside s2m.
- Detector f95199f0. GetDetectorPosition: WGS-84 25.478326667, -80.389395, alt 2.6 m (datum still unknown). GeoPosition stream also works (GPS fix, errors ~3 m horizontal and 8-10 m vertical).
- Orientation pan 0, tilt -0.44, roll 0.47. Check whether pan 0 means the array really faces north or the heading was never set.
- Timestamps come as `SqTimestamp:<rfc3339>`; the translator now strips the prefix.
- DetectorRangeEstimate is not per candidate. It is a 15x15 grid of directions (about -75..75 deg az and el, even though we asked for AbsoluteDirections), each with a probability-to-distance curve (p=1 at about 3.5 m, p=0.5 at about 8 m, p=0 at 40 m), sent about 11 times a second, about 75 KB per message. Meaning still unclear: detection coverage, or a range distribution for whatever is in that direction. Needs a recording with a drone up to compare the curve at the candidate direction.
- Recording everything costs about 3 GB an hour because of the range estimates.

## Search cues for MEDUSA (built 2026-11-25)
- `src/cue.rs`. Camera-agnostic: s2m lists no cameras; cameras behind MEDUSA cue from the geometry.
- One node: DiscoToCam's search box along the bearing (start, end, aim and 16 points, each lat/lon/hae with half width, bottom and top), sigmas from `[bearing]`, clipped by max range, ceiling and ground. (Changed 2026-11-30 from a cone with one radius.)
- Fused track: the fix with its 1-sigma errors, course and speed. Cue uids follow track uids (2026-11-30; the old fix uid changed with the set of candidates behind it).
- [ ] How MEDUSA wants a cue: REST body, CoT (fix as a point, ray as a line or polygon), or something else.
- [ ] Show cues on the dashboard (proxy `/api/cues`, draw the ray and the fix on the map).
- [~] Bearings from different nodes are paired by detection timestamp, so node clocks must agree. Sound delay is now compensated in the filter; check it on real multi-node data.
- [x] Error estimate from geometry (weighted least-squares covariance, then the filter's).
- [ ] Single-node range cut-off could use DetectorRangeEstimate once its meaning is known.

## Acoustic estimate as CoT for TAK (added 2026-11-25)
- [ ] See what the AS11/AS12 combined estimate looks like in TAK (WinTAK on 10.2.60.175) as CoT output. Currently only on the Pi dashboard map (`dashboard/overlays.json`), not sent to TAK yet.
  - Estimate: 25.4840115, -80.4065478, 203 m HAE (116-297), RMS radius 211 m, all-points radius 267 m. From 4 tracks, 25 Nov 19:31:15-19:31:56 EST (`captures/2026-11-25_1930_tak-multicast.pcap`).
  - Send as: a point (`a-u-A-M-F-Q`, label with altitude) plus a circle shape (`u-d-c-c` with `<shape><ellipse major minor angle>`) for each radius; check how WinTAK draws `ce`/`le` vs the drawn circle.
  - Test first to one client (send_cot.py `--tcp 10.2.60.175:4242`) before the multicast group; send a delete after.
- [ ] Later: have s2m output this automatically (midpoint + radius per detection window) when the bearings from 2+ arrays don't cross into a fix.

## Goal: 3D search volume that cues a camera (added 2026-11-25)
End state: detections from the arrays become a 3D search volume, and a camera is told where to point (pan/tilt/zoom) and how to sweep it until it sees the target.
Builds on `src/cue.rs`, which already does a 1-node search cone and a 2+-node fix.
- [ ] Fallback volume when bearings don't cross (as seen with AS11/AS12 on 25 Nov): combine the cones from all arrays hearing something in the same time window into one volume (centre lat/lon/hae, horizontal radius, altitude band), like the dashboard overlay estimate but in 3D.
- [ ] Better altitude: altitude band from each array's elevation angle times a range span (min..max range), not the arrays' fixed 360 m guess. Use DetectorRangeEstimate if it turns out to give range.
- [ ] Calibrate array headings first: fly a GPS-logged drone past the arrays and measure each one's azimuth/elevation offset. Without this, cross-array volumes stay large.
- [ ] Camera cue: for a camera at a surveyed position, turn the volume into pan/tilt angles and a zoom (field of view that covers the radius at that distance), plus a sweep order (nearest/most likely first) for a cone or a large volume.
- [ ] Find out which cameras and how they are steered: CFAM through MEDUSA (CFAM Vision on 10.2.60.69:12100 serves streams), ONVIF PTZ directly, or a MEDUSA cue input. Need each camera's position, mount heading and control API.
- [ ] Output the volume as CoT for TAK too (see section above) so operators see where the camera is being sent.
