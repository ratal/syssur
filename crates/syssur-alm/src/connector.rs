#[cfg(not(target_arch = "wasm32"))]
use crate::config::AlmConnectionProfile;
use crate::config::{AlmAuthConfig, AlmCredentials, TrackerMapping};
use crate::model::{AlmError, AlmFieldInfo, AlmProviderKind, AlmRecord, AlmTrackerInfo};
use base64::Engine;

pub trait AlmConnector: Send + Sync {
    fn provider_kind(&self) -> AlmProviderKind;
    fn test_connection(&self) -> Result<String, AlmError>;
    fn list_trackers(&self) -> Result<Vec<AlmTrackerInfo>, AlmError>;
    fn list_tracker_fields(&self, _tracker_id: &str) -> Result<Vec<AlmFieldInfo>, AlmError> {
        Ok(Vec::new())
    }
    fn fetch_items(&self, mapping: &TrackerMapping) -> Result<Vec<AlmRecord>, AlmError>;
    fn create_item(
        &self,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError>;
    fn update_item(
        &self,
        mapping: &TrackerMapping,
        record: &AlmRecord,
    ) -> Result<AlmRecord, AlmError>;
}

pub fn build_auth_header(auth: &AlmAuthConfig, creds: &AlmCredentials) -> Option<(String, String)> {
    match auth {
        AlmAuthConfig::None => creds
            .token
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|tok| {
                (
                    "Authorization".to_string(),
                    format!("Bearer {}", tok.trim()),
                )
            }),
        AlmAuthConfig::Bearer { .. } | AlmAuthConfig::OAuth2 { .. } => creds
            .token
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|tok| {
                (
                    "Authorization".to_string(),
                    format!("Bearer {}", tok.trim()),
                )
            }),
        AlmAuthConfig::Basic { username, .. } => {
            let user = creds
                .username
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(username.trim());
            let pass = creds.password.as_deref().unwrap_or("");
            if user.is_empty() && pass.is_empty() {
                None
            } else {
                let encoded =
                    base64::engine::general_purpose::STANDARD.encode(format!("{user}:{pass}"));
                Some(("Authorization".to_string(), format!("Basic {encoded}")))
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn build_connector(
    profile: &AlmConnectionProfile,
    creds: &AlmCredentials,
) -> Result<Box<dyn AlmConnector>, AlmError> {
    let resolved_creds = crate::oauth::ensure_fresh_credentials(profile, creds)?;
    match profile.provider {
        AlmProviderKind::Codebeamer => Ok(Box::new(crate::codebeamer::CodebeamerConnector::new(
            profile.clone(),
            resolved_creds,
        )?)),
        AlmProviderKind::ReqIf => {
            let path = profile
                .reqif_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AlmError::Config("ReqIF file path is required".into()))?;
            Ok(Box::new(crate::reqif::ReqIfConnector::from_path(
                std::path::Path::new(path),
            )?))
        }
        AlmProviderKind::Oslc => Ok(Box::new(crate::oslc::OslcConnector::new(
            profile.clone(),
            resolved_creds,
        )?)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn send_ehttp_blocking(
    req: ehttp::Request,
) -> Result<(u16, String, Option<String>), AlmError> {
    let resp = ehttp::fetch_blocking(&req)
        .map_err(|e| AlmError::Transport(format!("HTTP request failed: {e}")))?;
    let body = String::from_utf8_lossy(&resp.bytes).into_owned();
    let content_type = resp.headers.get("content-type").map(|s| s.to_string());
    if !(200..300).contains(&resp.status) {
        let preview: String = body.chars().take(300).collect();
        return Err(AlmError::HttpStatus {
            status: resp.status,
            message: preview,
        });
    }
    Ok((resp.status, body, content_type))
}
