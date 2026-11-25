# S2M: SquareHead to MEDUSA translator

Translate the SquareHead array server WebSocket JSON API (`integrations_docs/array_server-doc_sw-6.5.516.html`, sw 6.5.516) into formats MEDUSA C2 can ingest: CoT and REST JSON.

## Decisions so far

- Outputs: CoT and REST JSON, both.
- Use `absoluteAzimuth` / `absoluteElevation` (true north / true horizon). Requires node orientation mode other than `UseRelative`.
- Single-node position: `DetectorRangeEstimate` range probabilities projected along the az/el ray.
  `horiz = r*cos(el)`, `alt = sensor_alt + r*sin(el)`. Clip to ground and altitude ceiling, renormalize, report best range with `ce`/`le` from the distribution spread.
- Multi-node (2+ correlated nodes) gives true 3D fix; correlation gated on ray miss distance and altitude agreement, with acoustic propagation delay compensation (~343 m/s).
- Single-node camera cue: bearing ray bounded to a segment, converted to a pan/tilt search arc per distributed camera.
- Fusion and camera cueing may belong in MEDUSA; keep translator thin, fusion modules optional until MEDUSA capabilities are known.
- Rust (tokio), TOML config. Crate in repo root; see README.md.

## Open questions (MEDUSA side)

- [ ] Does MEDUSA ingest bearing-only / line-of-bearing reports? Format?
- [ ] Does MEDUSA triangulate bearings from multiple sensors itself?
- [ ] Can MEDUSA cue a camera from a bearing/line, or only from a point?
- [ ] CoT: which types, transport (UDP multicast / TCP), port MEDUSA listens on?
- [ ] REST: ingest endpoint, schema, auth?
- [ ] Altitude reference wanted: HAE or MSL?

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
5. [ ] (currently fixed assumed range) Range distribution to 3D point + altitude with `ce`/`le`; per-candidate Kalman filter.
6. [x] CoT output over UDP (default `a-u-A-M-F-Q`, multicast `239.2.3.1:6969`; TCP not yet); delete/stale on `CandidateRemoved`.
7. [x] REST JSON output (generic configurable POST until MEDUSA schema is known).

## Dashboard

- [x] Copied Network Status dashboard into `dashboard/`; S2M tab for sensor registration, per-sensor status and live raw-stream inspect.
- [ ] Inspect view for translated output (what goes to MEDUSA), not only raw frames.
- [ ] Set per-sensor surveyed position from the S2M tab (API supports it, UI does not yet).
- [ ] Dashboard `sensor_poller` and GPS sampling open their own WebSocket to each sensor besides s2m's; confirm the arrays accept multiple clients.

## Later (depends on MEDUSA answers)

- [ ] Multi-node correlation and 3D triangulation with acoustic delay compensation and geometry-based error inflation.
- [ ] Multi-node simulator (synthetic drone paths, fake SquareHead frames with acoustic delay).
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
- One node: a search cone along the bearing (start, end, aim and 16 points, each lat/lon/hae with a radius), clipped by max range, ceiling and ground.
- Two or more nodes: a fix (least-squares intersection of rays, gated) with an error radius and the time gap between the bearings used.
- Tested on `samples/two_node.jsonl` (made by `samples/gen_two_node.py`): fix height within 0.3 m.
- [ ] How MEDUSA wants a cue: REST body, CoT (fix as a point, ray as a line or polygon), or something else.
- [ ] Show cues on the dashboard (proxy `/api/cues`, draw the ray and the fix on the map).
- [ ] Bearings from different nodes are paired by detection timestamp. Node clocks must agree, and sound takes about 1.5 s to travel 500 m, so a moving drone's fix is biased. Compensate for propagation delay once real multi-node data exists.
- [ ] Error estimate is crude (sigma x farthest range). Use geometry (GDOP) instead.
- [ ] Single-node range cut-off could use DetectorRangeEstimate once its meaning is known.
