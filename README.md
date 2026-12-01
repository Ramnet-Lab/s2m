# s2m

Translates the SquareHead array server WebSocket API into MEDUSA C2 tracks. Bearings from several nodes are correlated and fused, so each drone is one track. Also outputs CoT (UDP) and generic REST JSON.

## Run

```sh
cp s2m.example.toml s2m.toml   # edit outputs; set [medusa]
cargo run --release -- --config s2m.toml --print
```

Then start the dashboard (`dashboard/`, see its README). s2m pulls from every device in the dashboard's **sensor** group (`dashboard/devices.json`, `[sensors]` in the config) at `ws://{ip}:8888/api/v2`. Add, rename or remove sensors on the Status tab and s2m connects or disconnects within `poll_s` seconds. There is no separate s2m sensor list.

## Dashboard

`dashboard/` is the Network Status dashboard (copied from `AMP5_Status`, Python `monitor.py` plus `index.html`, port 8766). Its **S2M** tab talks to s2m's local API through `monitor.py` (env `S2M_API`, default `http://127.0.0.1:8767`), so it still works when the dashboard is viewed remotely.

- **Status per sensor**: connected or not, frame count, last frame, detectors subscribed, last error.
- **Inspect**: a live view of the raw WebSocket frames s2m is receiving from that sensor, with filter, pause and clear. It taps s2m's own connection, so it doesn't open another one to the sensor.

Flags:

- `--record FILE.jsonl` appends every raw inbound frame (live or replayed) to a JSONL file.
- `--replay FILE.jsonl` feeds a recording through the pipeline instead of connecting to nodes.
- `--speed N` sets replay speed (0 = as fast as possible).
- `--print` prints each output event as JSON.
- `RUST_LOG=debug` gives more logging.

Example: `cargo run -- --replay samples/two_node.jsonl --speed 0 --print` (synthetic: two nodes, one drone, made by `samples/gen_two_node.py`; not a real capture). It comes out as one track, `s2m-north-c-north`: single-node while only `north` hears the drone, fused once `east` does.

## Sending to MEDUSA

From the MEDUSA 3 C++ client SDK 1.0.0 in `integrations_docs/MADUSA_v1.0.0 2/sdk/cpp` (`MedusaClientLibrary.hpp`, `TestMessageSource.hpp`, `Documents/`). s2m talks to the Client Manager's REST API directly; the SDK is C++ and not needed.

- Base URL `http://{host}:{port}` (the SDK example uses port 28456; TLS only on 443).
- Every call carries `Authorization: Bearer {JWT}`. The JWT is issued by the MEDUSA provider (their JWT Token Generator; not in the SDK).
- Tracks: `POST /api/v1/Tracks?instanceID={uuid}&category={UI|RADAR|EOIR}`, `Content-Type: application/json; X-Version=1.0`, body a JSON array of tracks.
- Also in the API, not used yet: devices (`POST /api/v1/devices`, would show the nodes themselves), health (`GET /api/v1/health`, s2m logs it once at startup), and a WebSocket (`/api/v1/WebSocket/{clientId}`, topic `send-tracks`) that takes the same array.
- Behind it is NATS JetStream: stream `medusa`, subjects `medusa.omni.track.<category>...`.

What s2m sends for each track update (`src/medusa.rs`), shaped like the SDK's own minimal sample. A fused track:

```json
[{
  "Track": {
    "TrackIdentity": { "environment": 1, "identity": 1 },
    "Point": { "latitude": 25.4819, "longitude": -80.3870, "hae": 122.8, "mslAltitude": 0.0,
               "circularError": 12.6, "linearError": 18.4, "course": 92.6, "speed": 15.2, "ecefData": null }
  },
  "aliases": [{ "domain": "Operator", "field": "Callsign", "id": "s2m-north-c-north" }]
}]
```

A single-node track has course and speed 0 and adds the bearing:

```json
"Parametric": { "lineOfBearing": { "bearing": 14.0, "elevationAngle": 16.2, "accuracyDegrees": 2.1, "sectorWidth": 8.4,
                "originOfBearing": { "domain": "S2M", "field": "Node", "networkName": "S2M", "id": "north" } } }
```

`circularError`/`linearError` are 1-sigma metres. `sectorWidth` is the search box width (2 x `sigma_multiplier` x azimuth sigma). The alias id is the s2m track uid, which stays the same for the life of the target.

Not known from the SDK (ask the MEDUSA team, see `TODO.md`): which category an acoustic sensor should use, whether the alias is what makes repeated POSTs update one track, how a track is removed (there is no delete call, so drops are not sent and MEDUSA must age tracks out), what the `TrackIdentity` codes mean, and whether `lineOfBearing` is displayed. `mslAltitude` is sent as 0 like the SDK sample; there is no geoid model, so use `hae`.

