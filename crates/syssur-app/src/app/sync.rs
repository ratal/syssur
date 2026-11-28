use super::SyssurApp;
use ewebsock::{WsEvent, WsMessage, WsReceiver, WsSender};
use syssur_collab::SyncMessage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConnStatus {
    Offline,
    Connecting,
    Online,
}

pub(crate) struct WsClient {
    pub(crate) sender: WsSender,
    pub(crate) receiver: WsReceiver,
}

impl SyssurApp {
    pub(crate) fn connect_ws(&mut self, now: f64) {
        self.last_reconnect_attempt = now;
        match ewebsock::connect(&self.ws_url, ewebsock::Options::default()) {
            Ok((sender, receiver)) => {
                self.ws_client = Some(WsClient { sender, receiver });
                self.conn_status = ConnStatus::Connecting;
                self.auto_reconnect = true;
                self.status_line = format!("Connecting to {}...", self.ws_url);
            }
            Err(err) => {
                self.ws_client = None;
                self.conn_status = ConnStatus::Offline;
                self.status_line = format!("WebSocket error: {err}");
            }
        }
    }

    pub(crate) fn disconnect_ws(&mut self) {
        self.ws_client = None;
        self.conn_status = ConnStatus::Offline;
        self.auto_reconnect = false;
        self.status_line = "Disconnected (offline edits buffered in Loro CRDT)".to_string();
    }

    pub(crate) fn send_sync_msg(&mut self, msg: &SyncMessage) {
        if let Some(client) = &mut self.ws_client {
            if self.conn_status == ConnStatus::Online {
                if let Ok(json) = serde_json::to_string(msg) {
                    client.sender.send(WsMessage::Text(json));
                }
            }
        }
    }

    pub(crate) fn poll_ws(&mut self, now: f64) {
        let mut events = Vec::new();
        if let Some(client) = &self.ws_client {
            while let Some(ev) = client.receiver.try_recv() {
                events.push(ev);
            }
        } else if self.auto_reconnect && (now - self.last_reconnect_attempt) > 3.0 {
            self.connect_ws(now);
            return;
        }

        let mut changed = false;
        let mut dropped = false;
        for ev in events {
            match ev {
                WsEvent::Opened => {
                    self.conn_status = ConnStatus::Online;
                    self.status_line = format!("Connected to {}", self.ws_url);
                    let hello = SyncMessage::Hello {
                        versions: self.collab.encode_versions(),
                    };
                    self.send_sync_msg(&hello);
                }
                WsEvent::Message(WsMessage::Text(txt)) => {
                    if let Ok(msg) = serde_json::from_str::<SyncMessage>(&txt) {
                        match msg {
                            SyncMessage::Hello { versions } => {
                                if let Ok(deltas) = self.collab.compute_missing_deltas(&versions) {
                                    let count = deltas.len();
                                    for (file, bytes) in deltas {
                                        self.send_sync_msg(&SyncMessage::Delta { file, bytes });
                                    }
                                    if count > 0 {
                                        self.status_line =
                                            format!("Reconciled {count} offline file delta(s)");
                                    }
                                }
                            }
                            SyncMessage::Delta { file, bytes } => {
                                if self.collab.import_file_delta(&file, &bytes).is_ok() {
                                    changed = true;
                                }
                            }
                            SyncMessage::CommitResult { commit_id, files } => {
                                self.status_line = format!(
                                    "Git snapshot committed: {commit_id} ({} .sysml files)",
                                    files.len()
                                );
                            }
                            SyncMessage::SnapshotRequest { .. }
                            | SyncMessage::CommitSnapshot { .. }
                            | SyncMessage::Presence(_) => {}
                        }
                    }
                }
                WsEvent::Closed | WsEvent::Error(_) => {
                    dropped = true;
                }
                WsEvent::Message(_) => {}
            }
        }

        if dropped {
            self.ws_client = None;
            self.conn_status = ConnStatus::Offline;
            self.last_reconnect_attempt = now;
            self.status_line = if self.auto_reconnect {
                "Connection lost — buffering locally, auto-reconnecting...".to_string()
            } else {
                "Disconnected".to_string()
            };
        }

        if changed {
            self.reparse_and_relayout();
        }
    }

}
