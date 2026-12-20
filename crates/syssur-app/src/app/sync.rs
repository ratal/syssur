use super::SyssurApp;
use crate::ui::inspector::SelectedTarget;
use ewebsock::{WsEvent, WsMessage, WsReceiver, WsSender};
use syssur_collab::{color_for_user_id, SyncMessage, UserPresence};

const PRESENCE_STALE_TIMEOUT_SECS: f64 = 15.0;
const PRESENCE_CURSOR_THROTTLE_SECS: f64 = 0.15;
const PRESENCE_HEARTBEAT_SECS: f64 = 5.0;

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
    pub(crate) fn build_local_presence(&self) -> UserPresence {
        let active_tab = self.active_view_tab.and_then(|id| self.view_tabs.get(&id));
        let active_view = active_tab.map(|t| t.title.clone());
        let cursor_world = active_tab
            .and_then(|t| t.canvas.last_hover_world)
            .map(|p| [p.x.round() as i32, p.y.round() as i32]);

        let selected_instance = active_tab
            .and_then(|t| t.canvas.selected.as_ref())
            .map(|p| p.canonical_key())
            .or_else(|| match &self.inspector.selected_target {
                SelectedTarget::Node { path, .. } => Some(path.canonical_key()),
                SelectedTarget::Port { node_key, .. } => Some(node_key.clone()),
                SelectedTarget::Element(id) => Some(id.as_str().to_string()),
                SelectedTarget::Edge { source, target, .. } => {
                    Some(format!("{source} -> {target}"))
                }
                SelectedTarget::LibraryItem {
                    package_name,
                    symbol_name,
                    ..
                } => Some(
                    symbol_name
                        .as_deref()
                        .map(|s| format!("{package_name}::{s}"))
                        .unwrap_or_else(|| package_name.clone()),
                ),
                SelectedTarget::None => None,
            });

        let display_name = {
            let trimmed = self.net.local_display_name.trim();
            if trimmed.is_empty() {
                self.net.local_user_id.clone()
            } else {
                trimmed.to_string()
            }
        };

        UserPresence {
            user_id: self.net.local_user_id.clone(),
            display_name,
            active_file: (!self.active_file.is_empty()).then(|| self.active_file.clone()),
            selected_instance,
            color_rgb: self.net.local_user_color,
            active_view,
            cursor_world,
        }
    }

    pub(crate) fn handle_incoming_presence(&mut self, mut presence: UserPresence, now: f64) {
        if presence.user_id.is_empty() || presence.user_id == self.net.local_user_id {
            return;
        }
        if presence.color_rgb == [0, 0, 0] {
            presence.color_rgb = color_for_user_id(&presence.user_id);
        }
        let uid = presence.user_id.clone();
        self.collab.presences.insert(uid.clone(), presence);
        self.net.presence_last_seen.insert(uid, now);
    }

    pub(crate) fn prune_stale_presences(&mut self, now: f64) {
        let stale: Vec<String> = self
            .net
            .presence_last_seen
            .iter()
            .filter_map(|(uid, last)| {
                ((now - *last) > PRESENCE_STALE_TIMEOUT_SECS).then_some(uid.clone())
            })
            .collect();
        for uid in stale {
            self.net.presence_last_seen.remove(&uid);
            self.collab.presences.remove(&uid);
        }
    }

    fn clear_presences(&mut self) {
        self.collab.presences.clear();
        self.net.presence_last_seen.clear();
        self.net.last_sent_presence = None;
    }

    pub(crate) fn publish_presence(&mut self, now: f64) {
        if self.net.conn_status != ConnStatus::Online {
            return;
        }
        let current = self.build_local_presence();
        let should_send = match &self.net.last_sent_presence {
            None => true,
            Some(prev) => {
                let semantic_changed = prev.display_name != current.display_name
                    || prev.active_file != current.active_file
                    || prev.selected_instance != current.selected_instance
                    || prev.active_view != current.active_view;
                let cursor_changed = prev.cursor_world != current.cursor_world;
                semantic_changed
                    || (cursor_changed
                        && (now - self.net.last_presence_sent) >= PRESENCE_CURSOR_THROTTLE_SECS)
                    || (now - self.net.last_presence_sent) >= PRESENCE_HEARTBEAT_SECS
            }
        };

        if should_send {
            self.send_sync_msg(&SyncMessage::Presence(current.clone()));
            self.net.last_presence_sent = now;
            self.net.last_sent_presence = Some(current);
        }
    }

    pub(crate) fn connect_ws(&mut self, now: f64) {
        self.net.last_reconnect_attempt = now;
        let url_with_auth = crate::ui::governance::ws_url_with_token(
            &self.net.ws_url,
            &self.modals.governance.auth_token,
        );
        match ewebsock::connect(&url_with_auth, ewebsock::Options::default()) {
            Ok((sender, receiver)) => {
                self.net.ws_client = Some(WsClient { sender, receiver });
                self.net.conn_status = ConnStatus::Connecting;
                self.net.auto_reconnect = true;
                self.status_line = format!("Connecting to {}...", self.net.ws_url);
            }
            Err(err) => {
                self.net.ws_client = None;
                self.net.conn_status = ConnStatus::Offline;
                self.clear_presences();
                self.modals.governance.clear_session();
                self.status_line = format!("WebSocket error: {err}");
            }
        }
    }

    pub(crate) fn disconnect_ws(&mut self) {
        self.net.ws_client = None;
        self.net.conn_status = ConnStatus::Offline;
        self.net.auto_reconnect = false;
        self.clear_presences();
        self.modals.governance.clear_session();
        self.status_line = "Disconnected (offline edits buffered in Loro CRDT)".to_string();
    }

    pub(crate) fn is_file_read_only(&self, file: &str) -> bool {
        self.net.conn_status == ConnStatus::Online
            && (self.modals.governance.is_viewer()
                || self.modals.governance.read_only_files.contains(file))
    }

    pub(crate) fn apply_server_sync_message(&mut self, msg: SyncMessage, now: f64) -> bool {
        match msg {
            SyncMessage::Hello { versions } => {
                if !self.modals.governance.is_viewer() {
                    if let Ok(deltas) = self.collab.compute_missing_deltas(&versions) {
                        let mut count = 0usize;
                        for (file, bytes) in deltas {
                            if self.modals.governance.read_only_files.contains(&file) {
                                continue;
                            }
                            self.send_sync_msg(&SyncMessage::Delta { file, bytes });
                            count += 1;
                        }
                        if count > 0 {
                            self.status_line = format!("Reconciled {count} offline file delta(s)");
                        }
                    }
                }
                false
            }
            SyncMessage::Delta { file, bytes } => {
                self.modals.governance.read_only_files.remove(&file);
                self.collab.import_file_delta(&file, &bytes).is_ok()
            }
            SyncMessage::CommitResult { commit_id, files } => {
                self.status_line = format!(
                    "Git snapshot committed: {commit_id} ({} .sysml files)",
                    files.len()
                );
                false
            }
            SyncMessage::Presence(presence) => {
                self.handle_incoming_presence(presence, now);
                false
            }
            SyncMessage::PolicyInfo {
                role,
                default_visibility,
                packages,
            } => {
                self.modals
                    .governance
                    .apply_ws_policy_info(&role, &default_visibility, &packages);
                self.status_line =
                    format!("Server policy active: role={role} ({default_visibility})");
                false
            }
            SyncMessage::ReadOnlySnapshot { file, content } => {
                self.modals.governance.read_only_files.insert(file.clone());
                let updated = if self.collab.files.contains_key(&file) {
                    self.collab.set_file_text(&file, &content).is_ok()
                } else {
                    self.collab.open_file(&file, &content).is_ok()
                };
                if self.active_file.is_empty() {
                    self.active_file = file;
                }
                updated
            }
            SyncMessage::Error { code, message } => {
                self.status_line = format!("Server [{code}]: {message}");
                false
            }
            SyncMessage::SnapshotRequest { .. } | SyncMessage::CommitSnapshot { .. } => false,
        }
    }

    pub(crate) fn send_sync_msg(&mut self, msg: &SyncMessage) {
        if let Some(client) = &mut self.net.ws_client {
            if self.net.conn_status == ConnStatus::Online {
                if let Ok(json) = serde_json::to_string(msg) {
                    client.sender.send(WsMessage::Text(json));
                }
            }
        }
    }

    pub(crate) fn poll_ws(&mut self, now: f64) {
        let mut events = Vec::new();
        if let Some(client) = &self.net.ws_client {
            while let Some(ev) = client.receiver.try_recv() {
                events.push(ev);
            }
        } else if self.net.auto_reconnect && (now - self.net.last_reconnect_attempt) > 3.0 {
            self.connect_ws(now);
            return;
        }

        let mut changed = false;
        let mut dropped = false;
        for ev in events {
            match ev {
                WsEvent::Opened => {
                    self.net.conn_status = ConnStatus::Online;
                    self.status_line = format!("Connected to {}", self.net.ws_url);
                    let hello = SyncMessage::Hello {
                        versions: self.collab.encode_versions(),
                    };
                    self.send_sync_msg(&hello);
                    let initial_presence = self.build_local_presence();
                    self.send_sync_msg(&SyncMessage::Presence(initial_presence.clone()));
                    self.net.last_presence_sent = now;
                    self.net.last_sent_presence = Some(initial_presence);
                }
                WsEvent::Message(WsMessage::Text(txt)) => {
                    if let Ok(msg) = serde_json::from_str::<SyncMessage>(&txt) {
                        if self.apply_server_sync_message(msg, now) {
                            changed = true;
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
            self.net.ws_client = None;
            self.net.conn_status = ConnStatus::Offline;
            self.net.last_reconnect_attempt = now;
            self.clear_presences();
            self.modals.governance.clear_session();
            self.status_line = if self.net.auto_reconnect {
                "Connection lost — buffering locally, auto-reconnecting...".to_string()
            } else {
                "Disconnected".to_string()
            };
        } else {
            self.prune_stale_presences(now);
            self.publish_presence(now);
        }

        if changed {
            self.reparse_and_relayout();
        }
    }
}
