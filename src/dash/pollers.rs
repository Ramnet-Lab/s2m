//! Status pollers (port of monitor.py's power_poller, sensor_poller and
//! sensor GPS sampling).
//!
//! - Radio power and GPS: one Wave Relay radio reports supply voltage, battery
//!   and GPS for every radio it manages, via the read-only "network_get"
//!   request its own Power Status page uses (WebSocket over TLS, self-signed
//!   certificate). Gateways from the config are tried first, then every device
//!   in the "Radios" group, until one answers. Every POWER_EVERY.
//! - Sensor status: software version, detection mode and detector health from
//!   each array's API (ws://ip:port/api/v2). Every SENSOR_EVERY.
//! - Sensor GPS: not streamed (saves bandwidth). At startup and on Refresh,
//!   each array's GeoPosition stream is opened briefly, GPS_SAMPLES fixes are
//!   averaged, and the position is locked and saved (sensor_gps.json).

use super::devices::{Device, now_s};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

const POWER_EVERY: Duration = Duration::from_secs(15);
const POWER_STALE_S: f64 = 90.0;
const SENSOR_EVERY: Duration = Duration::from_secs(30);
const SENSOR_STALE_S: f64 = 150.0;
const GPS_SAMPLES: usize = 10;

#[derive(Default)]
pub struct Pollers {
    /// ip -> ({voltage, display, battery_pct}, at)
    power: Mutex<HashMap<String, (Value, f64)>>,
    /// ip -> ((lat, lon) if fixed, at), from the radios' GPS
    radio_gps: Mutex<HashMap<String, (Option<(f64, f64)>, f64)>>,
    /// ip -> ({version, mode, health, serial, part}, at)
    sensor: Mutex<HashMap<String, (Value, f64)>>,
    /// ip -> {lat, lon, n, at}: locked sensor GPS (sensor_gps.json)
    pub sensor_gps: Mutex<Map<String, Value>>,
    sensor_gps_file: PathBuf,
    sampling: tokio::sync::Mutex<()>,
}

impl Pollers {
    pub fn new(sensor_gps_file: PathBuf) -> Arc<Self> {
        let gps = super::store::load(&sensor_gps_file);
        Arc::new(Self { sensor_gps: Mutex::new(gps), sensor_gps_file, ..Default::default() })
    }

    pub fn power_for(&self, ip: &str, now: f64) -> Value {
        match self.power.lock().expect("power").get(ip) {
            Some((v, at)) if now - at <= POWER_STALE_S => v.clone(),
            _ => Value::Null,
        }
    }

    pub fn sensor_for(&self, ip: &str, now: f64) -> Value {
        match self.sensor.lock().expect("sensor").get(ip) {
            Some((v, at)) if now - at <= SENSOR_STALE_S => v.clone(),
            _ => Value::Null,
        }
    }

    /// Live radio GPS fix, then a locked sensor GPS, then a manual coordinate.
    pub fn location_for(&self, d: &Device, now: f64) -> Value {
        if let Some((Some((lat, lon)), at)) = self.radio_gps.lock().expect("gps").get(&d.ip)
            && now - at <= POWER_STALE_S
        {
            return json!({"lat": lat, "lon": lon, "source": "gps"});
        }
        if let Some(g) = self.sensor_gps.lock().expect("sensor gps").get(&d.ip)
            && let (Some(lat), Some(lon)) = (g.get("lat").and_then(Value::as_f64), g.get("lon").and_then(Value::as_f64))
        {
            return json!({"lat": lat, "lon": lon, "source": "sensor"});
        }
        match (d.lat, d.lon) {
            (Some(lat), Some(lon)) => json!({"lat": lat, "lon": lon, "source": "manual"}),
            _ => Value::Null,
        }
    }
}

// ---- radio power and GPS ----

