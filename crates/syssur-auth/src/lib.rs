//! `syssur-auth`: OIDC discovery, JWKS caching, JWS cryptographic verification,
//! and session identity claims for `syssur-server`.

pub mod claims;
pub mod jwk;
pub mod origin;
pub mod policy;
pub mod validator;

pub use claims::{Audience, JwtHeader, KeycloakRealmAccess, RawJwtClaims, UserIdentity};
pub use jwk::{
    fetch_jwks, fetch_jwks_with_timeout, fetch_oidc_discovery, fetch_oidc_discovery_with_timeout,
    sign_hs_jwt, verify_hmac, verify_with_jwk, Jwk, JwkSet, JwtAlgorithm, OidcDiscoveryDocument,
};
pub use origin::{OriginPolicy, OriginPolicyError};
pub use policy::{
    resolve_policy_for_identity, AccessPolicy, LocalPolicy, OidcClaimMapping, PackageVisibility,
    PolicyFileSpec, ProjectPolicyDocument, Role, SubjectPolicyRule, WriteScope,
};
pub use validator::{AuthConfig, AuthError, AuthMode, TokenValidator};
pub use validator::{AuthHttpError, AuthRequestError};

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::get;
    use axum::{Json, Router};
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use base64::Engine;
    use ring::rand::SystemRandom;
    use ring::signature::{
        EcdsaKeyPair, Ed25519KeyPair, KeyPair, RsaKeyPair, ECDSA_P256_SHA256_FIXED_SIGNING,
        RSA_PKCS1_SHA256,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use tokio::sync::RwLock;

    // Throwaway 2048-bit RSA PKCS#1 RSAPrivateKey DER (test-only fixture).
    const TEST_RSA_PKCS1_DER_B64: &str = "MIIEpQIBAAKCAQEA8cg2bBVB48EKAt6TBDAHN7qQSxffa5FPw8z9ZWFLnDmlsbyaRyO2xFV0tkWQRmnXKpQ4peXjDg8o5G9jVf8vAunS9+E6+uKdpfoP8xlmL7rCQuX0XziYDO0i/sGanlnMaf9S13z8PWSMIciLdShW90oSdHs7uDakvYRMaiv4cMPgraYeksJ0hvqMOlw4PXeq9dQIYv8kE4fR1FyBzAR5GY59tRGiNVo4xmQISdJJD+0Lfn67JM2eNAjsTXpZbzOGGg2leUi1rb9vAO51zMa/tJ/Gl4q5qVBZKMpIq/uCmUjeBPAsJdWp4T4J1PiyHA3EkY+AjFESLBb62wWoSDE+twIDAQABAoIBAAzK3pJGZ6eQwaJYO2gX0HHy5YqLl08eL524/Vk9Vh5McIdgZrtH2PY3XUb9lD4dgHxovjyM1sAaLjwz5ooYx9h8HaTu3kuC7PtoqSpgGCeDVp7qgsz89hKNA3J+NNuW/blIAI6VNtVaug1ZioNm4H8SBLr0ADtlbL74PoDJlcoFgMw0ML/iH/VNrllITZRBT1sGFzf1rWgVdZb++0rIoOU/CUnzDHy761gw9aL9MCMCPfjrTe90P7oaafWVdFe7UVTlgZlxnSXN9IUATGAaVXwyTXIHGPiEziHFGU3vPTxnL1svp3G+H2NhsfBwneSBC9ij9Cqdk/SMw+ynNCa1ls0CgYEA+21G3lUdvRyvaPskqLTYQujft1C+rJwtQ2etzurSYg8EKV5lGs/K7m+1rFUsuzHC3oeZ2wxkGBQAf3aBbbnEWV0WDVQrPYDizpWj3opuKskROXqQH5UuOwIYJsudfbPfzcCdnHVfx8uzgQ9IZ6KkW4AUSN2PGr1FBPKA4uSuJosCgYEA9i4GztW9PTwHnEEgF+1oGc4FBVtGmrMzmVq8oYwdQdV/6sPXWqLFN1tF3iflhGc8cxbqRozTdE516HcvtPODGo+ANs5QZ379A20dFbKWL13uxqzLIVxRLBljwgtxYvFp0dFMDgRvc03nKkx+w7ELxSfK0ZwZFC37hyKAWxUNOgUCgYEAsKbAqimncV2cKOh7g0U8xRYVSRkkPuakLr3DsqPuGRNv2xkFdGcWr5wxStm1SfjWb79abDsygHBdQTEkEtH4kMkEW20NzHKn6Hne3tboPIt03KuuY2JPTwpTqb5Z8x3UWx3AH1OgbiJDBqSUPKxbSiadGe0BRMpCmg1AXSpK6a0CgYEA1IbTtchsQOsMHudST5XTI0Pqrb8o6vD+AMyGwGh38ZfhgMllp4eR/sI7RRjoWi/NzgXgZtu4yVXbEL+kXfFEI6/zHl1qqI7G2yhdzZeJdIcBVl9iVgCeyxV4O9MpJiQIGO05XXiSxtZgVPIJFeRIpwI9ZEwAkp1H4lf0u60m6AkCgYEAr1ajAyDKhF7AfkZwijvsddGVakFvBVK8gwo0SsZVAzs5RxxjfzZQf4RSl6tVK9+/NLfmBOBFdeIz8AfBcEgdeRSr85ABu2Dbq+P/2GvpP03g1ElNPEM0YJrX5pwZrPZkdRNlAqlh3F3CRvnjGDFmUkFMYbuku64w1OUkOGMUAJY=";
    const TEST_RSA_MOD_B64U: &str = "8cg2bBVB48EKAt6TBDAHN7qQSxffa5FPw8z9ZWFLnDmlsbyaRyO2xFV0tkWQRmnXKpQ4peXjDg8o5G9jVf8vAunS9-E6-uKdpfoP8xlmL7rCQuX0XziYDO0i_sGanlnMaf9S13z8PWSMIciLdShW90oSdHs7uDakvYRMaiv4cMPgraYeksJ0hvqMOlw4PXeq9dQIYv8kE4fR1FyBzAR5GY59tRGiNVo4xmQISdJJD-0Lfn67JM2eNAjsTXpZbzOGGg2leUi1rb9vAO51zMa_tJ_Gl4q5qVBZKMpIq_uCmUjeBPAsJdWp4T4J1PiyHA3EkY-AjFESLBb62wWoSDE-tw";
    const TEST_RSA_EXP_B64U: &str = "AQAB";

    fn now_secs() -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64
    }

    fn sign_es256_jwt(pkcs8: &[u8], kid: &str, claims: &serde_json::Value) -> (String, Jwk) {
        let rng = SystemRandom::new();
        let kp = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8, &rng).unwrap();
        let pub_bytes = kp.public_key().as_ref();
        assert_eq!(pub_bytes[0], 0x04);
        assert_eq!(pub_bytes.len(), 65);
        let jwk = Jwk {
            kty: "EC".to_string(),
            kid: Some(kid.to_string()),
            alg: Some("ES256".to_string()),
            r#use: Some("sig".to_string()),
            crv: Some("P-256".to_string()),
            x: Some(URL_SAFE_NO_PAD.encode(&pub_bytes[1..33])),
            y: Some(URL_SAFE_NO_PAD.encode(&pub_bytes[33..65])),
            ..Default::default()
        };
        let header = serde_json::json!({ "alg": "ES256", "typ": "JWT", "kid": kid });
        let signing_input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap()),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap())
        );
        let sig = kp.sign(&rng, signing_input.as_bytes()).unwrap();
        (
            format!("{signing_input}.{}", URL_SAFE_NO_PAD.encode(sig.as_ref())),
            jwk,
        )
    }

    #[tokio::test]
    async fn validates_hs256_claims_exp_nbf_iss_aud_and_rejects_bad_alg() {
        let secret = b"super-secret-signing-key-32-bytes!";
        let now = now_secs();
        let cfg = AuthConfig {
            mode: AuthMode::Required,
            issuer: Some("https://auth.syssur.local".to_string()),
            audience: Some("syssur-api".to_string()),
            hs_secret: Some(secret.to_vec()),
            clock_skew_secs: 10,
            roles_claim: Some("resource_access.syssur.roles".to_string()),
            groups_claim: Some("teams".to_string()),
            ..Default::default()
        };
        let validator = TokenValidator::new(cfg).unwrap();

        let claims = serde_json::json!({
            "sub": "user-42",
            "iss": "https://auth.syssur.local",
            "aud": ["other-app", "syssur-api"],
            "exp": now + 300,
            "nbf": now - 5,
            "iat": now,
            "jti": "tok-1",
            "name": "Alice Lovelace",
            "preferred_username": "alice",
            "email": "alice@example.com",
            "email_verified": true,
            "roles": ["Viewer"],
            "realm_access": { "roles": ["Verifier"] },
            "resource_access": { "syssur": { "roles": ["Admin"] } },
            "groups": ["propulsion"],
            "teams": "avionics, gnc",
            "scope": "openid profile",
            "scp": ["models:write"]
        });
        let jwt = sign_hs_jwt(JwtAlgorithm::Hs256, secret, None, &claims).unwrap();
        let id = validator.validate_token(&jwt).await.unwrap();
        assert!(id.authenticated);
        assert_eq!(id.subject, "user-42");
        assert_eq!(id.display_name, "Alice Lovelace");
        assert!(id.has_role("viewer"));
        assert!(id.has_role("verifier"));
        assert!(id.has_role("admin"));
        assert!(id.has_group("propulsion"));
        assert!(id.has_group("avionics"));
        assert!(id.has_group("gnc"));
        assert!(id.has_scope("models:write"));
        assert_eq!(
            id.git_author(),
            (
                "Alice Lovelace".to_string(),
                "alice@example.com".to_string()
            )
        );

        // Wrong secret fails signature verification
        let bad_sig = sign_hs_jwt(JwtAlgorithm::Hs256, b"wrong-secret", None, &claims).unwrap();
        assert!(matches!(
            validator.validate_token(&bad_sig).await,
            Err(AuthError::InvalidSignature)
        ));

        // Expired beyond clock skew fails
        let expired = sign_hs_jwt(
            JwtAlgorithm::Hs256,
            secret,
            None,
            &serde_json::json!({
                "sub": "u",
                "iss": "https://auth.syssur.local",
                "aud": "syssur-api",
                "exp": now - 30,
            }),
        )
        .unwrap();
        assert!(matches!(
            validator.validate_token(&expired).await,
            Err(AuthError::TokenExpired { .. })
        ));

        // nbf too far in future fails
        let not_ready = sign_hs_jwt(
            JwtAlgorithm::Hs256,
            secret,
            None,
            &serde_json::json!({
                "sub": "u",
                "iss": "https://auth.syssur.local",
                "aud": "syssur-api",
                "exp": now + 300,
                "nbf": now + 60,
            }),
        )
        .unwrap();
        assert!(matches!(
            validator.validate_token(&not_ready).await,
            Err(AuthError::TokenNotYetValid { .. })
        ));

        // Wrong issuer / audience fail
        let wrong_iss = sign_hs_jwt(
            JwtAlgorithm::Hs256,
            secret,
            None,
            &serde_json::json!({
                "sub": "u",
                "iss": "https://evil.example",
                "aud": "syssur-api",
                "exp": now + 300,
            }),
        )
        .unwrap();
        assert!(matches!(
            validator.validate_token(&wrong_iss).await,
            Err(AuthError::InvalidIssuer { .. })
        ));

        let wrong_aud = sign_hs_jwt(
            JwtAlgorithm::Hs256,
            secret,
            None,
            &serde_json::json!({
                "sub": "u",
                "iss": "https://auth.syssur.local",
                "aud": "wrong-aud",
                "exp": now + 300,
            }),
        )
        .unwrap();
        assert!(matches!(
            validator.validate_token(&wrong_aud).await,
            Err(AuthError::InvalidAudience { .. })
        ));

        // alg: "none" is strictly rejected
        let alg_none = format!(
            "{}.{}.",
            URL_SAFE_NO_PAD.encode(br#"{"alg":"none"}"#),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).unwrap())
        );
        assert!(matches!(
            validator.validate_token(&alg_none).await,
            Err(AuthError::MalformedToken(_)) | Err(AuthError::UnsupportedAlgorithm(_))
        ));
    }

    #[tokio::test]
    async fn validates_rs256_es256_eddsa_and_blocks_algorithm_confusion() {
        let rng = SystemRandom::new();
        let now = now_secs();

        // 1. Check static JWKS first (RS256 using PKCS#1 RSAPrivateKey DER fixture)
        let rsa_der = STANDARD.decode(TEST_RSA_PKCS1_DER_B64).unwrap();
        let rsa_kp = RsaKeyPair::from_der(&rsa_der).unwrap();
        let rsa_jwk = Jwk {
            kty: "RSA".to_string(),
            kid: Some("rsa-1".to_string()),
            alg: Some("RS256".to_string()),
            r#use: Some("sig".to_string()),
            n: Some(TEST_RSA_MOD_B64U.to_string()),
            e: Some(TEST_RSA_EXP_B64U.to_string()),
            ..Default::default()
        };
        let rsa_claims = serde_json::json!({ "sub": "rsa-user", "exp": now + 300 });
        let rsa_header = serde_json::json!({ "alg": "RS256", "kid": "rsa-1", "typ": "JWT" });
        let rsa_input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&rsa_header).unwrap()),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&rsa_claims).unwrap())
        );
        let mut rsa_sig = vec![0u8; rsa_kp.public().modulus_len()];
        rsa_kp
            .sign(&RSA_PKCS1_SHA256, &rng, rsa_input.as_bytes(), &mut rsa_sig)
            .unwrap();
        let rsa_jwt = format!("{rsa_input}.{}", URL_SAFE_NO_PAD.encode(&rsa_sig));

        // 2. ES256
        let ec_pkcs8 =
            EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let (ec_jwt, ec_jwk) = sign_es256_jwt(
            ec_pkcs8.as_ref(),
            "ec-1",
            &serde_json::json!({ "sub": "ec-user", "exp": now + 300 }),
        );

        // 3. EdDSA (Ed25519)
        let ed_pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let ed_kp = Ed25519KeyPair::from_pkcs8(ed_pkcs8.as_ref()).unwrap();
        let ed_jwk = Jwk {
            kty: "OKP".to_string(),
            kid: Some("ed-1".to_string()),
            alg: Some("EdDSA".to_string()),
            r#use: Some("sig".to_string()),
            crv: Some("Ed25519".to_string()),
            x: Some(URL_SAFE_NO_PAD.encode(ed_kp.public_key().as_ref())),
            ..Default::default()
        };
        let ed_header = serde_json::json!({ "alg": "EdDSA", "kid": "ed-1", "typ": "JWT" });
        let ed_claims = serde_json::json!({ "sub": "ed-user", "exp": now + 300 });
        let ed_input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&ed_header).unwrap()),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&ed_claims).unwrap())
        );
        let ed_sig = ed_kp.sign(ed_input.as_bytes());
        let ed_jwt = format!("{ed_input}.{}", URL_SAFE_NO_PAD.encode(ed_sig.as_ref()));

        let validator = TokenValidator::new(AuthConfig {
            mode: AuthMode::Required,
            static_jwks: Some(JwkSet {
                keys: vec![rsa_jwk, ec_jwk, ed_jwk],
            }),
            ..Default::default()
        })
        .unwrap();

        assert_eq!(
            validator.validate_token(&rsa_jwt).await.unwrap().subject,
            "rsa-user"
        );
        assert_eq!(
            validator.validate_token(&ec_jwt).await.unwrap().subject,
            "ec-user"
        );
        assert_eq!(
            validator.validate_token(&ed_jwt).await.unwrap().subject,
            "ed-user"
        );

        // Algorithm confusion: HS256 signed using RSA modulus against an RSA JWK must fail
        let confused = sign_hs_jwt(
            JwtAlgorithm::Hs256,
            TEST_RSA_MOD_B64U.as_bytes(),
            Some("rsa-1"),
            &rsa_claims,
        )
        .unwrap();
        assert!(validator.validate_token(&confused).await.is_err());
    }

    #[tokio::test]
    async fn oidc_discovery_jwks_caching_and_key_rotation_refresh() {
        let rng = SystemRandom::new();
        let now = now_secs();
        let pkcs8_1 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pkcs8_2 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();

        let claims_template = |sub: &str, issuer: &str| {
            serde_json::json!({
                "sub": sub,
                "iss": issuer,
                "aud": "syssur-client",
                "exp": now + 300,
                "preferred_username": sub
            })
        };

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let issuer = format!("http://{addr}");

        let (jwt_1, jwk_1) =
            sign_es256_jwt(pkcs8_1.as_ref(), "key-1", &claims_template("bob", &issuer));
        let (jwt_2, jwk_2) = sign_es256_jwt(
            pkcs8_2.as_ref(),
            "key-2",
            &claims_template("carol", &issuer),
        );

        let active_jwks = Arc::new(RwLock::new(JwkSet { keys: vec![jwk_1] }));
        let jwks_hits = Arc::new(AtomicUsize::new(0));

        #[derive(Clone)]
        struct OidcMockState {
            issuer: String,
            jwks: Arc<RwLock<JwkSet>>,
            hits: Arc<AtomicUsize>,
        }

        let state = OidcMockState {
            issuer: issuer.clone(),
            jwks: active_jwks.clone(),
            hits: jwks_hits.clone(),
        };

        let app = Router::new()
            .route(
                "/.well-known/openid-configuration",
                get(
                    |axum::extract::State(st): axum::extract::State<OidcMockState>| async move {
                        Json(serde_json::json!({
                            "issuer": st.issuer,
                            "jwks_uri": format!("{}/jwks.json", st.issuer),
                        }))
                    },
                ),
            )
            .route(
                "/jwks.json",
                get(
                    |axum::extract::State(st): axum::extract::State<OidcMockState>| async move {
                        st.hits.fetch_add(1, Ordering::SeqCst);
                        let set = st.jwks.read().await.clone();
                        Json(set)
                    },
                ),
            )
            .with_state(state);

        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let validator = TokenValidator::new(AuthConfig {
            mode: AuthMode::Optional,
            issuer: Some(issuer.clone()),
            audience: Some("syssur-client".to_string()),
            ..Default::default()
        })
        .unwrap();

        // Optional mode allows anonymous when no token is passed
        let anon = validator.authenticate_request(None, None).await.unwrap();
        assert!(!anon.authenticated);
        assert_eq!(anon.subject, "anonymous");

        // Optional mode still rejects malformed tokens
        assert!(validator
            .authenticate_request(Some("Bearer not-a-jwt"), None)
            .await
            .is_err());

        // Concurrent cold validations share one OIDC discovery/JWKS refresh.
        let mut first_fetches = Vec::new();
        for _ in 0..8 {
            let validator = validator.clone();
            let jwt = jwt_1.clone();
            first_fetches.push(tokio::spawn(
                async move { validator.validate_token(&jwt).await },
            ));
        }
        for task in first_fetches {
            assert_eq!(task.await.unwrap().unwrap().subject, "bob");
        }
        assert_eq!(jwks_hits.load(Ordering::SeqCst), 1);

        // Second validation uses cached JWKS without another HTTP hit
        let _ = validator.validate_token(&jwt_1).await.unwrap();
        assert_eq!(jwks_hits.load(Ordering::SeqCst), 1);

        // Rotate key on OIDC provider and wait >1s to cross refresh throttle window
        *active_jwks.write().await = JwkSet { keys: vec![jwk_2] };
        tokio::time::sleep(Duration::from_millis(1100)).await;

        // Unknown kid triggers automatic JWKS refresh and validates token #2
        let carol = validator.validate_token(&jwt_2).await.unwrap();
        assert_eq!(carol.subject, "carol");
        assert!(jwks_hits.load(Ordering::SeqCst) >= 2);

        srv.abort();
    }

    #[tokio::test]
    async fn jwks_failures_are_single_flight_and_typed() {
        let rng = SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(AtomicUsize::new(0));
        let app = Router::new()
            .route(
                "/jwks.json",
                get(
                    |axum::extract::State(hits): axum::extract::State<
                        Arc<AtomicUsize>,
                    >| async move {
                        hits.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        (
                            axum::http::StatusCode::SERVICE_UNAVAILABLE,
                            "temporarily unavailable",
                        )
                    },
                ),
            )
            .with_state(hits.clone());
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let jwt = sign_es256_jwt(
            pkcs8.as_ref(),
            "key-1",
            &serde_json::json!({
                "sub": "single-flight",
                "exp": now_secs() + 300
            }),
        )
        .0;
        let validator = TokenValidator::new_with_http_timeout(
            AuthConfig {
                mode: AuthMode::Required,
                jwks_uri: Some(format!("http://{addr}/jwks.json")),
                ..AuthConfig::default()
            },
            Duration::from_secs(1),
        )
        .unwrap();
        let mut requests = Vec::new();
        for _ in 0..6 {
            let validator = validator.clone();
            let jwt = jwt.clone();
            requests.push(tokio::spawn(
                async move { validator.validate_token(&jwt).await },
            ));
        }
        for task in requests {
            assert!(matches!(
                task.await.unwrap(),
                Err(AuthError::JwksFetchError(message))
                    if message.contains("HTTP 503: temporarily unavailable")
            ));
        }
        assert_eq!(hits.load(Ordering::SeqCst), 1);

        server.abort();
    }

    #[tokio::test]
    async fn jwks_http_deadline_is_bounded_and_typed() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new().route(
            "/slow.json",
            get(|| async {
                tokio::time::sleep(Duration::from_secs(2)).await;
                Json(serde_json::json!({ "keys": [] }))
            }),
        );
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let started = Instant::now();
        let error = fetch_jwks_with_timeout(
            &format!("http://{addr}/slow.json"),
            Duration::from_millis(75),
        )
        .await
        .unwrap_err();
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "deadline took {:?}",
            started.elapsed()
        );
        assert!(matches!(
            error,
            AuthRequestError::JwksHttp {
                source: AuthHttpError::Timeout { .. } | AuthHttpError::Transport(_),
                ..
            }
        ));
        server.abort();
    }

    #[tokio::test]
    async fn jwks_response_body_size_is_bounded_and_typed() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let app = Router::new().route(
            "/large.json",
            get(|| async { vec![b' '; 4 * 1024 * 1024 + 1] }),
        );
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let error =
            fetch_jwks_with_timeout(&format!("http://{addr}/large.json"), Duration::from_secs(2))
                .await
                .unwrap_err();
        assert!(matches!(
            error,
            AuthRequestError::JwksHttp {
                source: AuthHttpError::BodyTooLarge { limit: 4_194_304 },
                ..
            }
        ));
        server.abort();
    }

    #[test]
    fn multi_layer_rbac_resolution_precedence_and_prefix_matching() {
        let mut tier1_pkgs = std::collections::BTreeMap::new();
        tier1_pkgs.insert("OemCore".to_string(), PackageVisibility::BlackBox);
        tier1_pkgs.insert(
            "OemCore::PublicApi".to_string(),
            PackageVisibility::WhiteBox,
        );
        tier1_pkgs.insert("TopSecret".to_string(), PackageVisibility::Deny);

        let mut db_doc = ProjectPolicyDocument {
            project_id: "proj-1".to_string(),
            default_role: Role::Viewer,
            default_visibility: PackageVisibility::WhiteBox,
            default_packages: std::collections::BTreeMap::new(),
            rules: vec![
                SubjectPolicyRule {
                    group: Some("tier1-suppliers".to_string()),
                    role: Role::Editor,
                    default_visibility: PackageVisibility::WhiteBox,
                    packages: tier1_pkgs,
                    ..Default::default()
                },
                SubjectPolicyRule {
                    username: Some("carol".to_string()),
                    role: Role::Verifier,
                    default_visibility: PackageVisibility::BlackBox,
                    packages: std::collections::BTreeMap::new(),
                    ..Default::default()
                },
            ],
            updated_by: Some("admin".to_string()),
            updated_at_unix: 100,
        };
        db_doc
            .default_packages
            .insert("TopSecret".to_string(), PackageVisibility::Deny);

        let mapping = OidcClaimMapping::default();

        // 1. Direct user rule overrides group rule
        let mut carol = UserIdentity::anonymous();
        carol.authenticated = true;
        carol.subject = "u-carol".to_string();
        carol.preferred_username = Some("carol".to_string());
        carol.groups = vec!["tier1-suppliers".to_string()];
        let pol_carol = resolve_policy_for_identity(
            &carol,
            Some(&db_doc),
            None,
            &mapping,
            Role::Viewer,
            PackageVisibility::WhiteBox,
        );
        assert_eq!(pol_carol.role, Role::Verifier);
        assert_eq!(pol_carol.default_visibility, PackageVisibility::BlackBox);
        assert_eq!(
            pol_carol.package_visibility("TopSecret"),
            PackageVisibility::Deny
        );

        // 2. Group rule applies longest-prefix matching (`OemCore::PublicApi` > `OemCore`)
        let mut bob = UserIdentity::anonymous();
        bob.authenticated = true;
        bob.subject = "u-bob".to_string();
        bob.preferred_username = Some("bob".to_string());
        bob.groups = vec!["tier1-suppliers".to_string()];
        let pol_bob = resolve_policy_for_identity(
            &bob,
            Some(&db_doc),
            None,
            &mapping,
            Role::Viewer,
            PackageVisibility::WhiteBox,
        );
        assert_eq!(pol_bob.role, Role::Editor);
        assert_eq!(
            pol_bob.package_visibility("OemCore::Internal"),
            PackageVisibility::BlackBox
        );
        assert_eq!(
            pol_bob.package_visibility("OemCore::PublicApi"),
            PackageVisibility::WhiteBox
        );
        assert_eq!(
            pol_bob.package_visibility("TopSecret"),
            PackageVisibility::Deny
        );

        // 3. Unlisted authenticated user falls back to fail-closed Viewer (or OIDC role claim)
        let mut dave = UserIdentity::anonymous();
        dave.authenticated = true;
        dave.subject = "u-dave".to_string();
        let pol_dave = resolve_policy_for_identity(
            &dave,
            Some(&db_doc),
            None,
            &mapping,
            Role::Viewer,
            PackageVisibility::WhiteBox,
        );
        assert_eq!(pol_dave.role, Role::Viewer);

        dave.roles = vec!["syssur:admin".to_string()];
        let pol_dave_admin = resolve_policy_for_identity(
            &dave,
            Some(&db_doc),
            None,
            &mapping,
            Role::Viewer,
            PackageVisibility::WhiteBox,
        );
        assert_eq!(pol_dave_admin.role, Role::Admin);
    }

    #[test]
    fn auth_config_keeps_the_legacy_exhaustive_struct_literal_shape() {
        let config = AuthConfig {
            mode: AuthMode::Disabled,
            issuer: None,
            audience: None,
            jwks_uri: None,
            static_jwks: None,
            hs_secret: None,
            allowed_algorithms: JwtAlgorithm::all_asymmetric(),
            clock_skew_secs: 60,
            jwks_cache_ttl_secs: 300,
            require_exp: true,
            roles_claim: None,
            groups_claim: None,
        };
        assert_eq!(
            TokenValidator::new_with_http_timeout(config, Duration::from_secs(10))
                .unwrap()
                .mode(),
            AuthMode::Disabled
        );
    }
}
