//! Governance & Access Control modal (`syssur-app`, Native & WebAssembly):
//! displays the active server RBAC role & read-only `BlackBox` files, allows Admins to
//! edit & save per-project `WhiteBox`/`BlackBox`/`Deny` rules (`PUT /api/v1/projects/{id}/policy`),
//! and inspects the persistent server audit trail (`GET /api/v1/projects/{id}/audit`).

use crate::app::sync::ConnStatus;
use crate::i18n::{tr, Locale, TextKey};
use crate::ui::theme::ThemePalette;
use egui::{Color32, RichText, ScrollArea, TextEdit};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc;
use syssur_model::policy::{
    LocalPolicy, PackageVisibility, ProjectPolicyDocument, Role, SubjectPolicyRule,
};
use syssur_model::DefinitionGraph;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RuleTargetKind {
    #[default]
    Username,
    Subject,
    Email,
    Group,
}

impl RuleTargetKind {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Username => "Username",
            Self::Subject => "Subject (sub)",
            Self::Email => "Email",
            Self::Group => "OIDC Group",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct AuditLogView {
    #[serde(default)]
    pub(crate) id: i64,
    #[serde(default)]
    pub(crate) actor_name: String,
    #[serde(default)]
    pub(crate) role: String,
    #[serde(default)]
    pub(crate) action: String,
    #[serde(default)]
    pub(crate) target: String,
    #[serde(default)]
    pub(crate) outcome: String,
    #[serde(default)]
    pub(crate) detail: String,
    #[serde(default)]
    pub(crate) created_at_unix: u64,
}

#[derive(Deserialize)]
struct PolicyApiPayload {
    effective_policy: LocalPolicy,
    #[serde(default)]
    document: Option<ProjectPolicyDocument>,
}

#[derive(Deserialize)]
struct AuditApiPayload {
    #[serde(default)]
    entries: Vec<AuditLogView>,
}

enum GovernanceHttpReply {
    PolicyLoaded(Result<(LocalPolicy, Option<ProjectPolicyDocument>), String>),
    PolicySaved(Result<(LocalPolicy, Option<ProjectPolicyDocument>), String>),
    AuditLoaded(Result<Vec<AuditLogView>, String>),
}

pub(crate) struct GovernanceModalState {
    pub(crate) open: bool,
    pub(crate) auth_token: String,
    pub(crate) effective_policy: Option<LocalPolicy>,
    pub(crate) read_only_files: BTreeSet<String>,
    pub(crate) policy_doc: ProjectPolicyDocument,
    pub(crate) has_admin_doc: bool,
    pub(crate) audit_entries: Vec<AuditLogView>,
    pub(crate) status_msg: Option<String>,
    pub(crate) busy: bool,
    pub(crate) new_rule_kind: RuleTargetKind,
    pub(crate) new_rule_target: String,
    pub(crate) new_rule_role: Role,
    pub(crate) new_rule_default_vis: PackageVisibility,
    pub(crate) new_rule_pkg: String,
    pub(crate) new_rule_pkg_vis: PackageVisibility,
    rx: Option<mpsc::Receiver<GovernanceHttpReply>>,
}

impl Default for GovernanceModalState {
    fn default() -> Self {
        Self {
            open: false,
            auth_token: String::new(),
            effective_policy: None,
            read_only_files: BTreeSet::new(),
            policy_doc: ProjectPolicyDocument::default(),
            has_admin_doc: false,
            audit_entries: Vec::new(),
            status_msg: None,
            busy: false,
            new_rule_kind: RuleTargetKind::Username,
            new_rule_target: String::new(),
            new_rule_role: Role::Viewer,
            new_rule_default_vis: PackageVisibility::WhiteBox,
            new_rule_pkg: String::new(),
            new_rule_pkg_vis: PackageVisibility::BlackBox,
            rx: None,
        }
    }
}

impl GovernanceModalState {
    pub(crate) fn clear_session(&mut self) {
        self.effective_policy = None;
        self.read_only_files.clear();
        self.has_admin_doc = false;
        self.audit_entries.clear();
    }