/// Lat/lon out of the radio's gps_status text ("Fix Mode: No Fix" without a
/// fix; Latitude/Longitude lines with one).
pub fn parse_gps(raw: &str) -> Option<(f64, f64)> {
    static LAT: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static LON: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let lat = LAT.get_or_init(|| regex::Regex::new(r"(?i)Lat(?:itude)?\s*[:=]?\s*(-?\d+\.\d+)").expect("regex"));
    let lon = LON.get_or_init(|| regex::Regex::new(r"(?i)Lon(?:gitude)?\s*[:=]?\s*(-?\d+\.\d+)").expect("regex"));
    let a = lat.captures(raw)?.get(1)?.as_str().parse().ok()?;
    let b = lon.captures(raw)?.get(1)?.as_str().parse().ok()?;
    Some((a, b))
}

/// Accepts any certificate: the radios use self-signed ones.
#[derive(Debug)]
struct AnyCert;

impl rustls::client::danger::ServerCertVerifier for AnyCert {
    fn verify_server_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: &rustls::pki_types::ServerName<'_>,
        _: &[u8],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        Ok(rustls::client::danger::HandshakeSignatureValid::assertion())
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms.supported_schemes()
    }
}

fn insecure_tls() -> Arc<rustls::ClientConfig> {
    static CFG: std::sync::OnceLock<Arc<rustls::ClientConfig>> = std::sync::OnceLock::new();
    CFG.get_or_init(|| {
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        Arc::new(
            rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("TLS versions")
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(AnyCert))
                .with_no_client_auth(),
        )
    })
    .clone()
}

type RadioRead = (HashMap<String, Value>, HashMap<String, Option<(f64, f64)>>);

/// One read of battery and GPS for every radio the gateway manages.
async fn fetch_radio(gateway: &str, user: &str, password: &str) -> anyhow::Result<RadioRead> {
    let url = format!("wss://{gateway}/xxx");
    let connect = tokio_tungstenite::connect_async_tls_with_config(
        url.as_str(),
        None,
        false,
        Some(tokio_tungstenite::Connector::Rustls(insecure_tls())),
    );
    let (mut ws, _) = tokio::time::timeout(Duration::from_secs(5), connect).await??;
    let req = json!({
        "username": user, "password": password, "token": "status-page", "msgtype": "req",
        "command": "network_get", "protocol_version": "1.5.0", "intermediate_responses": true,
        "variables": {"supply_voltage": {}, "supply_battery_percent_display": {}, "gps_status": {}},
    });
    ws.send(Message::Text(req.to_string().into())).await?;
    let (mut pw, mut loc) = (HashMap::new(), HashMap::new());
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(20), ws.next()).await?.ok_or_else(|| anyhow::anyhow!("closed"))??;
        let Message::Text(t) = msg else { continue };
        let reply: Value = serde_json::from_str(t.as_str())?;
        if let Some(list) = reply.get("ip_list").and_then(Value::as_object) {
            for (ip, node) in list {
                let Some(v) = node.get("variables").filter(|v| v.is_object() && !v.as_object().expect("obj").is_empty()) else { continue };
                let val = |k: &str| v.get(k).and_then(|x| x.get("value")).and_then(Value::as_str).unwrap_or("").to_string();
                let (volts, disp) = (val("supply_voltage"), val("supply_battery_percent_display"));
                let pct = disp.trim().trim_end_matches('%').trim().parse::<f64>().ok();
                pw.insert(ip.clone(), json!({"voltage": volts.replace(" Volts", " V"), "display": disp, "battery_pct": pct}));
                let raw = val("gps_status");
                if !raw.is_empty() {
                    loc.insert(ip.clone(), parse_gps(&raw));
                }
            }
        }
        if reply.get("final_status").is_some() {
            return Ok((pw, loc));
        }
    }
}

