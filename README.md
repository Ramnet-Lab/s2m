# s2m

Translates the SquareHead array server WebSocket API into CoT (UDP) and REST JSON for MEDUSA C2.

## Run

```sh
cp s2m.example.toml s2m.toml   # edit outputs
cargo run --release -- --config s2m.toml --print
```

Then start the dashboard (`dashboard/`, see its README) and use the **S2M** tab to add the sensors to pull from. They are saved in `nodes.json`.

## Dashboard

`dashboard/` is the Network Status dashboard (copied from `AMP5_Status`, Python `monitor.py` plus `index.html`, port 8766). Its **S2M** tab talks to s2m's local API through `monitor.py` (env `S2M_API`, default `http://127.0.0.1:8767`), so it still works when the dashboard is viewed remotely.

- **Add sensor**: pick a device from the Status tab's `sensor…` group, or enter a name and WebSocket URL. s2m connects immediately and saves it to `nodes.json`.
- **Status per sensor**: connected or not, frame count, last frame, detectors subscribed, last error.
- **Inspect**: a live view of the raw WebSocket frames s2m is receiving from that sensor, with filter, pause and clear. It taps s2m's own connection, so it doesn't open another one to the sensor.
- **Remove**: stops pulling from the sensor.

Flags:

- `--record FILE.jsonl` appends every raw inbound frame (live or replayed) to a JSONL file.
- `--replay FILE.jsonl` feeds a recording through the pipeline instead of connecting to nodes.
- `--speed N` sets replay speed (0 = as fast as possible).
- `--print` prints each output event as JSON.
- `RUST_LOG=debug` gives more logging.

Example: `cargo run -- --replay samples/synthetic.jsonl --speed 0 --print` (the sample is synthetic, built from the API schema, not a real capture).

## What it does now

- One WebSocket per registered node. Sends `ListDetectors`, then per detector: `GetDetectorPosition` and `InitStream` for `OnDetectorPosition`, `OnDetectorOrientation`, `CandidateAdded/Updated/Removed`, `DetectorRangeEstimate`. Reconnects with backoff.
- Each candidate update becomes a track at `absoluteAzimuth`/`absoluteElevation` from the sensor, at a fixed assumed range (`[range]` in config) with `ce`/`le` sized to that guess. `range_source` is `"assumed"` in every output.
- `CandidateRemoved` sends a CoT `t-x-d-d` delete and a REST `drop`.
- The sensor position comes from the node, or from `position` in the node config (takes priority).

## Known gaps

See `TODO.md`. Main ones:

- `DetectorRangeEstimate` is subscribed and recorded but not parsed, because its data schema is undocumented.
- How the access token is passed on connect is unknown. Put it in the URL if the node needs it there.
- Az/el are assumed to be degrees. The datum of node altitude (HAE vs MSL) is not stated in the doc.
- The REST body shape is generic until MEDUSA's schema is known.
