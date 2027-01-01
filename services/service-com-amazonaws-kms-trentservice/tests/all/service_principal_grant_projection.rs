// SPDX-License-Identifier: CC0-1.0

//! How a grant whose grantee, or whose nominated retirer, is an AWS SERVICE is PROJECTED onto
//! the wire, driven end to end over [`super::harness`].
//!
//! THE RULE UNDER TEST: `GrantListEntry` reports a grant's principals as IDENTITIES. The
//! grantee is "the identity that gets the permissions in the grant … if the grantee principal
//! is an Amazon Web Services service, the GranteePrincipal field contains an Amazon Web
//! Services service principal"
//! (`smithy_query(query="doc",shape="GrantListEntry",member="GranteePrincipal")`), and
//! `RetiringPrincipal` is "the principal that can retire the grant"
//! (`smithy_query(query="doc",shape="GrantListEntry",member="RetiringPrincipal")`) — which, for
//! a grant whose retirement was nominated to a service, IS that service principal. So a client
//! auditing a key's grants reads who holds one and who may withdraw it from those two members
//! alone, whichever member of `CreateGrant` named them, while the service-typed members say
//! that the principal is a service rather than an identity of the account.
//!
//! The rows differ along what the rule generalises over: which half is a service (both, the
//! grantee only, the retirer only), and the FORM of the service principal (the global
//! `<service>.amazonaws.com` and the Regional `<service>.<region>.amazonaws.com`).

use serde_json::json;

use super::harness::{ok, principal, router, text};

/// A grant for a service principal must be confined to the resource the service acts on behalf
/// of ("when you specify a GranteeServicePrincipal, you must also specify a SourceArn grant
/// constraint"), so every row carries one.
const SOURCE_ARN: &str = "arn:aws:bedrock-agentcore:us-east-1:000000000000:memory/Row-0123456789";

/// One row: the principal members the grant is created with, and the identities its listing
/// must report.
struct Row {
    case: &'static str,
    /// The grantee half, as the request names it: `(member, value)`.
    grantee: (&'static str, String),
    /// The retiring half, likewise.
    retiring: (&'static str, String),
    /// The `GranteePrincipal` and `RetiringPrincipal` the listing reports.
    grantee_identity: String,
    retiring_identity: String,
}

/// RULE: `ListGrants` reports the grantee and the nominated retirer of a grant as identities —
/// a service principal for a half named as a service, the ARN for a half named as an identity of
/// the account — beside the service-typed members that say which half is a service.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_services_grant_reports_that_service_as_both_identities() {
    let global = "bedrock-agentcore.amazonaws.com".to_string();
    let regional = "bedrock-agentcore.us-east-1.amazonaws.com".to_string();
    let retirer = principal("role/Retirer");
    let rows: Vec<Row> = vec![
        Row {
            case: "a service that holds the grant and retires it, named globally",
            grantee: ("GranteeServicePrincipal", global.clone()),
            retiring: ("RetiringServicePrincipal", global.clone()),
            grantee_identity: global.clone(),
            retiring_identity: global.clone(),
        },
        Row {
            case: "the same, named at one Region",
            grantee: ("GranteeServicePrincipal", regional.clone()),
            retiring: ("RetiringServicePrincipal", regional.clone()),
            grantee_identity: regional.clone(),
            retiring_identity: regional.clone(),
        },
        Row {
            case: "a service grantee whose retirer is an identity of the account",
            grantee: ("GranteeServicePrincipal", regional.clone()),
            retiring: ("RetiringPrincipal", retirer.clone()),
            grantee_identity: regional,
            retiring_identity: retirer.clone(),
        },
        Row {
            case: "an identity grantee whose retirer is a service",
            grantee: ("GranteePrincipal", retirer.clone()),
            retiring: ("RetiringServicePrincipal", global.clone()),
            grantee_identity: retirer,
            retiring_identity: global,
        },
    ];

    let router = router();
    for row in rows {
        let key_id = text(
            row.case,
            &ok(&router, "CreateKey", &json!({})).await["KeyMetadata"],
            "KeyId",
        );
        let mut request = json!({
            "KeyId": key_id,
            "Operations": ["Decrypt", "GenerateDataKey"],
            "Constraints": {"SourceArn": SOURCE_ARN},
            "Name": "one-resources-grant",
        });
        request[row.grantee.0] = json!(row.grantee.1);
        request[row.retiring.0] = json!(row.retiring.1);
        ok(&router, "CreateGrant", &request).await;

        let listed = ok(&router, "ListGrants", &json!({"KeyId": key_id})).await;
        let grants = listed["Grants"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            grants.len(),
            1,
            "case {:?}: expected the one grant the row created, got {listed}",
            row.case
        );
        let grant = &grants[0];
        assert_eq!(
            (
                grant["GranteePrincipal"].as_str().unwrap_or_default(),
                grant["RetiringPrincipal"].as_str().unwrap_or_default()
            ),
            (row.grantee_identity.as_str(), row.retiring_identity.as_str()),
            "case {:?}: expected the identities ({:?}, {:?}), got {grant}",
            row.case,
            row.grantee_identity,
            row.retiring_identity
        );
        // And what the listing REPORTS as the principal that can retire the grant is what a
        // listing of retirable grants ANSWERS for: a client reads the member off one and asks
        // the other for it, whichever member of `CreateGrant` nominated it. Asked for the
        // SERVICE-nominated rows, a service principal being no identity of the account to
        // resolve; an identity-nominated grant is `super::grants`'s own rule.
        let retiring_is_service = row.retiring.0 == "RetiringServicePrincipal";
        // The service-typed members carry only the halves the request named as a service, which
        // is what says the identity above IS a service rather than one of the account's.
        for (member, named) in [
            ("GranteeServicePrincipal", row.grantee),
            ("RetiringServicePrincipal", row.retiring),
        ] {
            let expected = (named.0 == member).then_some(named.1.as_str());
            assert_eq!(
                grant[member].as_str(),
                expected,
                "case {:?}: expected {member} {expected:?}, got {grant}",
                row.case
            );
        }

        if retiring_is_service {
            let retirable = ok(
                &router,
                "ListRetirableGrants",
                &json!({"RetiringPrincipal": row.retiring_identity}),
            )
            .await;
            let found = retirable["Grants"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .any(|entry| entry["GrantId"] == grant["GrantId"]);
            assert!(
                found,
                "case {:?}: expected the grant retirable by {:?}, got {retirable}",
                row.case, row.retiring_identity
            );
        }
    }
}
