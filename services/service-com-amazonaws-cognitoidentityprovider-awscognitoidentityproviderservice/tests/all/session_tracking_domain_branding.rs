// SPDX-License-Identifier: CC0-1.0

//! The branding a user pool's hosted domains may serve while the pool tracks its
//! users' sessions, over the wire through the router exactly as an SDK drives it
//! (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The RULE under test: server-side session tracking is part of the managed login
//! stack — "a value of `1` indicates hosted UI (classic) and a version of `2`
//! indicates managed login"
//! (`smithy_query(query="doc",shape="CreateUserPoolDomainRequest",member="ManagedLoginVersion")`)
//! — so a pool whose `UserSessionTracking` is on holds only domains on managed
//! login: a `CreateUserPoolDomain` or an `UpdateUserPoolDomain` that would leave
//! one of its domains on hosted UI (classic) is refused with HTTP 400 and the
//! modelled `InvalidParameterException`
//! (`smithy_query(query="operation",operation="CreateUserPoolDomain,UpdateUserPoolDomain")`),
//! storing nothing, while the managed-login request is served and read back at the
//! version it asked for. A pool that tracks no sessions asks nothing of the
//! branding, which is the same coupling `SetUserPoolSessionConfiguration` asks of
//! the pool's stored domains the other way round.
//!
//! The rows span what the rule generalises over: the branding version the request
//! names (managed login, hosted UI classic, a version the member names nothing
//! for, and the member absent altogether), which of the pool's two domain slots
//! the domain lives in (`UserPoolType.Domain` and `UserPoolType.CustomDomain`),
//! both modelled `UserSessionTrackingType` values, and — for the update — the
//! members the request carries beside the pair. Every assertion names its case and
//! reports the value it saw.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::saml_signing_certificate::{call, error_code, error_message, ok, router};

/// The Region every pool and call of this suite is signed for.
const REGION: &str = "us-east-1";

/// An ACM certificate ARN, which is what makes a request a CUSTOM domain
/// (`CreateUserPoolDomain.CustomDomainConfig`).
const CERTIFICATE: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/11111111-2222-3333-4444-555555555555";

/// The branding versions `ManagedLoginVersion` names: "A value of `1` indicates
/// hosted UI (classic) and a version of `2` indicates managed login"
/// (`smithy_query(query="doc",shape="CreateUserPoolDomainRequest",member="ManagedLoginVersion")`).
const HOSTED_UI_CLASSIC: i64 = 1;
const MANAGED_LOGIN: i64 = 2;

/// A version the member names nothing for. `ManagedLoginVersion` targets
/// `WrappedIntegerType`, which carries no range, so such a value asks for no
/// managed login exactly as a request carrying the member not at all does.
const UNNAMED_VERSION: i64 = 7;

/// The sentence a create that would give a session-tracking pool a domain off
/// managed login is refused with: the whole text is fixed for this error class,
/// and the version in it is the branding stack such a pool's domains serve.
fn needs_managed_login_message() -> String {
    format!(
        "Domains for a user pool with user session tracking enabled must use managed login \
         (ManagedLoginVersion {MANAGED_LOGIN})."
    )
}

/// The sentence an update that would move such a pool's domain to hosted UI
/// (classic) is refused with: fixed text in full, naming neither the pool nor the
/// domain.
const CANNOT_LEAVE_MANAGED_LOGIN: &str =
    "Cannot change a domain to the hosted UI (classic) while user session tracking is enabled \
     for the user pool.";

/// The sentence a create is refused with when the pool it names already holds a
/// domain of that kind: fixed text in full, reporting the state of the POOL.
const POOL_ALREADY_HAS_A_DOMAIN: &str = "User pool already has a domain configured.";

