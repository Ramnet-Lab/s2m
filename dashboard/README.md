# Network Status

Live up/down + packet-loss + radio-battery dashboard for the AMP5 LAN. Pings
every device once a second and reads Wave Relay radio battery over the radios'
own read-only management WebSocket. Served at `http://<host>:8766`.

> **The monitor must run on a machine that is ON the monitored LAN.** It reaches
> the devices itself (ICMP ping + radio WebSocket). A browser — local or remote —
> only views the result; it never does the checks. So where you *run* this
> decides whether checks work; where you *view* it does not.

## Quick install

```bash
./install.sh          # menu: 1) local (Python venv)  2) Docker
./install.sh local    # non-interactive
./install.sh docker
```

## Files

| File | Purpose |
|------|---------|
| `monitor.py` | the server: pings, battery polling, HTTP + JSON API |
| `index.html` | the dashboard UI |
| `data/devices.json` | the device list (persisted) |
| `requirements.txt` | Python deps (`openpyxl`, `websockets`) |
| `Dockerfile`, `docker-compose*.yml` | container deployment |
| `run-windows.bat` | native Windows launcher |
| `start.command` | native macOS launcher |

## Map tab

A **Map** tab plots every device that has a location, colored by status, over
switchable OpenStreetMap / Topographic / Satellite layers (Leaflet, vendored in
`vendor/leaflet`). Click a 📍 on the Status tab to jump to that device.

**Coordinates come from three sources (first available wins):**
- **Live radio GPS** — from each Wave Relay's `gps_status`. Used when a radio has
  a satellite fix; radios with "No Fix" publish no coordinates.
- **Locked sensor GPS** — sampled on demand from a sensor's `GeoPosition` stream:
  10 readings are averaged, locked, and persisted to `sensor_gps.json` (git-
  ignored — it holds precise site coordinates). It is **not** streamed
  continuously. Click **↻ Refresh sensor GPS** on the Map tab to (re)sample; a
  one-shot sample also runs at startup. Sensors show as **squares**, radios as
  **circles**.
- **Manual** — set Lat/Lon per device (Add form, or Edit a device).

> Tiles are fetched live (internet needed to view the map). Offline/local tile
> caching is a planned follow-up — it needs a bounding box + zoom range.
>
> The GPS coordinate parse is confirmed only for the No-Fix case so far (no
> radio had a fix during development); verify the Lat/Lon once a radio acquires
> satellites, and tell me if the field format differs.

## Sensors (Discovair arrays)

Devices in a group whose name starts with **sensor** are polled over their
read-only JSON WebSocket API (`ws://<ip>:8888/api/v2`, no auth when the array's
default access level is Admin). Each sensor row shows:

