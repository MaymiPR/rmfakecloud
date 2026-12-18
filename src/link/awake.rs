//! Keep awake: while a tablet's switch is on, the server holds one SSH connection to it, over whatever way the link
//! reaches it (its address on the home network or USB, else its tailnet address), and every 20 seconds runs the
//! dispatcher's `keep-awake` on it, which brings the pen into range and out again, as the interface counts that as
//! use. Nothing is written to a file on the tablet and nothing is left there: off, or a reboot, ends it. A dropped
//! connection (Wi-Fi asleep, a tailnet path that changed, a reboot) is opened again quietly, waiting longer after
//! each failure. The switch is kept per tablet in its folder, as `keep-awake`, so a server that starts again keeps
//! the tablet awake again.
//!
//! A hold keeps a tablet awake the same way for a while, apart from its switch: a Paprika timer running holds the
//! tablets linked for its account until the timer ends. Holds are counted by holder, kept only in memory (a server
//! that stops lets go of them) and end at their own time, at most `LONGEST_HOLD` from when they were first made: asked
//! again, a hold never goes past that, and one that ended starts again only after its holder let go of it. Only the
//! account the tablet's link is for (its `cloud_uid`) may hold it. Neither a hold nor the switch turns the other off.

use super::{Conn, LinkError, Links, KEEP_AWAKE_DISPATCHER};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// How often the pen comes near: well inside the shortest sleep timeout the tablet offers.
const POKE: Duration = Duration::from_millis(if cfg!(test) { 200 } else { 20_000 });
/// The wait after the first failure to reach the tablet, doubled after each one up to `LONGEST_WAIT`.
const FIRST_WAIT: Duration = Duration::from_millis(if cfg!(test) { 100 } else { 5_000 });
const LONGEST_WAIT: Duration = Duration::from_millis(if cfg!(test) { 400 } else { 300_000 });
/// One poke's time limit: it writes a few events.
const POKE_LIMIT: Duration = Duration::from_secs(15);
/// The switch says awake while the last poke that worked is at most this old: three pokes.
const AWAKE_WITHIN: u64 = if cfg!(test) { 1 } else { 60 };
/// The longest a hold keeps a tablet awake, whatever its holder asks.
const LONGEST_HOLD: u64 = 4 * 3600;
/// The file in the tablet's folder that says its switch is on.
const SWITCH: &str = "keep-awake";

/// The holds on tablets, by device, then by holder: when each was first made and when it ends, in seconds since 1970.
pub(crate) type Holds = std::collections::HashMap<String, std::collections::HashMap<String, (u64, u64)>>;

/// How keeping a tablet awake goes, for its page.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Awake {
    /// when the last poke worked, in seconds since 1970, or 0
    pub at: u64,
    /// the pen's input device the last poke went to ("event2")
    pub pen: String,
    /// why the last try did not work, or empty
    pub error: String,
}