    pub(crate) fn apply_ws_policy_info(
        &mut self,
        role_str: &str,
        default_vis_str: &str,
        packages: &BTreeMap<String, String>,
    ) {
        let role = role_str.parse::<Role>().unwrap_or(Role::Viewer);
        let default_visibility = default_vis_str
            .parse::<PackageVisibility>()
            .unwrap_or(PackageVisibility::WhiteBox);
        let mut package_rules = BTreeMap::new();
        for (pkg, vis_str) in packages {
            if let Ok(vis) = vis_str.parse::<PackageVisibility>() {
                package_rules.insert(pkg.clone(), vis);
            }
        }
        self.effective_policy = Some(LocalPolicy {
            role,
            default_visibility,
            package_rules,
        });
    }

    pub(crate) fn is_viewer(&self) -> bool {
        self.effective_policy
            .as_ref()
            .is_some_and(|p| p.role == Role::Viewer)
    }

    pub(crate) fn can_commit_git(&self) -> bool {
        self.effective_policy
            .as_ref()
            .is_none_or(|p| p.role >= Role::Editor)
    }

    pub(crate) fn poll_http(&mut self) {
        let mut drained = Vec::new();
        if let Some(ref rx) = self.rx {
            while let Ok(reply) = rx.try_recv() {
                drained.push(reply);
            }
        }
        for reply in drained {
            self.busy = false;
            match reply {
                GovernanceHttpReply::PolicyLoaded(Ok((eff, doc))) => {
                    self.effective_policy = Some(eff);
                    if let Some(d) = doc {
                        self.policy_doc = d;
                        self.has_admin_doc = true;
                    } else {
                        self.has_admin_doc = false;
                    }
                    self.status_msg = Some("Policy refreshed from server".to_string());
                }
                GovernanceHttpReply::PolicySaved(Ok((eff, doc))) => {
                    self.effective_policy = Some(eff);
                    if let Some(d) = doc {
                        self.policy_doc = d;
                        self.has_admin_doc = true;
                    }
                    self.status_msg =
                        Some("Policy saved and broadcast to active peers".to_string());
                }
                GovernanceHttpReply::AuditLoaded(Ok(entries)) => {
                    self.status_msg = Some(format!("Loaded {} audit entries", entries.len()));
                    self.audit_entries = entries;
                }
                GovernanceHttpReply::PolicyLoaded(Err(e))
                | GovernanceHttpReply::PolicySaved(Err(e))
                | GovernanceHttpReply::AuditLoaded(Err(e)) => {
                    self.status_msg = Some(e);
                }
            }
        }
    }

    fn ensure_tx(&mut self) -> mpsc::Sender<GovernanceHttpReply> {
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        tx
    }

    pub(crate) fn fetch_policy(&mut self, ws_url: &str, ctx: &egui::Context) {
        let Some((http_base, project_id)) = derive_http_base_and_project(ws_url) else {
            self.status_msg =
                Some("Invalid WebSocket URL (expected ws://host/ws/projects/<id>)".to_string());
            return;
        };
        let url = format!("{http_base}/api/v1/projects/{project_id}/policy");
        let mut req = ehttp::Request::get(url);
        if !self.auth_token.trim().is_empty() {
            req.headers.insert(
                "Authorization",
                format!("Bearer {}", self.auth_token.trim()),
            );
        }
        self.busy = true;
        let tx = self.ensure_tx();
        let ctx_clone = ctx.clone();
        ehttp::fetch(req, move |res| {
            let reply = match res {
                Ok(resp) if resp.ok => {
                    match serde_json::from_slice::<PolicyApiPayload>(&resp.bytes) {
                        Ok(p) => {
                            GovernanceHttpReply::PolicyLoaded(Ok((p.effective_policy, p.document)))
                        }
                        Err(e) => {
                            GovernanceHttpReply::PolicyLoaded(Err(format!("JSON error: {e}")))
                        }
                    }
                }
                Ok(resp) => GovernanceHttpReply::PolicyLoaded(Err(format!(
                    "HTTP {}: {}",
                    resp.status,
                    String::from_utf8_lossy(&resp.bytes)
                ))),
                Err(e) => GovernanceHttpReply::PolicyLoaded(Err(format!("Network error: {e}"))),
            };
            let _ = tx.send(reply);
            ctx_clone.request_repaint();
        });
    }

