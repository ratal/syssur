use super::*;

pub(super) fn field_input_with_picker(
    ui: &mut Ui,
    id_salt: &str,
    field_opt: &mut Option<String>,
    hint: &str,
    fetched: &[AlmFieldInfo],
) {
    let val = field_opt.get_or_insert_with(String::new);
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(val)
                .desired_width(115.0)
                .hint_text(hint),
        );
        if !fetched.is_empty() {
            egui::ComboBox::from_id_salt(id_salt)
                .width(24.0)
                .selected_text("")
                .show_ui(ui, |ui| {
                    for f in fetched {
                        let tag = if f.custom {
                            format!("{} [custom]", f.name)
                        } else {
                            f.name.clone()
                        };
                        if ui.selectable_label(*val == f.name, tag).clicked() {
                            *val = f.name.clone();
                        }
                    }
                });
        }
    });
}

pub(super) fn render_connection_tab(
    ctx: &egui::Context,
    ui: &mut Ui,
    state: &mut AlmModalState,
    modal_ctx: &AlmModalContext<'_>,
    palette: &ThemePalette,
) -> Option<AlmUiAction> {
    let AlmModalContext {
        files,
        graph,
        ws_url,
        workspace_dir,
        locale,
        ..
    } = *modal_ctx;
    let mut action = None;
    let mut trigger_test = false;
    let mut trigger_diff = false;
    let mut trigger_fields: Option<String> = None;
    #[cfg(not(target_arch = "wasm32"))]
    let mut trigger_oauth = false;
    let c_idx = state.selected_conn;

    ScrollArea::vertical().show(ui, |ui| {
        egui::Grid::new("alm_conn_grid")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                let conn = &mut state.config.connections[c_idx];
                ui.label(tr(locale, TextKey::AlmProvider));
                egui::ComboBox::from_id_salt("alm_provider_combo")
                    .selected_text(conn.provider.display_name())
                    .show_ui(ui, |ui| {
                        for &p in AlmProviderKind::ALL {
                            ui.selectable_value(&mut conn.provider, p, p.display_name());
                        }
                    });
                ui.end_row();

                if conn.provider == AlmProviderKind::ReqIf {
                    let path_buf = conn.reqif_path.get_or_insert_with(String::new);
                    ui.label("ReqIF (.reqif / .reqifz):");
                    ui.horizontal(|ui| {
                        ui.add(TextEdit::singleline(path_buf).desired_width(300.0));
                        #[cfg(not(target_arch = "wasm32"))]
                        if ui.button("...").clicked() {
                            if let Some(p) = rfd::FileDialog::new()
                                .add_filter("ReqIF", &["reqif", "reqifz", "xml"])
                                .pick_file()
                            {
                                *path_buf = p.display().to_string();
                            }
                        }
                    });
                    ui.end_row();
                } else {
                    ui.label(tr(locale, TextKey::AlmBaseUrl));
                    ui.add(
                        TextEdit::singleline(&mut conn.base_url)
                            .desired_width(360.0)
                            .hint_text("https://codebeamer.example.com"),
                    );
                    ui.end_row();

                    if conn.provider == AlmProviderKind::Codebeamer {
                        let pid = conn.project_id.get_or_insert_with(String::new);
                        ui.label(tr(locale, TextKey::AlmProjectId));
                        ui.add(
                            TextEdit::singleline(pid)
                                .desired_width(140.0)
                                .hint_text("e.g. 12"),
                        );
                        ui.end_row();
                    }

                    ui.label(tr(locale, TextKey::AlmAuthMode));
                    let auth_tag = match &conn.auth {
                        AlmAuthConfig::None => "None",
                        AlmAuthConfig::Basic { .. } => "Basic (User / Password)",
                        AlmAuthConfig::Bearer { .. } => "Bearer / OIDC Token",
                        AlmAuthConfig::OAuth2 { .. } => "OAuth2 / SSO",
                    };
                    egui::ComboBox::from_id_salt("alm_auth_combo")
                        .selected_text(auth_tag)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(matches!(conn.auth, AlmAuthConfig::None), "None")
                                .clicked()
                            {
                                conn.auth = AlmAuthConfig::None;
                            }
                            if ui
                                .selectable_label(
                                    matches!(conn.auth, AlmAuthConfig::Basic { .. }),
                                    "Basic (User / Password)",
                                )
                                .clicked()
                            {
                                conn.auth = AlmAuthConfig::Basic {
                                    username: String::new(),
                                    password_env: Some("CODEBEAMER_PASSWORD".into()),
                                };
                            }
                            if ui
                                .selectable_label(
                                    matches!(conn.auth, AlmAuthConfig::Bearer { .. }),
                                    "Bearer / OIDC Token",
                                )
                                .clicked()
                            {
                                conn.auth = AlmAuthConfig::Bearer {
                                    token_env: Some("CODEBEAMER_TOKEN".into()),
                                };
                            }
                            if ui
                                .selectable_label(
                                    matches!(conn.auth, AlmAuthConfig::OAuth2 { .. }),
                                    "OAuth2 / SSO",
                                )
                                .clicked()
                            {
                                conn.auth = AlmAuthConfig::OAuth2 {
                                    auth_url: format!(
                                        "{}/oauth/authorize",
                                        conn.base_url.trim_end_matches('/')
                                    ),
                                    token_url: format!(
                                        "{}/oauth/token",
                                        conn.base_url.trim_end_matches('/')
                                    ),
                                    client_id: "syssur".to_string(),
                                    client_secret_env: Some("CODEBEAMER_CLIENT_SECRET".into()),
                                    scopes: vec!["openid".to_string(), "profile".to_string()],
                                    use_pkce: true,
                                    redirect_port: None,
                                };
                            }
                        });
                    ui.end_row();

                    match &mut conn.auth {
                        AlmAuthConfig::Basic { username, .. } => {
                            ui.label(tr(locale, TextKey::AlmUsername));
                            if ui
                                .add(TextEdit::singleline(username).desired_width(220.0))
                                .changed()
                            {
                                state.credentials.username = Some(username.clone());
                            }
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmPassword));
                            let pass = state.credentials.password.get_or_insert_with(String::new);
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(pass)
                                        .password(!state.show_secret)
                                        .desired_width(220.0),
                                );
                                let lbl = if state.show_secret {
                                    tr(locale, TextKey::AiHide)
                                } else {
                                    tr(locale, TextKey::AiShow)
                                };
                                if ui.small_button(lbl).clicked() {
                                    state.show_secret = !state.show_secret;
                                }
                            });
                            ui.end_row();
                        }
                        AlmAuthConfig::Bearer { .. } => {
                            ui.label(tr(locale, TextKey::AlmToken));
                            let tok = state.credentials.token.get_or_insert_with(String::new);
                            ui.horizontal(|ui| {
                                ui.add(
                                    TextEdit::singleline(tok)
                                        .password(!state.show_secret)
                                        .desired_width(260.0),
                                );
                                let lbl = if state.show_secret {
                                    tr(locale, TextKey::AiHide)
                                } else {
                                    tr(locale, TextKey::AiShow)
                                };
                                if ui.small_button(lbl).clicked() {
                                    state.show_secret = !state.show_secret;
                                }
                            });
                            ui.end_row();
                        }
                        AlmAuthConfig::OAuth2 {
                            auth_url,
                            token_url,
                            client_id,
                            scopes,
                            use_pkce,
                            ..
                        } => {
                            ui.label(tr(locale, TextKey::AlmAuthUrl));
                            ui.add(TextEdit::singleline(auth_url).desired_width(260.0));
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmTokenUrl));
                            ui.add(TextEdit::singleline(token_url).desired_width(260.0));
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmClientId));
                            ui.horizontal(|ui| {
                                ui.add(TextEdit::singleline(client_id).desired_width(160.0));
                                ui.checkbox(use_pkce, "PKCE (S256)");
                            });
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmScopes));
                            let mut scope_str = scopes.join(" ");
                            if ui
                                .add(
                                    TextEdit::singleline(&mut scope_str)
                                        .desired_width(260.0)
                                        .hint_text("openid profile cb:read"),
                                )
                                .changed()
                            {
                                *scopes = scope_str
                                    .split(|c: char| c.is_whitespace() || c == ',')
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_string)
                                    .collect();
                            }
                            ui.end_row();

                            ui.label(tr(locale, TextKey::AlmToken));
                            ui.horizontal(|ui| {
                                #[cfg(not(target_arch = "wasm32"))]
                                if ui
                                    .add_enabled(
                                        !state.busy,
                                        egui::Button::new(tr(locale, TextKey::AlmOAuthSignIn)),
                                    )
                                    .clicked()
                                {
                                    trigger_oauth = true;
                                }
                                let tok = state.credentials.token.get_or_insert_with(String::new);
                                ui.add(
                                    TextEdit::singleline(tok)
                                        .password(!state.show_secret)
                                        .desired_width(160.0)
                                        .hint_text("access token"),
                                );
                            });
                            ui.end_row();
                        }
                        AlmAuthConfig::None => {}
                    }
                }
            });

        ui.horizontal(|ui| {
            ui.checkbox(
                &mut state.remember_credentials,
                tr(locale, TextKey::AlmRememberCreds),
            );
            if ui
                .add_enabled(
                    !state.busy,
                    egui::Button::new(tr(locale, TextKey::AlmTestConnection)),
                )
                .clicked()
            {
                trigger_test = true;
            }
            if ui
                .add_enabled(
                    !state.busy,
                    egui::Button::new(tr(locale, TextKey::AlmPreviewDiff)),
                )
                .clicked()
            {
                trigger_diff = true;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(dir) = workspace_dir {
                if ui.button(tr(locale, TextKey::Save)).clicked() {
                    match state.config.save_to_workspace(dir) {
                        Ok(p) => {
                            state.status_msg = Some(format!("Saved {}", p.display()));
                            state.error_msg = None;
                        }
                        Err(e) => state.error_msg = Some(e.to_string()),
                    }
                }
            }
            #[cfg(target_arch = "wasm32")]
            let _ = workspace_dir;
        });

        if !state.fetched_trackers.is_empty() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Discovered trackers:").small().weak());
                let trackers = state.fetched_trackers.clone();
                let t_idx = state.selected_tracker;
                for trk in trackers {
                    if ui
                        .small_button(format!("{} (#{})", trk.name, trk.id))
                        .clicked()
                    {
                        let m = &mut state.config.connections[c_idx].trackers[t_idx];
                        m.tracker_id = trk.id.clone();
                        m.tracker_name = trk.name.clone();
                        m.item_kind = trk.item_kind_hint;
                    }
                }
            });
        }

        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr(locale, TextKey::AlmTrackersHeading)).strong());
            if ui
                .small_button(tr(locale, TextKey::AlmAddTracker))
                .clicked()
            {
                state.config.connections[c_idx]
                    .trackers
                    .push(TrackerMapping::default());
                state.selected_tracker = state.config.connections[c_idx].trackers.len() - 1;
            }
        });

        let trackers_len = state.config.connections[c_idx].trackers.len();
        ui.horizontal_wrapped(|ui| {
            for idx in 0..trackers_len {
                let lbl = {
                    let m = &state.config.connections[c_idx].trackers[idx];
                    format!(
                        "{}: {} ({})",
                        idx + 1,
                        if m.tracker_name.is_empty() {
                            "Tracker"
                        } else {
                            &m.tracker_name
                        },
                        m.item_kind.display_name()
                    )
                };
                ui.selectable_value(&mut state.selected_tracker, idx, lbl);
            }
        });

        let conn_provider = state.config.connections[c_idx].provider;
        let fetched_fields = state.fetched_fields.clone();
        let mapping = &mut state.config.connections[c_idx].trackers[state.selected_tracker];
        egui::Frame::group(ui.style())
            .fill(palette.elevated_bg)
            .stroke(Stroke::new(1.0, palette.border_hairline))
            .corner_radius(CornerRadius::same(4))
            .show(ui, |ui| {
                egui::Grid::new("alm_tracker_mapping_grid")
                    .num_columns(4)
                    .spacing([8.0, 5.0])
                    .show(ui, |ui| {
                        ui.label("Tracker ID:");
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut mapping.tracker_id).desired_width(90.0),
                            );
                            if conn_provider == AlmProviderKind::Codebeamer
                                && ui
                                    .add_enabled(
                                        !state.busy && !mapping.tracker_id.trim().is_empty(),
                                        egui::Button::new(tr(locale, TextKey::AlmDiscoverFields))
                                            .small(),
                                    )
                                    .clicked()
                            {
                                trigger_fields = Some(mapping.tracker_id.trim().to_string());
                            }
                        });
                        ui.label("Item Kind:");
                        egui::ComboBox::from_id_salt("alm_item_kind_combo")
                            .selected_text(mapping.item_kind.display_name())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut mapping.item_kind,
                                    AlmItemKind::Requirement,
                                    AlmItemKind::Requirement.display_name(),
                                );
                                ui.selectable_value(
                                    &mut mapping.item_kind,
                                    AlmItemKind::Constraint,
                                    AlmItemKind::Constraint.display_name(),
                                );
                            });
                        ui.end_row();

                        ui.label("Target .sysml:");
                        ui.add(TextEdit::singleline(&mut mapping.target_file).desired_width(150.0));
                        ui.label("Target Package:");
                        ui.add(
                            TextEdit::singleline(&mut mapping.target_package).desired_width(150.0),
                        );
                        ui.end_row();

                        ui.label("SysML ID Field:");
                        field_input_with_picker(
                            ui,
                            "alm_sysml_id_cf_pick",
                            &mut mapping.sysml_id_field,
                            "optional custom field",
                            &fetched_fields,
                        );
                        ui.label("Require Field:");
                        field_input_with_picker(
                            ui,
                            "alm_req_cf_pick",
                            &mut mapping.require_constraint_field,
                            "optional custom field",
                            &fetched_fields,
                        );
                        ui.end_row();

                        ui.label("Assume Field:");
                        field_input_with_picker(
                            ui,
                            "alm_assume_cf_pick",
                            &mut mapping.assume_constraint_field,
                            "optional custom field",
                            &fetched_fields,
                        );
                        ui.label("Expr Field:");
                        field_input_with_picker(
                            ui,
                            "alm_expr_cf_pick",
                            &mut mapping.constraint_expr_field,
                            "Constraint expr field",
                            &fetched_fields,
                        );
                        ui.end_row();

                        let cbql = mapping.cbql_filter.get_or_insert_with(String::new);
                        ui.label("CBQL Filter:");
                        ui.add(
                            TextEdit::singleline(cbql)
                                .desired_width(160.0)
                                .hint_text("status = 'Approved'"),
                        );
                        ui.end_row();
                    });
                // Clean empty optional field strings
                for opt in [
                    &mut mapping.sysml_id_field,
                    &mut mapping.require_constraint_field,
                    &mut mapping.assume_constraint_field,
                    &mut mapping.constraint_expr_field,
                    &mut mapping.cbql_filter,
                ] {
                    if opt.as_deref().is_some_and(|s| s.trim().is_empty()) {
                        *opt = None;
                    }
                }
            });

        ui.separator();
        ui.horizontal(|ui| {
            if ui.button(tr(locale, TextKey::AlmReqifExport)).clicked() {
                if let Some(msg) = run_reqif_export_ui(graph, state) {
                    action = Some(AlmUiAction::Status(msg));
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            if ui.button(tr(locale, TextKey::AlmReqifImport)).clicked() {
                if let Some(act) = run_reqif_import_native(files, graph, state) {
                    action = Some(act);
                }
            }
            #[cfg(target_arch = "wasm32")]
            if ui.button(tr(locale, TextKey::AlmReqifImport)).clicked() {
                let (tx, rx) = mpsc::channel();
                state.rx = Some(rx);
                state.busy = true;
                let ctx_c = ctx.clone();
                if let Err(err) = crate::io::trigger_browser_file_upload_bytes(
                    ".reqif,.reqifz,.xml",
                    move |res| {
                        let msg = match res {
                            Ok((filename, bytes)) => {
                                AlmAsyncResult::ReqIfUploaded { filename, bytes }
                            }
                            Err(e) => AlmAsyncResult::Error(e),
                        };
                        let _ = tx.send(msg);
                        ctx_c.request_repaint();
                    },
                ) {
                    state.busy = false;
                    state.rx = None;
                    state.error_msg = Some(err);
                }
            }
        });

        #[cfg(target_arch = "wasm32")]
        {
            ui.collapsing("Paste ReqIF XML...", |ui| {
                ui.add(
                    TextEdit::multiline(&mut state.reqif_paste_buf)
                        .desired_rows(4)
                        .desired_width(ui.available_width())
                        .hint_text("Paste .reqif XML here to import into target package..."),
                );
                if ui
                    .add_enabled(
                        !state.reqif_paste_buf.trim().is_empty(),
                        egui::Button::new(tr(locale, TextKey::Apply)),
                    )
                    .clicked()
                {
                    let mapping =
                        state.config.connections[c_idx].trackers[state.selected_tracker].clone();
                    match import_reqif_bytes_to_action(
                        state.reqif_paste_buf.as_bytes(),
                        "pasted.reqif",
                        files,
                        graph,
                        &mapping,
                    ) {
                        Ok(act) => {
                            state.reqif_paste_buf.clear();
                            action = Some(act);
                        }
                        Err(e) => state.error_msg = Some(e),
                    }
                }
            });
        }
    });

    if trigger_test {
        state.spawn_test_connection(ctx, ws_url);
    }
    if trigger_diff {
        state.spawn_preview_diff(ctx, files, graph, ws_url);
    }
    if let Some(tid) = trigger_fields {
        state.spawn_discover_fields(ctx, ws_url, tid);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if trigger_oauth {
        state.spawn_oauth_pkce_signin(ctx);
    }
    action
}
