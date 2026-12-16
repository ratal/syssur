//! Server-side multi-layer RBAC policy resolution combining persisted
//! [`ProjectPolicyDocument`] rules (Admin API + Forge sync), optional static
//! policy files, OIDC/JWT `roles`/`groups` claim mapping, and fail-closed defaults.

use crate::UserIdentity;
use std::collections::BTreeMap;
pub use syssur_model::policy::{
    AccessPolicy, LocalPolicy, PackageVisibility, PolicyFileSpec, ProjectPolicyDocument, Role,
    SubjectPolicyRule, WriteScope,
};

/// Configurable mapping from OIDC/JWT role/group claims to Syssur [`Role`]s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OidcClaimMapping {
    pub explicit_roles: BTreeMap<String, Role>,
    pub allow_standard_names: bool,
}

impl Default for OidcClaimMapping {
    fn default() -> Self {
        let mut explicit_roles = BTreeMap::new();
        explicit_roles.insert("syssur:admin".to_string(), Role::Admin);
        explicit_roles.insert("syssur-admin".to_string(), Role::Admin);
        explicit_roles.insert("syssur:editor".to_string(), Role::Editor);
        explicit_roles.insert("syssur-editor".to_string(), Role::Editor);
        explicit_roles.insert("syssur:verifier".to_string(), Role::Verifier);
        explicit_roles.insert("syssur-verifier".to_string(), Role::Verifier);
        explicit_roles.insert("syssur:viewer".to_string(), Role::Viewer);
        explicit_roles.insert("syssur-viewer".to_string(), Role::Viewer);
        Self {
            explicit_roles,
            allow_standard_names: true,
        }
    }
}

impl OidcClaimMapping {
    /// Extracts the highest matching [`Role`] from an authenticated [`UserIdentity`]'s
    /// `roles` and `groups` claims.
    pub fn role_from_identity(&self, identity: &UserIdentity) -> Option<Role> {
        if !identity.authenticated {
            return None;
        }
        let mut best: Option<Role> = None;
        for claim in identity.roles.iter().chain(identity.groups.iter()) {
            let lower = claim.trim().to_ascii_lowercase();
            let mapped = self.explicit_roles.get(&lower).copied().or_else(|| {
                self.allow_standard_names
                    .then(|| Role::parse_loose(&lower))
                    .flatten()
            });
            if let Some(r) = mapped {
                best = Some(best.map_or(r, |cur| cur.max(r)));
            }
        }
        best
    }
}

fn rule_matches_identity(rule: &SubjectPolicyRule, identity: &UserIdentity) -> bool {
    if let Some(ref subj) = rule.subject {
        if !identity.subject.eq_ignore_ascii_case(subj.trim()) {
            return false;
        }
    }
    if let Some(ref uname) = rule.username {
        let want = uname.trim();
        let matched = identity
            .preferred_username
            .as_deref()
            .is_some_and(|u| u.eq_ignore_ascii_case(want))
            || identity.subject.eq_ignore_ascii_case(want)
            || identity.display_name.eq_ignore_ascii_case(want);
        if !matched {
            return false;
        }
    }
    if let Some(ref email) = rule.email {
        let want = email.trim();
        let matched = identity
            .email
            .as_deref()
            .is_some_and(|e| e.eq_ignore_ascii_case(want));
        if !matched {
            return false;
        }
    }
    if let Some(ref grp) = rule.group {
        if !identity.has_group(grp.trim()) {
            return false;
        }
    }
    if let Some(ref role_claim) = rule.oidc_role {
        if !identity.has_role(role_claim.trim()) {
            return false;
        }
    }
    // Require at least one matcher field to be present so empty rules never act as wildcard Admin.
    rule.subject.is_some()
        || rule.username.is_some()
        || rule.email.is_some()
        || rule.group.is_some()
        || rule.oidc_role.is_some()
}

fn apply_doc_to_identity(
    doc: &ProjectPolicyDocument,
    identity: &UserIdentity,
) -> Option<LocalPolicy> {
    // 1. Direct user rule (subject / username / email) takes highest precedence.
    let direct_matches: Vec<&SubjectPolicyRule> = doc
        .rules
        .iter()
        .filter(|r| r.is_direct_user_rule() && rule_matches_identity(r, identity))
        .collect();
    if !direct_matches.is_empty() {
        return Some(merge_matched_rules(doc, &direct_matches));
    }

    // 2. Group / OIDC role rule inside project policy document.
    let group_matches: Vec<&SubjectPolicyRule> = doc
        .rules
        .iter()
        .filter(|r| !r.is_direct_user_rule() && rule_matches_identity(r, identity))
        .collect();
    if !group_matches.is_empty() {
        return Some(merge_matched_rules(doc, &group_matches));
    }

    None
}