    pub(crate) fn save_policy(&mut self, ws_url: &str, ctx: &egui::Context) {
        let Some((http_base, project_id)) = derive_http_base_and_project(ws_url) else {
            self.status_msg = Some("Invalid WebSocket URL".to_string());
            return;
        };
        let url = format!("{http_base}/api/v1/projects/{project_id}/policy");
        let body = match serde_json::to_vec(&self.policy_doc) {
            Ok(b) => b,
            Err(e) => {
                self.status_msg = Some(format!("Serialize error: {e}"));
                return;
            }
        };
        let mut req = ehttp::Request::post(url, body);
        req.method = ehttp::Method::PUT;
        req.headers.insert("Content-Type", "application/json");
        if !self.auth_token.trim().is_empty() {
            req.headers.insert(
                "Authorization",
                format!("Bearer {}", self.auth_token.trim()),
            );
        }
        self.busy = true;
        let tx = self.ensure_tx();
        let ctx_clone = ctx.clone();
        ehttp::fetch(req, move |res| {
            let reply = match res {
                Ok(resp) if resp.ok => {
                    match serde_json::from_slice::<PolicyApiPayload>(&resp.bytes) {
                        Ok(p) => {
                            GovernanceHttpReply::PolicySaved(Ok((p.effective_policy, p.document)))
                        }
                        Err(e) => GovernanceHttpReply::PolicySaved(Err(format!("JSON error: {e}"))),
                    }
                }
                Ok(resp) => GovernanceHttpReply::PolicySaved(Err(format!(
                    "HTTP {}: {}",
                    resp.status,
                    String::from_utf8_lossy(&resp.bytes)
                ))),
                Err(e) => GovernanceHttpReply::PolicySaved(Err(format!("Network error: {e}"))),
            };
            let _ = tx.send(reply);
            ctx_clone.request_repaint();
        });
    }