## Fusion: one track per drone

`src/fuse.rs`. Each target is one track with one uid:

- **single**: one node hears it. The output is the bearing, with a point along it at the range from the array's own range model (`range_source` `estimate`, see below), the fixed `[range] assumed_m` if the node has no recent model (`assumed`), or the last fused range if it was fused before (`last_fix`).
- **fused**: two or more nodes hear it. The bearings are triangulated (weighted least squares on azimuth and elevation), then a constant-velocity Kalman filter takes each node's bearing as it arrives. The filter allows for sound travel time: a node hears where the drone was `range / 343 m/s` ago.

What keeps ghost tracks out:

- A node candidate feeds at most one track, and a track takes at most one candidate per node.
- A bearing is matched to existing fused tracks first, against the filter's prediction. One that fits a track that already has a candidate from that node is a duplicate and is not sent.
- Two candidates from different nodes become a fused track only when each is the other's only plausible partner on that node, or clearly the best fit (chi-square margin 9.2, a likelihood ratio of 100), with a third node's bearing ranked above a two-node fit. They must keep agreeing for `confirm_s` before they fuse. While the pairing is ambiguous they stay single-node tracks: bearings, not invented points.
- A new candidate is held for `hold_s` before it goes out alone, so a second node joining a target does not briefly make a second track.
- The uid comes from the candidate that started the track and survives single to fused and back, and a node re-detecting the drone under a new candidate id: a track whose candidates are gone lingers for `coast_s`, and a new candidate whose bearing fits takes it over.
- Fused tracks that turn out to be the same drone are merged.

Bearing accuracy comes from `[bearing]`: tables of sigma versus elevation, by default DiscoToCam's model (2 deg broadside; elevation 15 deg at the horizon). With elevation that poor at low angles, two nodes usually cannot tell two drones' pairings apart: s2m then reports four bearings rather than guess. A third node resolves it. Tests in `src/fuse.rs` cover one drone over two nodes, the exactly ambiguous two-drone case, a third node resolving it, sound delay, re-detection, and seeded noisy runs with no cross-pairing.

## What it does now

- One WebSocket per sensor in the dashboard's device list (node name = device name with spaces as `-`, e.g. `AS6-sensor`). Sends `ListDetectors`, then per detector: `GetDetectorPosition` and `InitStream` for `OnDetectorPosition`, `OnDetectorOrientation`, `CandidateAdded/Updated/Removed`, `DetectorRangeEstimate`. Reconnects with backoff.
- Each candidate update is a bearing (`absoluteAzimuth`/`absoluteElevation`) from the sensor, fed to the fusion above. Track output is throttled to `[fuse] interval_s` per track.
- Search cues (`src/cue.rs`) follow each track update: a single-node track's cue is a search cone round the bearing (+- `sigma_multiplier` sigma in azimuth and elevation, from the sensor out to `[cue] max_range_m`, not cut short at the ceiling or the ground since the elevation error near the horizon is too large to say where the bearing meets them); a fused track's cue is the fix with its errors. Cue uids follow track uids.
- A track is dropped `coast_s` after its last update once no candidate feeds it (removed by the node, or silent for 5 s). CoT gets a `t-x-d-d` delete, REST a `drop`; MEDUSA gets nothing (no delete in the SDK).
- Candidate timestamps must parse (RFC 3339, or without zone as UTC); updates whose time does not are dropped and logged, since fusion runs on node time.
- The sensor position comes from the node, or from `position` in the node config (takes priority).

## Reference material

- `integrations_docs/array_server-doc_sw-6.5.516.html`: SquareHead array server API.
- `integrations_docs/MADUSA_v1.0.0 2/`: MEDUSA 3 client SDK 1.0.0 (C++).
- `integrations_docs/discotocam/` (git submodule, `git submodule update --init`): DiscoToCam, camera cueing from Discovair bearings. Source of the bearing accuracy model and the single-node search box. Its `crates/discovair` is a Rust client for the same array API.

## Known gaps

See `TODO.md`. Main ones:

- `DetectorRangeEstimate` is undocumented. s2m reads it (`src/range.rs`) as a per-direction curve of detection probability versus distance, in the array's relative frame (the arrays report pan 0, so its "absolute" directions are not north-referenced), and matches it to a candidate's relative azimuth/elevation. Single-array tracks use it for range, error and the end of the search box. Confirm the meaning with SquareHead.
- Az/el are assumed to be degrees. The datum of node altitude (HAE vs MSL) is not stated in the doc.
- Node clocks must agree for fusion (bearings are paired and filtered by node timestamps).
- Bearing accuracy tables are a model, not measurements. Wrong tables make fusion either refuse to pair (too small) or call more pairings ambiguous (too large).