/// A tablet kept awake: its task, and how it goes.
pub(crate) struct Keeper {
    task: tokio::task::AbortHandle,
    state: Arc<Mutex<Awake>>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Links {
    /// Whether the tablet's switch is on.
    pub fn keep_awake_on(&self, device: &str) -> bool {
        self.folder(device).join(SWITCH).is_file()
    }

    /// The switch as the page shows it: on or off as the owner set it, and whether the tablet is awake now, as the
    /// last poke says, never assumed: `awake` only while a poke worked in the last minute. `heldUntil`: when the
    /// longest hold ends, in seconds since 1970, or 0.
    pub fn keep_awake_state(&self, device: &str) -> serde_json::Value {
        let on = self.keep_awake_on(device);
        let held = self.held_until(device);
        let state = self.keepers.lock().unwrap().get(device).map(|k| k.state.lock().unwrap().clone()).unwrap_or_default();
        let awake = (on || held > 0) && state.at > 0 && now().saturating_sub(state.at) <= AWAKE_WITHIN;
        serde_json::json!({"on": on, "awake": awake, "at": state.at, "pen": state.pen, "error": if awake { "" } else { state.error.as_str() }, "heldUntil": held})
    }

    /// When the tablet's longest hold that has not ended ends, in seconds since 1970, or 0 without one.
    pub fn held_until(&self, device: &str) -> u64 {
        let t = now();
        self.holds.lock().unwrap().get(device).and_then(|h| h.values().map(|(_, until)| *until).filter(|u| *u > t).max()).unwrap_or(0)
    }

    /// Whether the tablet is to be kept awake: its switch is on, or a hold has not ended.
    fn wanted(&self, device: &str) -> bool {
        self.keep_awake_on(device) || self.held_until(device) > 0
    }

    /// `holder`, for `account`, keeps a linked tablet awake until `until` (seconds since 1970), at most `LONGEST_HOLD`
    /// from when its hold was first made; asked again, the hold moves to the new time within that. False, and nothing
    /// held, for a tablet that is not linked, whose link is not for `account`, whose dispatcher cannot keep it awake,
    /// or whose hold by `holder` reached its limit (until `release_awake`).
    pub fn hold_awake(self: &Arc<Self>, device: &str, account: &str, holder: &str, until: u64) -> bool {
        let Some(info) = self.info(device).filter(|i| i.linked) else { return false };
        if account.is_empty() || info.cloud_uid != account {
            return false;
        }
        if info.dispatcher != 0 && info.dispatcher < KEEP_AWAKE_DISPATCHER {
            return false;
        }
        let t = now();
        let (made, until) = {
            let mut holds = self.holds.lock().unwrap();
            let mine = holds.entry(device.to_string()).or_default();
            let made = mine.get(holder).map(|(made, _)| *made);
            let first = made.unwrap_or(t);
            let until = until.min(first + LONGEST_HOLD);
            mine.insert(holder.to_string(), (first, until));
            (made, until)
        };
        if made.is_none() {
            tracing::info!(target: "audit", "tablet link: device {device}: kept awake by {holder}");
        }
        if until <= t {
            return false;
        }
        self.start_keeper(device);
        true
    }

    /// Makes `holder`'s hold on the tablet as if it was made `secs` earlier: the limit, without waiting four hours.
    #[cfg(test)]
    pub(crate) fn age_hold(&self, device: &str, holder: &str, secs: u64) {
        if let Some((made, until)) = self.holds.lock().unwrap().get_mut(device).and_then(|h| h.get_mut(holder)) {
            *made -= secs;
            *until = (*until).min(*made + LONGEST_HOLD);
        }
    }

    /// `holder` lets go of the tablet; with no hold left and the switch off, the tablet is no longer kept awake, at once.
    pub fn release_awake(&self, device: &str, holder: &str) {
        let had = {
            let mut holds = self.holds.lock().unwrap();
            let had = holds.get_mut(device).and_then(|h| h.remove(holder)).is_some();
            if holds.get(device).is_some_and(|h| h.is_empty()) {
                holds.remove(device);
            }
            had
        };
        if had {
            tracing::info!(target: "audit", "tablet link: device {device}: no longer kept awake by {holder}");
        }
        if !self.wanted(device) {
            self.stop_keeper(device);
        }
    }

    /// Turns the switch on or off. On keeps it in the tablet's folder and starts keeping the tablet awake; off removes
    /// it and stops at once, so no further poke is sent.
    pub fn set_keep_awake(self: &Arc<Self>, device: &str, on: bool) -> Result<(), LinkError> {
        let info = self.info(device).filter(|i| i.linked).ok_or(LinkError::NotLinked)?;
        if on && info.dispatcher != 0 && info.dispatcher < KEEP_AWAKE_DISPATCHER {
            return Err(LinkError::Outdated);
        }
        let path = self.folder(device).join(SWITCH);
        if on {
            crate::storage::write_atomic(&path, b"on\n").map_err(|e| LinkError::Failed(format!("cannot keep the switch: {e}")))?;
            self.start_keeper(device);
        } else {
            match std::fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(LinkError::Failed(format!("cannot keep the switch: {e}"))),
            }
            // a hold keeps the tablet awake on its own
            if !self.wanted(device) {
                self.stop_keeper(device);
            }
        }
        tracing::info!(target: "audit", "tablet link: device {device}: keep awake {}", if on { "on" } else { "off" });
        Ok(())
    }