    pub(crate) fn fetch_audit(&mut self, ws_url: &str, ctx: &egui::Context) {
        let Some((http_base, project_id)) = derive_http_base_and_project(ws_url) else {
            self.status_msg = Some("Invalid WebSocket URL".to_string());
            return;
        };
        let url = format!("{http_base}/api/v1/projects/{project_id}/audit?limit=50");
        let mut req = ehttp::Request::get(url);
        if !self.auth_token.trim().is_empty() {
            req.headers.insert(
                "Authorization",
                format!("Bearer {}", self.auth_token.trim()),
            );
        }
        self.busy = true;
        let tx = self.ensure_tx();
        let ctx_clone = ctx.clone();
        ehttp::fetch(req, move |res| {
            let reply = match res {
                Ok(resp) if resp.ok => {
                    match serde_json::from_slice::<AuditApiPayload>(&resp.bytes) {
                        Ok(p) => GovernanceHttpReply::AuditLoaded(Ok(p.entries)),
                        Err(e) => GovernanceHttpReply::AuditLoaded(Err(format!("JSON error: {e}"))),
                    }
                }
                Ok(resp) => GovernanceHttpReply::AuditLoaded(Err(format!(
                    "HTTP {}: {}",
                    resp.status,
                    String::from_utf8_lossy(&resp.bytes)
                ))),
                Err(e) => GovernanceHttpReply::AuditLoaded(Err(format!("Network error: {e}"))),
            };
            let _ = tx.send(reply);
            ctx_clone.request_repaint();
        });
    }
}

/// Derives `(http_base_url, project_id)` from a WebSocket URL like
/// `ws://127.0.0.1:8090/ws/projects/rover-system?access_token=...`.
pub(crate) fn derive_http_base_and_project(ws_url: &str) -> Option<(String, String)> {
    let trimmed = ws_url.trim();
    let without_query = trimmed.split('?').next().unwrap_or(trimmed);
    let (http_scheme, rest) = if let Some(r) = without_query.strip_prefix("wss://") {
        ("https://", r)
    } else if let Some(r) = without_query.strip_prefix("ws://") {
        ("http://", r)
    } else if let Some(r) = without_query.strip_prefix("https://") {
        ("https://", r)
    } else {
        ("http://", without_query.strip_prefix("http://")?)
    };
    let (host, path) = rest.split_once("/ws/projects/")?;
    let project_id = path.trim_matches('/').split('/').next()?;
    if host.is_empty() || project_id.is_empty() {
        return None;
    }
    Some((format!("{http_scheme}{host}"), project_id.to_string()))
}

/// Appends `?access_token=...` to `ws_url` when `token` is non-empty and not already present.
pub(crate) fn ws_url_with_token(ws_url: &str, token: &str) -> String {
    let tok = token.trim();
    if tok.is_empty() || ws_url.contains("access_token=") || ws_url.contains("token=") {
        return ws_url.to_string();
    }
    let sep = if ws_url.contains('?') { '&' } else { '?' };
    format!("{ws_url}{sep}access_token={tok}")
}

pub(crate) fn role_badge_color(role: Role, palette: &ThemePalette) -> Color32 {
    match role {
        Role::Admin => palette.accent,
        Role::Editor => palette.success,
        Role::Verifier => palette.warning,
        Role::Viewer => palette.text_muted,
    }
}

pub(crate) fn show_governance_modal(
    ctx: &egui::Context,
    state: &mut GovernanceModalState,
    ws_url: &str,
    conn_status: ConnStatus,
    graph: &DefinitionGraph,
    locale: Locale,
    palette: &ThemePalette,
) {
    state.poll_http();
    if !state.open {
        return;
    }

    let mut open = state.open;
    egui::Window::new(tr(locale, TextKey::GovernanceTitle))
        .open(&mut open)
        .default_width(680.0)
        .default_height(520.0)
        .resizable(true)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(tr(locale, TextKey::GovernanceRoleLabel)).strong());
                if let Some(ref eff) = state.effective_policy {
                    ui.label(
                        RichText::new(format!(
                            "{} ({})",
                            eff.role.label(),
                            eff.default_visibility.label()
                        ))
                        .strong()
                        .color(role_badge_color(eff.role, palette)),
                    );
                } else {
                    ui.label(
                        RichText::new(if conn_status == ConnStatus::Online {
                            "Online (default)"
                        } else {
                            "Offline (local)"
                        })
                        .color(palette.text_muted),
                    );
                }
                ui.separator();
                if ui
                    .add_enabled(!state.busy, egui::Button::new("↻ Refresh Policy"))
                    .clicked()
                {
                    state.fetch_policy(ws_url, ctx);
                }
                if state.has_admin_doc
                    && ui
                        .add_enabled(!state.busy, egui::Button::new("↻ Audit Log"))
                        .clicked()
                {
                    state.fetch_audit(ws_url, ctx);
                }
            });

            ui.horizontal(|ui| {
                ui.label(tr(locale, TextKey::GovernanceBearerToken));
                ui.add(
                    TextEdit::singleline(&mut state.auth_token)
                        .password(true)
                        .desired_width(340.0)
                        .hint_text("eyJhbGciOi... (optional OIDC JWT)"),
                );
            });

            if let Some(ref msg) = state.status_msg {
                ui.label(RichText::new(msg).small().color(palette.accent));
            }

            if !state.read_only_files.is_empty() {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(tr(locale, TextKey::GovernanceReadOnlyBadge))
                            .strong()
                            .color(palette.warning),
                    );
                    let list: Vec<&str> =
                        state.read_only_files.iter().map(String::as_str).collect();
                    ui.label(list.join(", "));
                });
            }

            ui.separator();

            ScrollArea::vertical()
                .id_salt("governance_scroll")
                .show(ui, |ui| {
                    if let Some(ref eff) = state.effective_policy {
                        if !eff.package_rules.is_empty() {
                            ui.label(RichText::new("Effective Package Visibility").strong());
                            for (pkg, vis) in &eff.package_rules {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(pkg).monospace());
                                    ui.label("→");
                                    let col = match vis {
                                        PackageVisibility::WhiteBox => palette.success,
                                        PackageVisibility::BlackBox => palette.warning,
                                        PackageVisibility::Deny => palette.danger,
                                    };
                                    ui.label(RichText::new(vis.label()).color(col));
                                });
                            }
                            ui.separator();
                        }
                    }

                    if state.has_admin_doc {
                        ui.label(RichText::new("Project RBAC Rules (Admin)").strong());
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Default Role:");
                            egui::ComboBox::from_id_salt("gov_default_role")
                                .selected_text(state.policy_doc.default_role.label())
                                .show_ui(ui, |ui| {
                                    for r in
                                        [Role::Viewer, Role::Verifier, Role::Editor, Role::Admin]
                                    {
                                        ui.selectable_value(
                                            &mut state.policy_doc.default_role,
                                            r,
                                            r.label(),
                                        );
                                    }
                                });
                            ui.label("Default Visibility:");
                            egui::ComboBox::from_id_salt("gov_default_vis")
                                .selected_text(state.policy_doc.default_visibility.label())
                                .show_ui(ui, |ui| {
                                    for v in [
                                        PackageVisibility::WhiteBox,
                                        PackageVisibility::BlackBox,
                                        PackageVisibility::Deny,
                                    ] {
                                        ui.selectable_value(
                                            &mut state.policy_doc.default_visibility,
                                            v,
                                            v.label(),
                                        );
                                    }
                                });
                        });

                        // Existing rules list
                        let mut remove_idx: Option<usize> = None;
                        for (idx, rule) in state.policy_doc.rules.iter().enumerate() {
                            let target = rule
                                .username
                                .as_deref()
                                .map(|s| format!("user:{s}"))
                                .or_else(|| rule.subject.as_deref().map(|s| format!("sub:{s}")))
                                .or_else(|| rule.email.as_deref().map(|s| format!("email:{s}")))
                                .or_else(|| rule.group.as_deref().map(|s| format!("group:{s}")))
                                .or_else(|| rule.oidc_role.as_deref().map(|s| format!("oidc:{s}")))
                                .unwrap_or_else(|| "*".to_string());
                            let pkgs: Vec<String> = rule
                                .packages
                                .iter()
                                .map(|(p, v)| format!("{p}={}", v.as_str()))
                                .collect();
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(target).monospace().strong());
                                ui.label(format!(
                                    "[{} | {}]",
                                    rule.role.label(),
                                    rule.default_visibility.label()
                                ));
                                if !pkgs.is_empty() {
                                    ui.label(
                                        RichText::new(pkgs.join(", "))
                                            .small()
                                            .color(palette.text_muted),
                                    );
                                }
                                if ui.small_button("✕").clicked() {
                                    remove_idx = Some(idx);
                                }
                            });
                        }
                        if let Some(i) = remove_idx {
                            state.policy_doc.rules.remove(i);
                        }

                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            egui::ComboBox::from_id_salt("gov_new_kind")
                                .selected_text(state.new_rule_kind.label())
                                .show_ui(ui, |ui| {
                                    for k in [
                                        RuleTargetKind::Username,
                                        RuleTargetKind::Subject,
                                        RuleTargetKind::Email,
                                        RuleTargetKind::Group,
                                    ] {
                                        ui.selectable_value(&mut state.new_rule_kind, k, k.label());
                                    }
                                });
                            ui.add(
                                TextEdit::singleline(&mut state.new_rule_target)
                                    .desired_width(120.0)
                                    .hint_text("alice / tier1"),
                            );
                            egui::ComboBox::from_id_salt("gov_new_role")
                                .selected_text(state.new_rule_role.label())
                                .show_ui(ui, |ui| {
                                    for r in
                                        [Role::Viewer, Role::Verifier, Role::Editor, Role::Admin]
                                    {
                                        ui.selectable_value(&mut state.new_rule_role, r, r.label());
                                    }
                                });
                            ui.add(
                                TextEdit::singleline(&mut state.new_rule_pkg)
                                    .desired_width(120.0)
                                    .hint_text(
                                        graph
                                            .packages
                                            .keys()
                                            .next()
                                            .map(|id| id.as_str())
                                            .unwrap_or("PackageName"),
                                    ),
                            );
                            egui::ComboBox::from_id_salt("gov_new_pkg_vis")
                                .selected_text(state.new_rule_pkg_vis.label())
                                .show_ui(ui, |ui| {
                                    for v in [
                                        PackageVisibility::WhiteBox,
                                        PackageVisibility::BlackBox,
                                        PackageVisibility::Deny,
                                    ] {
                                        ui.selectable_value(
                                            &mut state.new_rule_pkg_vis,
                                            v,
                                            v.label(),
                                        );
                                    }
                                });
                            if ui.button(tr(locale, TextKey::GovernanceAddRule)).clicked() {
                                let tgt = state.new_rule_target.trim().to_string();
                                if !tgt.is_empty() {
                                    let mut packages = BTreeMap::new();
                                    let pkg = state.new_rule_pkg.trim();
                                    if !pkg.is_empty() {
                                        packages.insert(pkg.to_string(), state.new_rule_pkg_vis);
                                    }
                                    let mut rule = SubjectPolicyRule {
                                        role: state.new_rule_role,
                                        default_visibility: state.new_rule_default_vis,
                                        packages,
                                        source: Some("manual".to_string()),
                                        ..Default::default()
                                    };
                                    match state.new_rule_kind {
                                        RuleTargetKind::Username => rule.username = Some(tgt),
                                        RuleTargetKind::Subject => rule.subject = Some(tgt),
                                        RuleTargetKind::Email => rule.email = Some(tgt),
                                        RuleTargetKind::Group => rule.group = Some(tgt),
                                    }
                                    state.policy_doc.rules.push(rule);
                                    state.new_rule_target.clear();
                                    state.new_rule_pkg.clear();
                                }
                            }
                        });

                        ui.add_space(6.0);
                        if ui
                            .add_enabled(
                                !state.busy,
                                egui::Button::new(tr(locale, TextKey::GovernanceSavePolicy)),
                            )
                            .clicked()
                        {
                            state.save_policy(ws_url, ctx);
                        }

                        ui.separator();
                        ui.label(
                            RichText::new(format!(
                                "{} ({})",
                                tr(locale, TextKey::GovernanceAuditHeading),
                                state.audit_entries.len()
                            ))
                            .strong(),
                        );
                        for ev in state.audit_entries.iter().take(25) {
                            let col = if ev.outcome == "denied" {
                                palette.danger
                            } else {
                                palette.success
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("#{}", ev.id))
                                        .monospace()
                                        .small()
                                        .color(palette.text_muted),
                                );
                                ui.label(RichText::new(&ev.outcome).small().strong().color(col));
                                ui.label(
                                    RichText::new(format!(
                                        "{} [{}] {} → {} ({})",
                                        ev.actor_name, ev.role, ev.action, ev.target, ev.detail
                                    ))
                                    .small(),
                                );
                                let _ = ev.created_at_unix;
                            });
                        }
                    }
                });
        });
    state.open = open;
}