fn merge_matched_rules(doc: &ProjectPolicyDocument, rules: &[&SubjectPolicyRule]) -> LocalPolicy {
    let mut role = Role::Viewer;
    let mut default_vis = doc.default_visibility;
    let mut package_rules = doc.default_packages.clone();
    for (idx, r) in rules.iter().enumerate() {
        if idx == 0 {
            role = r.role;
            default_vis = r.default_visibility;
        } else {
            role = role.max(r.role);
            default_vis = more_restrictive_visibility(default_vis, r.default_visibility);
        }
        for (pkg, &vis) in &r.packages {
            package_rules
                .entry(pkg.clone())
                .and_modify(|existing| *existing = more_restrictive_visibility(*existing, vis))
                .or_insert(vis);
        }
    }
    LocalPolicy {
        role,
        default_visibility: default_vis,
        package_rules,
    }
}

/// Combines visibility rules conservatively (Deny > BlackBox > WhiteBox) when multiple
/// rules match the same user/package so an explicit restriction cannot be bypassed.
pub const fn more_restrictive_visibility(
    a: PackageVisibility,
    b: PackageVisibility,
) -> PackageVisibility {
    match (a, b) {
        (PackageVisibility::Deny, _) | (_, PackageVisibility::Deny) => PackageVisibility::Deny,
        (PackageVisibility::BlackBox, _) | (_, PackageVisibility::BlackBox) => {
            PackageVisibility::BlackBox
        }
        _ => PackageVisibility::WhiteBox,
    }
}

/// Multi-layer policy resolver used by `syssur-server`.
///
/// Precedence (highest to lowest):
/// 1. Explicit matching rule in DB [`ProjectPolicyDocument`] (direct user > group/role).
/// 2. Explicit matching rule in static [`ProjectPolicyDocument`] (`SYSSUR_POLICY_FILE`).
/// 3. Global OIDC/JWT role claim (`syssur:admin`, `editor`, `verifier`, `viewer`, etc.)
///    combined with project/static default package visibility rules.
/// 4. Project DB defaults (if a project policy document exists) or static file defaults.
/// 5. Server fallback defaults (fail-closed `Viewer` when auth is `Required`, `Editor` when `Disabled`).
pub fn resolve_policy_for_identity(
    identity: &UserIdentity,
    db_policy: Option<&ProjectPolicyDocument>,
    static_policy: Option<&ProjectPolicyDocument>,
    claim_mapping: &OidcClaimMapping,
    fallback_role: Role,
    fallback_visibility: PackageVisibility,
) -> LocalPolicy {
    // Layer 1: DB explicit rule for this user/group.
    if let Some(doc) = db_policy {
        if let Some(mut resolved) = apply_doc_to_identity(doc, identity) {
            // OIDC global Admin still cannot downgrade an explicit per-project Admin rule,
            // while an OIDC `syssur:admin` remains Admin unless explicitly restricted.
            if claim_mapping.role_from_identity(identity) == Some(Role::Admin)
                && !doc
                    .rules
                    .iter()
                    .any(|r| r.is_direct_user_rule() && rule_matches_identity(r, identity))
            {
                resolved.role = Role::Admin;
            }
            return resolved;
        }
    }

    // Layer 2: Static policy file explicit rule for this user/group.
    if let Some(doc) = static_policy {
        if let Some(resolved) = apply_doc_to_identity(doc, identity) {
            return resolved;
        }
    }

    // Collect baseline default package restrictions from DB or static policy.
    let (base_role, base_vis, base_packages) = if let Some(doc) = db_policy {
        (
            doc.default_role,
            doc.default_visibility,
            doc.default_packages.clone(),
        )
    } else if let Some(doc) = static_policy {
        (
            doc.default_role,
            doc.default_visibility,
            doc.default_packages.clone(),
        )
    } else {
        (fallback_role, fallback_visibility, BTreeMap::new())
    };

    // Layer 3: OIDC/JWT claim mapping overrides fallback/default role when present.
    let role = claim_mapping
        .role_from_identity(identity)
        .unwrap_or(base_role);

    LocalPolicy {
        role,
        default_visibility: base_vis,
        package_rules: base_packages,
    }
}
