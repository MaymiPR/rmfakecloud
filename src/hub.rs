//! Notification hub: pushes sync / document / screenshare events to the websockets of a user's devices.

use crate::util::{b64, now_rfc3339nano};
use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// Messages queued per device before notifications are dropped (a stuck socket must not block the others).
const CLIENT_BUFFER: usize = 64;

#[allow(clippy::ptr_arg)]
fn empty(s: &String) -> bool {
    s.is_empty()
}
fn not(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Attributes {
    #[serde(rename = "auth0UserID")]
    pub auth0_user_id: String,
    #[serde(skip_serializing_if = "not")]
    pub bookmarked: bool,
    #[serde(rename = "deviceID", skip_serializing_if = "empty")]
    pub device_id: String,
    #[serde(rename = "deviceName", skip_serializing_if = "empty")]
    pub device_name: String,
    pub event: String,
    #[serde(skip_serializing_if = "empty")]
    pub id: String,
    #[serde(skip_serializing_if = "empty")]
    pub parent: String,
    #[serde(rename = "sourceDeviceDesc")]
    pub source_device_desc: String,
    #[serde(rename = "sourceDeviceID")]
    pub source_device_id: String,
    #[serde(rename = "type", skip_serializing_if = "empty")]
    pub typ: String,
    #[serde(skip_serializing_if = "empty")]
    pub version: String,
    #[serde(rename = "vissibleName", skip_serializing_if = "empty")]
    pub vissible_name: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct NotificationMessage {
    pub attributes: Attributes,
    #[serde(skip_serializing_if = "empty")]
    pub data: String,
    #[serde(rename = "messageId", skip_serializing_if = "empty")]
    pub message_id: String,
    #[serde(rename = "message_id", skip_serializing_if = "empty")]
    pub message_id2: String,
    #[serde(rename = "messageid", skip_serializing_if = "empty")]
    pub message_id3: String,
    #[serde(rename = "publishTime", skip_serializing_if = "empty")]
    pub publish_time: String,
    #[serde(rename = "publish_time", skip_serializing_if = "empty")]
    pub publish_time2: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct WsMessage {
    pub message: NotificationMessage,
    #[serde(skip_serializing_if = "empty")]
    pub subscription: String,
}

pub const DOC_ADDED: &str = "DocAdded";
pub const DOC_DELETED: &str = "DocDeleted";
pub const SYNC_COMPLETE: &str = "SyncComplete";
pub const SEARCH_INDEX_UPDATED: &str = "SearchIndexUpdated";
pub const PASSCODE_RESET_APPROVED: &str = "PasscodeResetApproved";
pub const SCREENSHARE_MESSAGE: &str = "ScreenshareMessage";
pub const SCREENSHARE_ROOM_CREATED: &str = "ScreenshareRoomCreated";

#[derive(Clone, Debug, Default)]
pub struct DocumentNotification {
    pub id: String,
    pub typ: String,
    pub version: i64,
    pub parent: String,
    pub name: String,
}

struct Client {
    id: u64,
    device_id: String,
    tx: mpsc::Sender<Arc<String>>,
}

#[derive(Default)]
pub struct Hub {
    clients: Mutex<HashMap<String, Vec<Client>>>,
    next_id: AtomicU64,
}

fn nano_id() -> String {
    chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default().to_string()
}

impl Hub {
    pub fn new() -> Arc<Hub> {
        Arc::new(Hub::default())
    }

    pub fn client_count(&self) -> usize {
        self.clients.lock().unwrap().values().map(|v| v.len()).sum()
    }

    /// Registers a websocket; returns its id and the queue of serialized messages to write.
    pub fn connect(&self, uid: &str, device_id: &str) -> (u64, mpsc::Receiver<Arc<String>>) {
        let (tx, rx) = mpsc::channel(CLIENT_BUFFER);
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.clients.lock().unwrap().entry(uid.to_string()).or_default().push(Client { id, device_id: device_id.to_string(), tx });
        (id, rx)
    }

    pub fn disconnect(&self, uid: &str, id: u64) {
        let mut all = self.clients.lock().unwrap();
        if let Some(list) = all.get_mut(uid) {
            list.retain(|c| c.id != id);
            if list.is_empty() {
                all.remove(uid);
            }
        }
    }

    /// Sends to all devices of the user except the sender; `to` narrows it to a single device.
    fn send(&self, uid: &str, from: &str, to: &str, msg: &WsMessage) {
        let Ok(text) = serde_json::to_string(msg) else { return };
        let text = Arc::new(text);
        let all = self.clients.lock().unwrap();
        for c in all.get(uid).map(|v| v.as_slice()).unwrap_or(&[]) {
            if c.device_id == from || (!to.is_empty() && c.device_id != to) {
                continue;
            }
            if c.tx.try_send(text.clone()).is_err() {
                tracing::warn!("dropping notification for device {}", c.device_id);
            }
        }
    }

    pub fn notify_sync(&self, uid: &str, device_id: &str) -> String {
        let msgid = nano_id();
        let msg = WsMessage {
            message: NotificationMessage {
                message_id3: msgid.clone(),
                attributes: Attributes { auth0_user_id: uid.into(), event: SYNC_COMPLETE.into(), source_device_id: device_id.into(), ..Default::default() },
                ..Default::default()
            },
            ..Default::default()
        };
        self.send(uid, device_id, "", &msg);
        msgid
    }

    /// Tells the user's tablets that their search index has new pages to fetch.
    pub fn notify_search_index(&self, uid: &str) {
        let msg = WsMessage {
            message: NotificationMessage {
                message_id3: nano_id(),
                attributes: Attributes { auth0_user_id: uid.into(), event: SEARCH_INDEX_UPDATED.into(), ..Default::default() },
                ..Default::default()
            },
            ..Default::default()
        };
        self.send(uid, "", "", &msg);
    }

    pub fn notify(&self, uid: &str, device_id: &str, doc: &DocumentNotification, event: &str) {
        let ts = now_rfc3339nano();
        let id = uuid::Uuid::new_v4().to_string();
        let msg = WsMessage {
            message: NotificationMessage {
                message_id: id.clone(),
                message_id2: id.clone(),
                message_id3: id,
                attributes: Attributes {
                    auth0_user_id: uid.into(),
                    event: event.into(),
                    source_device_desc: "some-client".into(),
                    source_device_id: device_id.into(),
                    id: doc.id.clone(),
                    typ: doc.typ.clone(),
                    version: doc.version.to_string(),
                    vissible_name: doc.name.clone(),
                    parent: doc.parent.clone(),
                    ..Default::default()
                },
                publish_time: ts.clone(),
                publish_time2: ts,
                ..Default::default()
            },
            subscription: "dummy-subscription".into(),
        };
        self.send(uid, device_id, "", &msg);
    }

    pub fn notify_passcode_reset(&self, uid: &str, device_id: &str, device_name: &str, request_id: &str) {
        let msg = WsMessage {
            message: NotificationMessage {
                message_id3: nano_id(),
                data: b64(PASSCODE_RESET_APPROVED.as_bytes()),
                attributes: Attributes {
                    auth0_user_id: uid.into(),
                    device_id: device_id.into(),
                    device_name: device_name.into(),
                    event: PASSCODE_RESET_APPROVED.into(),
                    id: request_id.into(),
                    version: "1".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
            ..Default::default()
        };
        self.send(uid, "", "", &msg);
    }

    fn screenshare(&self, event: &str, uid: &str, from: &str, to: &str, payload: &Value) {
        let id = uuid::Uuid::new_v4().to_string();
        let ts = now_rfc3339nano();
        let msg = WsMessage {
            message: NotificationMessage {
                message_id: id.clone(),
                message_id2: id.clone(),
                message_id3: id,
                attributes: Attributes { auth0_user_id: uid.into(), event: event.into(), source_device_id: from.into(), ..Default::default() },
                publish_time: ts.clone(),
                publish_time2: ts,
                data: b64(payload.to_string().as_bytes()),
            },
            ..Default::default()
        };
        self.send(uid, from, to, &msg);
    }

    pub fn notify_screenshare(&self, uid: &str, from: &str, payload: &Value) {
        self.screenshare(SCREENSHARE_MESSAGE, uid, from, "", payload);
    }

    pub fn notify_screenshare_to(&self, uid: &str, from: &str, to: &str, payload: &Value) {
        self.screenshare(SCREENSHARE_MESSAGE, uid, from, to, payload);
    }

    pub fn notify_screenshare_room_created(&self, uid: &str, from: &str, room_id: &str) {
        self.screenshare(SCREENSHARE_ROOM_CREATED, uid, from, "", &serde_json::json!({ "roomId": room_id }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn search_news_reaches_every_tablet_of_the_user() {
        let hub = Hub::new();
        let (_, mut a) = hub.connect("u", "dev-a");
        let (_, mut other) = hub.connect("other", "dev-c");
        hub.notify_search_index("u");
        let got: Value = serde_json::from_str(&a.recv().await.unwrap()).unwrap();
        assert_eq!(got["message"]["attributes"]["event"], "SearchIndexUpdated");
        assert!(other.try_recv().is_err());
    }

    #[tokio::test]
    async fn routes_to_other_devices_only() {
        let hub = Hub::new();
        let (a_id, mut a) = hub.connect("u", "dev-a");
        let (_b_id, mut b) = hub.connect("u", "dev-b");
        let (_o_id, mut other) = hub.connect("other", "dev-c");
        assert_eq!(hub.client_count(), 3);

        hub.notify_sync("u", "dev-a");
        let got: Value = serde_json::from_str(&b.recv().await.unwrap()).unwrap();
        assert_eq!(got["message"]["attributes"]["event"], "SyncComplete");
        assert_eq!(got["message"]["attributes"]["sourceDeviceID"], "dev-a");
        assert!(got["message"].get("messageId").is_none() && got.get("subscription").is_none());
        assert!(a.try_recv().is_err() && other.try_recv().is_err());

        hub.notify_screenshare_to("u", "web", "dev-a", &serde_json::json!({"type": "answer"}));
        assert!(a.try_recv().is_ok() && b.try_recv().is_err());

        hub.disconnect("u", a_id);
        assert_eq!(hub.client_count(), 2);
    }

    #[tokio::test]
    async fn slow_client_does_not_block() {
        let hub = Hub::new();
        let (_id, _rx) = hub.connect("u", "slow");
        for _ in 0..(CLIENT_BUFFER + 10) {
            hub.notify_sync("u", "x");
        }
    }

    #[test]
    fn doc_message_shape_matches_go() {
        let hub = Hub::new();
        let (_i, mut rx) = hub.connect("u", "d");
        hub.notify("u", "web", &DocumentNotification { id: "1".into(), typ: "DocumentType".into(), version: 2, parent: "p".into(), name: "n".into() }, DOC_ADDED);
        let got: Value = serde_json::from_str(&rx.try_recv().unwrap()).unwrap();
        let keys: Vec<&String> = got["message"]["attributes"].as_object().unwrap().keys().collect();
        assert_eq!(keys, ["auth0UserID", "event", "id", "parent", "sourceDeviceDesc", "sourceDeviceID", "type", "version", "vissibleName"]);
        assert_eq!(got["subscription"], "dummy-subscription");
        assert_eq!(got["message"]["messageId"], got["message"]["message_id"]);
    }
}
