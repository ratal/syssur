use std::error::Error;

use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use syssur_auth::UserIdentity;

use crate::limits::WorkRunError;
use crate::routes::with_identity;

pub(crate) fn api_error(
    status: StatusCode,
    code: &'static str,
    public_message: impl Into<String>,
    operation: &'static str,
    technical_detail: impl Into<String>,
    user: &UserIdentity,
) -> Response {
    let technical_detail = technical_detail.into();
    if status.is_server_error() {
        tracing::error!(
            operation,
            code,
            subject = %user.subject,
            error = %technical_detail,
            "API operation failed"
        );
    } else {
        tracing::warn!(
            operation,
            code,
            subject = %user.subject,
            error = %technical_detail,
            "API operation rejected"
        );
    }
    with_identity(
        (
            status,
            Json(serde_json::json!({
                "error": code,
                "message": public_message.into(),
            })),
        )
            .into_response(),
        user,
    )
}

pub(crate) fn api_typed_error(
    status: StatusCode,
    code: &'static str,
    public_message: impl Into<String>,
    operation: &'static str,
    error: &(dyn Error + 'static),
    user: &UserIdentity,
) -> Response {
    api_error(
        status,
        code,
        public_message,
        operation,
        syssur_model::diagnostics::error_chain(error),
        user,
    )
}

/// Converts admission, deadline and blocking-worker failures to stable client responses.
pub(crate) fn api_work_error(
    operation: &'static str,
    error: WorkRunError,
    user: &UserIdentity,
) -> Response {
    match error {
        WorkRunError::Busy { kind } => {
            let mut response = api_error(
                StatusCode::SERVICE_UNAVAILABLE,
                "work_overloaded",
                format!("The server's {kind} capacity is currently full."),
                operation,
                format!("{kind} admission pool is at capacity"),
                user,
            );
            response.headers_mut().insert(
                axum::http::header::RETRY_AFTER,
                HeaderValue::from_static("1"),
            );
            response
        }
        error @ WorkRunError::TimedOut { .. } => api_error(
            StatusCode::GATEWAY_TIMEOUT,
            "work_timed_out",
            "The operation exceeded the server deadline.",
            operation,
            error.to_string(),
            user,
        ),
        error @ WorkRunError::Worker(_) => api_typed_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "worker_failed",
            "The operation worker failed.",
            operation,
            &error,
            user,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[tokio::test]
    async fn api_error_returns_safe_stable_payload() {
        let user = UserIdentity::anonymous();
        let response = api_error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "test_failed",
            "The operation could not be completed.",
            "test_operation",
            "database connection secret=do-not-return",
            &user,
        );
        let body = axum::body::to_bytes(response.into_body(), 16 * 1024)
            .await
            .expect("read response body");
        let value: Value = serde_json::from_slice(&body).expect("parse error response");

        assert_eq!(value["error"], "test_failed");
        assert_eq!(value["message"], "The operation could not be completed.");
        assert!(!body
            .windows(b"do-not-return".len())
            .any(|part| part == b"do-not-return"));
    }
}