/// A pool named `name` whose `UserSessionTracking` is `tracking`, and its minted
/// id. The pool is created on the plan a create naming none carries
/// (`ESSENTIALS`), which is the cheapest one whose features include both session
/// tracking and managed login.
async fn pool(router: &MultiServiceRouter, name: &str, tracking: &str) -> String {
    let created = ok(router, REGION, "CreateUserPool", &json!({ "PoolName": name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: a minted pool id: {created}"))
        .to_string();
    ok(
        router,
        REGION,
        "SetUserPoolSessionConfiguration",
        &json!({
            "UserPoolId": user_pool_id,
            "UserSessionTracking": tracking,
            "TokenSession": { "MaxPerUser": 5 },
        }),
    )
    .await;
    user_pool_id
}

/// A `CreateUserPoolDomain`/`UpdateUserPoolDomain` request for `user_pool_id` and
/// `domain`, carrying `version` when the row names one and the certificate when
/// the domain is a custom one.
fn domain_request(
    user_pool_id: &str,
    domain: &str,
    custom: bool,
    version: Option<i64>,
) -> Value {
    let mut request = json!({ "UserPoolId": user_pool_id, "Domain": domain });
    let body = request
        .as_object_mut()
        .unwrap_or_else(|| panic!("the request is an object"));
    if custom {
        body.insert(
            "CustomDomainConfig".to_string(),
            json!({ "CertificateArn": CERTIFICATE }),
        );
    }
    if let Some(version) = version {
        body.insert("ManagedLoginVersion".to_string(), json!(version));
    }
    request
}

/// The `DomainDescription` `DescribeUserPoolDomain` reports for `domain`.
async fn described(router: &MultiServiceRouter, domain: &str) -> Value {
    let read = ok(
        router,
        REGION,
        "DescribeUserPoolDomain",
        &json!({ "Domain": domain }),
    )
    .await;
    read["DomainDescription"].clone()
}

/// One row of the create table.
struct CreateCase {
    case: &'static str,
    /// A slug unique to the row, so each row's pool and domain names are its own.
    slug: &'static str,
    tracking: &'static str,
    /// Whether the row asks for a CUSTOM domain rather than a prefix one.
    custom: bool,
    /// The `ManagedLoginVersion` the create asks for; `None` carries the member
    /// not at all.
    version: Option<i64>,
    admitted: bool,
}

/// The table. The rows differ along the branding version the create names, along
/// which of the pool's two domain slots it would fill, and along the tracking mode
/// the pool holds (both modelled `UserSessionTrackingType` values).
const CREATE_CASES: [CreateCase; 10] = [
    CreateCase {
        case: "a managed login prefix domain for a session-tracking pool",
        slug: "trk-managed",
        tracking: "ENABLED",
        custom: false,
        version: Some(MANAGED_LOGIN),
        admitted: true,
    },
    CreateCase {
        case: "a hosted UI classic prefix domain for a session-tracking pool",
        slug: "trk-classic",
        tracking: "ENABLED",
        custom: false,
        version: Some(HOSTED_UI_CLASSIC),
        admitted: false,
    },
    CreateCase {
        case: "a prefix domain naming no version for a session-tracking pool",
        slug: "trk-absent",
        tracking: "ENABLED",
        custom: false,
        version: None,
        admitted: false,
    },
    CreateCase {
        case: "a prefix domain at a version the member names nothing for, for a session-tracking \
               pool",
        slug: "trk-unnamed",
        tracking: "ENABLED",
        custom: false,
        version: Some(UNNAMED_VERSION),
        admitted: false,
    },
    CreateCase {
        case: "a managed login custom domain for a session-tracking pool",
        slug: "trk-custom-managed",
        tracking: "ENABLED",
        custom: true,
        version: Some(MANAGED_LOGIN),
        admitted: true,
    },
    CreateCase {
        case: "a hosted UI classic custom domain for a session-tracking pool",
        slug: "trk-custom-classic",
        tracking: "ENABLED",
        custom: true,
        version: Some(HOSTED_UI_CLASSIC),
        admitted: false,
    },
    CreateCase {
        case: "a hosted UI classic prefix domain for a pool that tracks no sessions",
        slug: "off-classic",
        tracking: "DISABLED",
        custom: false,
        version: Some(HOSTED_UI_CLASSIC),
        admitted: true,
    },
    CreateCase {
        case: "a prefix domain naming no version for a pool that tracks no sessions",
        slug: "off-absent",
        tracking: "DISABLED",
        custom: false,
        version: None,
        admitted: true,
    },
    CreateCase {
        case: "a managed login prefix domain for a pool that tracks no sessions",
        slug: "off-managed",
        tracking: "DISABLED",
        custom: false,
        version: Some(MANAGED_LOGIN),
        admitted: true,
    },
    CreateCase {
        case: "a hosted UI classic custom domain for a pool that tracks no sessions",
        slug: "off-custom-classic",
        tracking: "DISABLED",
        custom: true,
        version: Some(HOSTED_UI_CLASSIC),
        admitted: true,
    },
];

/// The name a row's domain is created under: a single label for a prefix domain,
/// a fully-qualified name for a custom one (`CreateUserPoolDomain.Domain`).
fn domain_name(slug: &str, custom: bool) -> String {
    if custom {
        format!("{slug}.session.example.com")
    } else {
        format!("domain-{slug}")
    }
}

/// The branding version a stored domain reports, as a number.
fn stored_version(description: &Value) -> Option<i64> {
    description
        .get("ManagedLoginVersion")
        .and_then(Value::as_i64)
}

/// RULE: a pool that tracks its users' sessions server-side holds only domains on
/// managed login, so a create that would leave one of its domains on hosted UI
/// (classic) — at that version, at a version the member names nothing for, or
/// naming no version at all — is refused with HTTP 400
/// `InvalidParameterException` and stores nothing, while the managed-login create
/// is served and reads back at the version it asked for. A pool that tracks no
/// sessions takes every version.
#[tokio::test]
async fn a_session_tracking_pool_takes_only_managed_login_domains() {
    let router = router();

    for row in &CREATE_CASES {
        let case = row.case;
        let user_pool_id = pool(&router, &format!("session-domain-{}", row.slug), row.tracking).await;
        let domain = domain_name(row.slug, row.custom);
        let request = domain_request(&user_pool_id, &domain, row.custom, row.version);
        let (status, payload) = call(&router, REGION, "CreateUserPoolDomain", &request).await;

        if row.admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: this combination is served, got {status} with {payload}"
            );
            // The version the domain SERVES is the one the request selected:
            // managed login when it asked for it, hosted UI (classic) otherwise.
            let served = if row.version == Some(MANAGED_LOGIN) {
                MANAGED_LOGIN
            } else {
                HOSTED_UI_CLASSIC
            };
            let answered = payload.get("ManagedLoginVersion").and_then(Value::as_i64);
            assert_eq!(
                answered,
                Some(served),
                "case {case:?}: the create must answer ManagedLoginVersion {served}, got {payload}"
            );
            // Read back through the implemented reader: what the create stored is
            // what a later read of the domain reports.
            let description = described(&router, &domain).await;
            assert_eq!(
                stored_version(&description),
                Some(served),
                "case {case:?}: the stored domain must report ManagedLoginVersion {served}, got \
                 {description}"
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "InvalidParameterException",
                needs_managed_login_message().as_str()
            ),
            "case {case:?}: expected the managed-login refusal, got {status} with {payload}"
        );
        // A refused create claimed no name, which this reader reports by binding
        // no member of the description.
        let description = described(&router, &domain).await;
        assert_eq!(
            description.get("Domain"),
            None,
            "case {case:?}: a refused create must store nothing, got {description}"
        );
    }
}

/// One row of the update table: the members the update carries beside the pair,
/// and whether that update is served.
struct UpdateCase {
    case: &'static str,
    slug: &'static str,
    /// Whether the stored domain is a CUSTOM one.
    custom: bool,
    /// The members the `UpdateUserPoolDomain` request carries beside
    /// `UserPoolId` and `Domain`, as the JSON text of an object.
    members: &'static str,
    admitted: bool,
}

/// The table. Every row's pool tracks sessions and holds one managed-login
/// domain; the rows differ along the branding version the update names, along the
/// slot the stored domain lives in, and along what the update carries when it
/// names no version at all.
const UPDATE_CASES: [UpdateCase; 6] = [
    UpdateCase {
        case: "an update moving a prefix domain to hosted UI classic",
        slug: "upd-classic",
        custom: false,
        members: r#"{ "ManagedLoginVersion": 1 }"#,
        admitted: false,
    },
    UpdateCase {
        case: "an update naming a version the member names nothing for",
        slug: "upd-unnamed",
        custom: false,
        members: r#"{ "ManagedLoginVersion": 7 }"#,
        admitted: false,
    },
    UpdateCase {
        case: "an update moving a custom domain to hosted UI classic",
        slug: "upd-custom-classic",
        custom: true,
        members: r#"{ "ManagedLoginVersion": 1 }"#,
        admitted: false,
    },
    UpdateCase {
        case: "an update restating managed login on a prefix domain",
        slug: "upd-managed",
        custom: false,
        members: r#"{ "ManagedLoginVersion": 2 }"#,
        admitted: true,
    },
    UpdateCase {
        case: "an update of a prefix domain that names no version",
        slug: "upd-nothing",
        custom: false,
        members: "{}",
        admitted: true,
    },
    UpdateCase {
        case: "an update of a custom domain's certificate that names no version",
        slug: "upd-custom-cert",
        custom: true,
        members: "{}",
        admitted: true,
    },
];

/// RULE: the same coupling holds for an update — a pool that tracks its users'
/// sessions cannot have a domain of its moved to hosted UI (classic), so such an
/// update is refused with HTTP 400 `InvalidParameterException` and leaves the
/// stored branding version alone, while an update that restates managed login or
/// names no version at all is served.
#[tokio::test]
async fn an_update_cannot_move_a_session_tracking_pools_domain_off_managed_login() {
    let router = router();

    for row in &UPDATE_CASES {
        let case = row.case;
        let user_pool_id = pool(&router, &format!("session-update-{}", row.slug), "ENABLED").await;
        let domain = domain_name(row.slug, row.custom);
        ok(
            &router,
            REGION,
            "CreateUserPoolDomain",
            &domain_request(&user_pool_id, &domain, row.custom, Some(MANAGED_LOGIN)),
        )
        .await;

        let mut body = json!({ "UserPoolId": user_pool_id, "Domain": domain });
        let members: Value = serde_json::from_str(row.members)
            .unwrap_or_else(|error| panic!("case {case:?}: the members parse ({error})"));
        let object = body
            .as_object_mut()
            .unwrap_or_else(|| panic!("case {case:?}: the request is an object"));
        for (member, value) in members
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: the members are an object"))
        {
            object.insert(member.clone(), value.clone());
        }
        // A custom domain is addressed by its fully-qualified name, which this
        // operation reads as a custom domain's only when the request carries the
        // certificate configuration, so every custom row restates it: "this
        // operation updates the SSL certificate for user pool custom domains"
        // (`UpdateUserPoolDomain`).
        if row.custom {
            object.insert(
                "CustomDomainConfig".to_string(),
                json!({ "CertificateArn": CERTIFICATE }),
            );
        }
        let (status, payload) = call(&router, REGION, "UpdateUserPoolDomain", &body).await;

        if row.admitted {
            assert_eq!(
                status, 200,
                "case {case:?}: this update is served, got {status} with {payload}"
            );
        } else {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (400, "InvalidParameterException", CANNOT_LEAVE_MANAGED_LOGIN),
                "case {case:?}: expected the downgrade refusal, got {status} with {payload}"
            );
        }

        // Served or refused, the domain the pool holds is still on managed login:
        // a refused update changed nothing, and an admitted one asked for no move.
        let description = described(&router, &domain).await;
        assert_eq!(
            stored_version(&description),
            Some(MANAGED_LOGIN),
            "case {case:?}: the stored domain must still report ManagedLoginVersion \
             {MANAGED_LOGIN}, got {description}"
        );
    }
}