    /// Starts keeping every linked tablet whose switch is on awake: when the server starts.
    pub fn start_keepers(self: &Arc<Self>) {
        for (device, info) in self.all() {
            if info.linked && self.keep_awake_on(&device) {
                self.start_keeper(&device);
            }
        }
    }

    fn start_keeper(self: &Arc<Self>, device: &str) {
        let mut keepers = self.keepers.lock().unwrap();
        if keepers.get(device).is_some_and(|k| !k.task.is_finished()) {
            return;
        }
        let state = Arc::new(Mutex::new(Awake::default()));
        let task = tokio::spawn(keep(Arc::downgrade(self), device.to_string(), state.clone())).abort_handle();
        keepers.insert(device.to_string(), Keeper { task, state });
    }

    /// Stops keeping the tablet awake, at once: its connection closes with its task.
    pub(crate) fn stop_keeper(&self, device: &str) {
        if let Some(k) = self.keepers.lock().unwrap().remove(device) {
            k.task.abort();
        }
    }
}

/// One connection to the tablet, the way the link reaches it, with the dispatcher's version checked.
async fn open(links: &Links, device: &str) -> Result<Conn, LinkError> {
    let info = links.info(device).filter(|i| i.linked).ok_or(LinkError::NotLinked)?;
    let key = links.key(device)?;
    let mut conn = Links::reach(&info).await?;
    conn.key(&key).await?;
    let (_, dispatcher, _) = super::status(&mut conn).await?;
    if dispatcher < KEEP_AWAKE_DISPATCHER {
        conn.close().await;
        return Err(LinkError::Outdated);
    }
    Ok(conn)
}

/// Keeps the tablet awake while its switch is on and its link is there; ends when the server lets go of the links.
async fn keep(links: std::sync::Weak<Links>, device: String, state: Arc<Mutex<Awake>>) {
    let mut wait = FIRST_WAIT;
    loop {
        let error = {
            let Some(l) = links.upgrade() else { return };
            if !l.wanted(&device) || !l.info(&device).is_some_and(|i| i.linked) {
                return;
            }
            match open(&l, &device).await {
                Ok(mut conn) => {
                    drop(l);
                    let why = loop {
                        match conn.run_for("keep-awake", b"", POKE_LIMIT).await {
                            Ok(out) if out.code == Some(0) => {
                                // "homecloud-link keep-awake event2", or "... busy event2" when the pen was in use and
                                // nothing was sent: the pen keeps the tablet awake then
                                let pen = out.stdout.split_whitespace().last().unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric()).take(16).collect();
                                *state.lock().unwrap() = Awake { at: now(), pen, error: String::new() };
                                wait = FIRST_WAIT;
                            }
                            Ok(out) => break reason(&out.stderr),
                            Err(e) => break e.to_string(),
                        }
                        tokio::time::sleep(POKE).await;
                        // a hold that ended, with the switch off: no further poke
                        if !links.upgrade().is_some_and(|l| l.wanted(&device)) {
                            conn.close().await;
                            return;
                        }
                    };
                    conn.close().await;
                    why
                }
                Err(e) => e.to_string(),
            }
        };
        state.lock().unwrap().error = error;
        tokio::time::sleep(wait).await;
        wait = (wait * 2).min(LONGEST_WAIT);
    }
}

/// The dispatcher's reason, as the page shows it.
fn reason(stderr: &str) -> String {
    let why = stderr.lines().find_map(|l| l.strip_prefix("homecloud-link: ")).unwrap_or("the tablet did not take the pen's events");
    if why == "no pen input device" {
        "The tablet has no pen input device.".into()
    } else {
        super::sentence(why)
    }
}