pub async fn power_loop(p: Arc<Pollers>, devices: Arc<super::devices::Devices>, gateways: Vec<String>, user: String, password: String) {
    loop {
        let radios = devices.list().into_iter().filter(|d| d.group.to_lowercase().starts_with("radio")).map(|d| d.ip);
        let mut seen = std::collections::HashSet::new();
        for gw in gateways.iter().cloned().chain(radios) {
            if !seen.insert(gw.clone()) {
                continue;
            }
            let Ok((pw, loc)) = fetch_radio(&gw, &user, &password).await else { continue };
            if pw.is_empty() && loc.is_empty() {
                continue;
            }
            let now = now_s();
            p.power.lock().expect("power").extend(pw.into_iter().map(|(k, v)| (k, (v, now))));
            p.radio_gps.lock().expect("gps").extend(loc.into_iter().map(|(k, v)| (k, (v, now))));
            break;
        }
        tokio::time::sleep(POWER_EVERY).await;
    }
}

// ---- sensor status and GPS ----

type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

async fn sensor_ws(ip: &str, port: u16) -> anyhow::Result<Ws> {
    let url = format!("ws://{ip}:{port}/api/v2");
    Ok(tokio::time::timeout(Duration::from_secs(5), tokio_tungstenite::connect_async(url.as_str())).await??.0)
}

