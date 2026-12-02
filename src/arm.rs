//! Armed / disarmed: s2m's master switch, set from the dashboard's ARM and
//! DISARM buttons and kept in `arm.json` in the dashboard folder, so a
//! restart comes back the way it was left. Armed (the default) is normal
//! running. Disarmed, s2m closes the arrays' websockets and sends nothing
//! out: no CoT to FAAD, TAK or a camera, no MEDUSA or REST. So nothing new is
//! detected, logged or recorded, while CoT in (the SA multicast and the
//! unicast FAAD ports) stays open: the T-30 checks of the arrays' status and
//! the inbound traffic run disarmed without filling the detection events.
//! The simulator and re-tracks still run, on the map only; outputs to this
//! machine itself (the sim camera) still work.

use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::watch;

pub struct Arm {
    tx: watch::Sender<bool>,
    file: Option<PathBuf>,
    /// When it was last armed or disarmed (epoch s); also serialises set().
    since: Mutex<Option<f64>>,
}

fn now_s() -> f64 {
    chrono::Utc::now().timestamp_millis() as f64 / 1000.0
}

impl Arm {
    /// The state saved in `file` (missing or unreadable: armed). No file:
    /// always armed unless set, and nothing saved.
    pub fn load(file: Option<PathBuf>) -> Arc<Self> {
        let saved: Value = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
        let armed = saved["armed"].as_bool().unwrap_or(true);
        if !armed {
            tracing::warn!("s2m is DISARMED (as it was left): arrays not connected, nothing sent out. ARM it from the dashboard.");
        }
        Arc::new(Self { tx: watch::channel(armed).0, file, since: Mutex::new(saved["since"].as_f64()) })
    }

    pub fn armed(&self) -> bool {
        *self.tx.borrow()
    }

    /// Follow the state: the receiver's first value is the current one.
    pub fn subscribe(&self) -> watch::Receiver<bool> {
        self.tx.subscribe()
    }

    /// Arm (true) or disarm; saved before anything changes. Whether it changed.
    pub fn set(&self, on: bool) -> std::io::Result<bool> {
        let mut since = self.since.lock().expect("arm");
        if self.armed() == on {
            return Ok(false);
        }
        let t = now_s();
        if let Some(f) = &self.file {
            let tmp = f.with_extension("json.tmp");
            std::fs::write(&tmp, json!({"armed": on, "since": t}).to_string())?;
            std::fs::rename(&tmp, f)?;
        }
        *since = Some(t);
        self.tx.send_replace(on);
        if on {
            tracing::warn!("ARMED: connecting the arrays, sending detections out");
        } else {
            tracing::warn!("DISARMED: arrays disconnected, nothing sent out (CoT in stays open)");
        }
        Ok(true)
    }

    pub fn status(&self) -> Value {
        json!({"armed": self.armed(), "since": *self.since.lock().expect("arm")})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_and_restored() {
        let dir = std::env::temp_dir().join(format!("s2m-arm-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("arm.json");
        let a = Arm::load(Some(f.clone()));
        assert!(a.armed(), "no file: armed");
        let mut rx = a.subscribe();
        assert!(*rx.borrow_and_update());
        assert!(a.set(false).unwrap());
        assert!(!a.set(false).unwrap(), "already disarmed");
        assert!(rx.has_changed().unwrap() && !*rx.borrow_and_update());
        assert!(!Arm::load(Some(f.clone())).armed(), "a restart stays disarmed");
        a.set(true).unwrap();
        assert!(Arm::load(Some(f)).armed());
        assert!(Arm::load(None).armed());
        std::fs::remove_dir_all(&dir).ok();
    }
}