/// RULE: a create for a pool that already holds a domain of the kind it asks for
/// reports the STATE OF THE POOL — it already has a domain configured — whatever
/// branding version the request names, so a caller cannot read it as a prefix
/// that is merely taken.
#[tokio::test]
async fn a_second_domain_reports_that_the_pool_already_has_one() {
    let router = router();
    let user_pool_id = pool(&router, "session-second-domain", "ENABLED").await;
    ok(
        &router,
        REGION,
        "CreateUserPoolDomain",
        &domain_request(&user_pool_id, "first-prefix", false, Some(MANAGED_LOGIN)),
    )
    .await;

    // The rows differ along the branding version the second create names,
    // including the versions the pool's session tracking would otherwise refuse:
    // the pool's own configuration is what it collides with first.
    for (case, version) in [
        ("a second domain asking for managed login", Some(MANAGED_LOGIN)),
        (
            "a second domain asking for hosted UI classic",
            Some(HOSTED_UI_CLASSIC),
        ),
        ("a second domain naming no version", None),
    ] {
        let domain = format!("second-prefix-{}", version.unwrap_or_default());
        let (status, payload) = call(
            &router,
            REGION,
            "CreateUserPoolDomain",
            &domain_request(&user_pool_id, &domain, false, version),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                400,
                "InvalidParameterException",
                POOL_ALREADY_HAS_A_DOMAIN
            ),
            "case {case:?}: expected the already-configured refusal, got {status} with {payload}"
        );
        let description = described(&router, &domain).await;
        assert_eq!(
            description.get("Domain"),
            None,
            "case {case:?}: a refused create must store nothing, got {description}"
        );
    }
}