- **Software version** (`GetSoftwareVersion`) — under the name, e.g. `v6.5.516`.
- **Detection mode** (`GetMode`) — `Drone detection` (green) or `No processing`
  (yellow — it isn't actively detecting).
- **Mic-array health** (`GetDetectorStatus`) — `good` / `degraded` / `failed`
  in the Power column; hover for serial + part number.

Port is `SENSOR_API_PORT` (default 8888). Sensors are polled every 30s.

## Live CoT ingest (map overlay)

The monitor joins the TAK SA multicast group and plots live **Cursor-on-Target
tracks** on the Map tab — anything broadcasting on the mesh: radios' node CoT,
WinTAK/ATAK EUDs, and sensor detections. Both wire formats are decoded: legacy
XML and **TAK Protocol v2** protobuf (`bf 01 bf`, via `takproto`).

- Tracks are drawn by **affiliation color** (friendly blue, hostile red, neutral
  green, unknown yellow) and **dimension shape** (air = triangle rotated to
  heading, ground = square, sea = diamond). Click one for type, heading, speed,
  altitude. A track not heard for `COT_STALE_SEC` drops off.
- On a **multi-homed host, set `COT_IFACE`** to the mesh NIC's IP or the join
  lands on the wrong interface and sees nothing. Example (this site):
  `COT_IFACE=10.2.60.254 python3 monitor.py`.
- Served read-only at `/api/tracks`. Disable with `COT_LISTEN=0`.

`tools/send_cot.py` is a test transmitter (box / marker / moving track /
figure-8 air track; XML or `--proto`). Use `--ttl 32` so packets survive mesh
hops.

## Configuration (environment variables)

| Var | Default | Meaning |
|-----|---------|---------|
| `PORT` | `8766` | HTTP port |
| `BIND` | `0.0.0.0` | bind address |
| `DEVICES_FILE` | `./devices.json` | device-list path |
| `POWER_GATEWAYS` | `10.2.60.215` | comma-separated radio(s) that report battery |
| `RADIO_USER` | `factory` | radio login user |
| `RADIO_PASSWORD` | `password` | radio login password |
| `COT_LISTEN` | `1` | ingest live CoT tracks (`0` to disable) |
| `COT_GROUP` | `239.2.3.1` | TAK SA multicast group |
| `COT_PORT` | `6969` | TAK SA multicast port |
| `COT_IFACE` | _(none)_ | mesh NIC IP to join on (set on multi-homed hosts) |
| `COT_STALE_SEC` | `60` | drop a track unheard this long |

---

## A) Linux host on the LAN — Docker (recommended)

Reliable: host networking lets the container ping `10.2.60.x` and reach the
radios exactly like a host process.

```bash
docker compose up -d --build      # uses host networking + NET_RAW
# open http://<this-host-ip>:8766
docker compose logs -f            # watch
docker compose down               # stop
```

`network_mode: host` ignores published ports — the app listens on the host's
`8766` directly. Device list persists in `./data/devices.json`.

## B) Native Windows (recommended for a Windows test box)

Reaches the LAN directly — no container networking in the way.

1. Install **Python 3.10+** (python.org or Microsoft Store; tick *Add to PATH*).
2. Double-click **`run-windows.bat`**.

It builds a local venv, installs deps, opens the browser, and starts the
monitor. Windows Firewall may prompt the first time — allow it.

## C) Windows / Mac Docker Desktop — UI/demo only

> ⚠️ Docker Desktop runs containers in a WSL2/VM behind NAT. The container
> **cannot reliably ping your physical `10.2.60.x` LAN** or reach the radios.
> The page loads and you can add/edit devices, but status may stay red and
> battery blank. Use path **B** for a real Windows test.

```powershell
docker compose -f docker-compose.windows.yml up -d --build
# open http://localhost:8766
```

## D) macOS native

```bash
./start.command        # or: python3 -u monitor.py
```

---

## Notes

- **Battery** comes from one radio (`POWER_GATEWAYS`) that reports supply
  voltage + battery % for every radio it manages. Read-only; nothing is changed
  on the radios. The password is read from `RADIO_PASSWORD` (env) — set it there
  rather than hard-coding for a shared deployment.
- **Internet access with login:** don't expose port 8766 directly. Put
  Cloudflare Tunnel + Access (or a reverse proxy with auth) in front of the
  host. The checks stay on the LAN; only the UI is published.
- **Firewall:** the host must allow inbound `8766` for other machines to view.

## S2M tab (translator)

This copy of the dashboard lives inside the S2M project. The **S2M** tab manages which sensors the s2m translator pulls from and shows a live view of each sensor's raw WebSocket frames. `monitor.py` proxies `/api/s2m/*` to the s2m API at `S2M_API` (default `http://127.0.0.1:8767`), so start `s2m` on the same host. See the S2M project README.

## Detection event replay (Map tab)

`recorder.py`, run by `monitor.py`, snapshots what the map shows twice a second: s2m's processed detections (its cues) and the friendly CoT units. It keeps a rolling 15 s buffer. When a detection appears, an event starts with that buffer as its pre-roll, records while any detection is active, and ends 15 s after the last one. Events are saved in `events/` (gzipped JSON, gitignored); the newest 500 are kept.

On the Map tab, **◷ Events** opens the list (an event still recording shows REC). Click one to replay it: play/pause, a time scrubber that shows time before, during or after the detection, speed ½× to 4×, and **■ Live** to go back to the live feed. While replaying, the map's detections and CoT units come from the recording; device status stays live.

**🗑 Delete all**, on the *Detection events* heading in the list, deletes every detection event (one still recording is kept). Flight recordings (raw array data) are not touched.

Settings (environment): `EVENTS_DIR`, `EVENTS_KEEP` (500), `EVENT_PRE_S` (15), `EVENT_POST_S` (15). API: `GET /api/events` (list), `GET /api/events/{id}` (frames), `DELETE /api/events` (all).

## ARM / DISARM (Map tab and 3D)

s2m's master switch, in the order of a test after **● Record**: **ARM**, ✈ Take-off, ⛳ Land, **DISARM**, ✎ Event. The lit button is the state: **● ARMED** (red) or **■ DISARMED** (amber, and the map gets an amber frame); the other one switches it, after a confirm.

- **Disarmed**: the arrays' websockets close and nothing is sent out: no CoT to FAAD, TAK or a camera, no MEDUSA or REST. So nothing new is detected, logged or recorded, and the detection events stay clean. A running **● Record** is stopped and saved, and a new one is refused. The S2M tab shows the arrays as *disarmed* and the outputs as *muted: DISARMED*.
- Still running: **CoT in** (the SA multicast and FAAD's unicast ports), so the T-30 checks of the arrays and the inbound traffic run disarmed (see `sop.html`); the map, device pings and array status polling; **▶ Sim** and **▶ Re-track** (map only, nothing sent); and outputs to this machine itself (the sim camera).
- **Armed** (the default): all of it back as it was.

The state is kept in `arm.json`, so a restart or reboot comes back the way it was left. API: `GET /api/arm`, `POST /api/arm {"armed": true|false}`.

## Flight recordings and GPS truth

**● Record** keeps every websocket frame from every real array (`replay-<stamp>.jsonl` in `replay_dir`), with its name and marks (`.meta.json`). **▶ Re-track** feeds one back through the current tracker (map only).

GPS truth (where the drone really was) is uploaded as files: a CSV (a TAK track export, or any CSV with time, latitude, longitude and altitude columns; one drone per callsign) or a GUTMA flight log (`.json`, e.g. the eBee's from eMotion). Each file is one *source*, cut to the recording's or event's time window and kept in its `.truth.json`; a re-upload of the same file name replaces it. A re-track draws a dot per source and callsign, each source in its own colour.

- **⇪ GPS** on a recording or event: that one only.
- **⇪ GPS to all** (◷ Events panel header): for GPS that arrives after all the tests, one file per source for the whole day. Pick several files at once; each is cut onto every flight recording (60 s either side) and detection event (30 s) in its time span, and the summary lists what went where. Not an event still recording, nor a re-tracked flight's event (re-track it again to see the GPS). API: `POST /api/truth?file=<name>` with the file as the body.

## Storage

Flight recordings and detection events are kept on the 2 TB SSD: `s2m.toml` `[dashboard]` sets `replay_dir = "/mnt/ssd/s2m/recordings"` and `events_dir = "/mnt/ssd/s2m/events"` (defaults `logs/live` and `dashboard/events`). The SSD (exFAT, label `2TB  SSD`) is mounted at `/mnt/ssd` by `/etc/fstab` (`nofail`, owned by the s2m user), and `s2m.service` waits for it (`/etc/systemd/system/s2m.service.d/storage.conf`). The empty mount point is immutable (`chattr +i`), so with the drive missing nothing can be written to the SD card in its place: the SOP's **Storage** chip turns red instead. `GET /api/storage`: each folder, its drive and free space.

## 3D search view (`/3d`)

`3d.html`, CesiumJS from `vendor/cesium` (not in git; `tools/fetch_cesium.sh` fetches it, `install.sh` runs it). Tilt and rotate with the mouse (right-drag or ctrl-drag to tilt). A single-array detection shows its search cone: apex at the array, centred on the measured azimuth and elevation, +- `sigma_multiplier` sigma of each (s2m's cue), out to the arrays' max range. The point on it (assumed range, as the range is unknown) has a stem to the ground; there is no error blob. On the 2D map the same cone is a wedge from the array, with no error circle. A fix is an ellipsoid sized by its errors, with lines to the arrays. Arrays and CoT units are shown as on the 2D map.

Heights: everything arrives as HAE. With no terrain loaded the globe surface is the ellipsoid, so the page draws HAE minus `GEOID_N` (-26.5 m, the approximate EGM96 geoid height here), i.e. about height above sea level. Set `GEOID_N` for another site. DTED terrain is not loaded yet.

## CoT outputs (S2M tab)

The **Outputs** list on the S2M tab decides where CoT goes; it is stored in `outputs.json` (not in git) and changes apply at once. Each output has:

- **Content**: *Camera cue* (only the triaged target: one `b-m-p-s-p-i` point the camera should look at, or a delete when the target goes) or *All detections* (every s2m track, exactly as s2m writes it).
- **Transport**: UDP unicast, UDP multicast (with TTL), UDP broadcast, or TCP (the dashboard connects as a client and reconnects every 5 s while the peer is down).
- **Host** and **port**.

s2m's own `[cot]` points at the dashboard's local relay (`127.0.0.1:6971`, `S2M_COT_RELAY_PORT`), and the dashboard forwards it to the *All detections* outputs. Each output has its own queue and thread, so an unreachable destination does not delay the others; its row shows messages sent, drops and the last error. On first run the list is seeded from `camera.cot` in `settings.local.json` and s2m's old multicast (239.2.3.1:6969). The sim camera listens on `127.0.0.1:18999`. It (`camera.sim` true) is only on the maps, and only gets cues, while a simulation runs; a real camera always is.