/// Send a command; the reply with its id (or command name), within 20 messages.
async fn ws_cmd(ws: &mut Ws, cmd: &str, extra: Value) -> anyhow::Result<Option<Value>> {
    let mut m = json!({"command": cmd, "id": cmd});
    if let (Some(o), Some(e)) = (m.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    ws.send(Message::Text(m.to_string().into())).await?;
    for _ in 0..20 {
        let msg = tokio::time::timeout(Duration::from_secs(8), ws.next()).await?.ok_or_else(|| anyhow::anyhow!("closed"))??;
        let Message::Text(t) = msg else { continue };
        let r: Value = serde_json::from_str(t.as_str())?;
        if r.get("id").and_then(Value::as_str) == Some(cmd) || r.get("command").and_then(Value::as_str) == Some(cmd) {
            return Ok(Some(r));
        }
    }
    Ok(None)
}

fn ok_data(r: &Option<Value>) -> Option<&Value> {
    r.as_ref().filter(|r| r.get("ok").and_then(Value::as_bool) == Some(true)).and_then(|r| r.get("data"))
}

/// Software version, detection mode and detector health from one array.
async fn fetch_sensor(ip: &str, port: u16) -> anyhow::Result<Option<Value>> {
    let mut ws = sensor_ws(ip, port).await?;
    let mut rec = Map::new();
    if let Some(d) = ok_data(&ws_cmd(&mut ws, "GetSoftwareVersion", json!({})).await?) {
        rec.insert("version".into(), d.get("version").cloned().unwrap_or(Value::Null));
    }
    if let Some(d) = ok_data(&ws_cmd(&mut ws, "GetMode", json!({})).await?) {
        rec.insert("mode".into(), d.get("mode").cloned().unwrap_or(Value::Null));
    }
    let dets = ws_cmd(&mut ws, "ListDetectors", json!({})).await?;
    let first = dets.as_ref().and_then(|r| r.get("data")).and_then(|d| d.get("detectorIdentifiers")).and_then(Value::as_array)
        .and_then(|a| a.first()).and_then(Value::as_str).map(str::to_string);
    if let Some(id) = first
        && let Some(d) = ok_data(&ws_cmd(&mut ws, "GetDetectorStatus", json!({"detectorIdentifier": id})).await?)
    {
        for (k, src) in [("health", "health"), ("serial", "serial"), ("part", "partNumber")] {
            rec.insert(k.into(), d.get(src).cloned().unwrap_or(Value::Null));
        }
    }
    let _ = ws.close(None).await;
    Ok((!rec.is_empty()).then_some(Value::Object(rec)))
}

fn sensor_ips(devices: &super::devices::Devices) -> Vec<String> {
    devices.list().into_iter().filter(|d| d.group.to_lowercase().starts_with("sensor")).map(|d| d.ip).collect()
}

pub async fn sensor_loop(p: Arc<Pollers>, devices: Arc<super::devices::Devices>, port: u16) {
    loop {
        let ips = sensor_ips(&devices);
        let results = futures_util::future::join_all(ips.iter().map(|ip| async move { (ip.clone(), fetch_sensor(ip, port).await) })).await;
        let now = now_s();
        {
            let mut s = p.sensor.lock().expect("sensor");
            for (ip, r) in results {
                if let Ok(Some(rec)) = r {
                    s.insert(ip, (rec, now));
                }
            }
        }
        tokio::time::sleep(SENSOR_EVERY).await;
    }
}

/// Average GPS_SAMPLES fixes from one array, then stop its GeoPosition stream.
async fn sample_gps(ip: &str, port: u16) -> anyhow::Result<Option<(f64, f64, usize)>> {
    let mut ws = sensor_ws(ip, port).await?;
    let dets = ws_cmd(&mut ws, "ListDetectors", json!({})).await?;
    let Some(det) = dets.as_ref().and_then(|r| r.get("data")).and_then(|d| d.get("detectorIdentifiers")).and_then(Value::as_array)
        .and_then(|a| a.first()).and_then(Value::as_str).map(str::to_string)
    else {
        return Ok(None);
    };
    ws_cmd(&mut ws, "InitGeoPositionStream", json!({"detectorIdentifier": det})).await?;
    let (mut lats, mut lons) = (Vec::new(), Vec::new());
    let read = async {
        while lats.len() < GPS_SAMPLES {
            let msg = tokio::time::timeout(Duration::from_secs(10), ws.next()).await?.ok_or_else(|| anyhow::anyhow!("closed"))??;
            let Message::Text(t) = msg else { continue };
            let m: Value = serde_json::from_str(t.as_str())?;
            let d = m.get("data").cloned().unwrap_or(Value::Null);
            if m.get("stream").and_then(Value::as_str) == Some("GeoPosition")
                && d.get("positionFix").and_then(Value::as_bool).unwrap_or(false)
                && let (Some(a), Some(b)) = (d.get("latitude").and_then(Value::as_f64), d.get("longitude").and_then(Value::as_f64))
            {
                lats.push(a);
                lons.push(b);
            }
        }
        anyhow::Ok(())
    };
    let res = read.await;
    let _ = ws_cmd(&mut ws, "StopGeoPositionStream", json!({"detectorIdentifier": det})).await;
    let _ = ws.close(None).await;
    res?;
    let n = lats.len();
    Ok((n > 0).then(|| (lats.iter().sum::<f64>() / n as f64, lons.iter().sum::<f64>() / n as f64, n)))
}

/// Sample every array's GPS at once, lock and save the positions:
/// {"sampled": arrays tried, "located": arrays that gave a fix}.
pub async fn refresh_sensor_gps(p: &Arc<Pollers>, devices: &super::devices::Devices, port: u16) -> Value {
    let _one_at_a_time = p.sampling.lock().await;
    let ips = sensor_ips(devices);
    let results = futures_util::future::join_all(ips.iter().map(|ip| async move { (ip.clone(), sample_gps(ip, port).await) })).await;
    let now = now_s();
    let mut located = 0;
    {
        let mut g = p.sensor_gps.lock().expect("sensor gps");
        for (ip, r) in results {
            if let Ok(Some((lat, lon, n))) = r {
                g.insert(ip, json!({"lat": lat, "lon": lon, "n": n, "at": now}));
                located += 1;
            }
        }
        if let Err(e) = super::store::save(&p.sensor_gps_file, &*g) {
            tracing::warn!("dashboard: saving sensor GPS: {e}");
        }
    }
    json!({"sampled": ips.len(), "located": located})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radio_gps_text() {
        assert_eq!(parse_gps("Fix Mode: No Fix"), None);
        assert_eq!(parse_gps("Fix Mode: 3D\nLatitude: 25.4965\nLongitude: -80.4009"), Some((25.4965, -80.4009)));
        assert_eq!(parse_gps("lat=25.5 lon=-80.25"), Some((25.5, -80.25)));
    }
}
