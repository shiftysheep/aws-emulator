// SPDX-License-Identifier: CC0-1.0

//! What becomes of the records this store keeps ABOUT a web ACL once that web ACL is
//! deleted.
//!
//! The rule: a record this service keeps about ONE web ACL — the binding it is in front
//! of, the requests its data plane recorded, the rate-based counts and checks of its own
//! rules, and what its API security analysis made of its traffic — belongs to that web
//! ACL and has no identity of its own, so `DeleteWebACL` takes it with the web ACL. Each
//! of those maps is keyed by the `(Scope, Id)` or the ARN of a web ACL whose id is minted
//! unique ([`state::new_uuid`] never hands the same one out twice), so a record left
//! behind is one no request can ever read again and nothing can ever reclaim, while the
//! per-web-ACL bounds those maps carry — the sample population cap, the event-record cap
//! — are reset along with the web ACL they counted for. Deleting one web ACL therefore
//! leaves the store holding exactly the records of the web ACLs that are still there.
//!
//! The rows differ along what the rule generalises over: WHICH per-web-ACL map is
//! examined (five of them, each written by a different part of the service and keyed
//! differently), with a SECOND web ACL carrying records of its own as the control, so a
//! reclamation that threw away too much fails as surely as one that reclaimed nothing.
//!
//! The web ACLs are created and deleted over the wire through WAFv2's own control plane;
//! the per-web-ACL records are driven through the data plane's own entry point
//! ([`edge::decide`]) on the SAME shared engine, as [`crate::data_plane_request_inspection`]
//! drives them. The assertions read the store itself, because reclaimed memory is what
//! the rule is about: no response names these records once the web ACL is gone.

use serde_json::json;
use service_com_amazonaws_wafv2_awswaf_20190729::service::edge::{self, InspectedRequest};
use service_com_amazonaws_wafv2_awswaf_20190729::state::{
    self, BotRequestRecord, ComAmazonawsWafv2Awswaf20190729State,
};

use crate::web_acl_lifecycle::{visibility, Waf, TEST_REGION};

/// The `Scope` both web ACLs live in: an API Gateway stage is a REGIONAL protected
/// resource.
const SCOPE: &str = "REGIONAL";

/// `AnalyticsMode$CROSS_REGION`, the value that "enables security analytics" — what makes
/// the API security analysis record anything at all.
const CROSS_REGION: &str = "CROSS_REGION";

/// The rate-based rule every web ACL below carries, so its own rate counts and checks
/// exist to be reclaimed.
const RATE_RULE: &str = "rate-rule";

/// A stub protected resource: an API Gateway REST API stage, the one ARN form
/// `AssociateWebACLRequest$ResourceArn` documents for one. Each web ACL binds its own, so
/// no two of them decide one request.
fn stage_arn(suffix: &str) -> String {
    format!("arn:aws:apigateway:{TEST_REGION}::/restapis/a1b2c3d4e5/stages/{suffix}")
}

/// One web ACL of this suite: its name, id, ARN, lock token and the stage it is in front
/// of.
struct Fronting {
    name: String,
    id: String,
    arn: String,
    lock_token: String,
    stage: String,
}

/// Create a web ACL with security analytics on and a rate-based rule, put it in front of
/// its own stage, and answer what a delete of it needs.
async fn fronting(waf: &Waf, name: &str) -> Fronting {
    let created = waf
        .ok(
            "CreateWebACL",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "DefaultAction": { "Allow": {} },
                "VisibilityConfig": visibility(name),
                "AnalyticsConfig": { "Mode": CROSS_REGION },
                "Rules": [{
                    "Name": RATE_RULE,
                    "Priority": 0,
                    "Statement": {
                        "RateBasedStatement": {
                            "Limit": 1000,
                            "AggregateKeyType": "IP",
                            "EvaluationWindowSec": 300,
                        }
                    },
                    "Action": { "Count": {} },
                    "VisibilityConfig": visibility(RATE_RULE),
                }],
            }),
        )
        .await;
    let summary = &created["Summary"];
    let fronting = Fronting {
        name: name.to_string(),
        id: summary["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateWebACL must answer Summary.Id, got {created}"))
            .to_string(),
        arn: summary["ARN"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateWebACL must answer Summary.ARN, got {created}"))
            .to_string(),
        lock_token: summary["LockToken"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateWebACL must answer Summary.LockToken, got {created}"))
            .to_string(),
        stage: stage_arn(name),
    };
    waf.ok(
        "AssociateWebACL",
        json!({ "WebACLArn": &fronting.arn, "ResourceArn": &fronting.stage }),
    )
    .await;
    fronting
}

/// Drive one request through the web ACL in front of `stage`, so every per-web-ACL map
/// the data plane writes carries a record of it.
fn decide(engine: &std::sync::Arc<engine::InMemoryEngine>, stage: &str, path: &str) {
    let request = InspectedRequest {
        method: "GET".to_string(),
        uri_path: path.to_string(),
        query_string: String::new(),
        headers: vec![
            ("host".to_string(), "api.example.com:443".to_string()),
            ("user-agent".to_string(), "reclamation".to_string()),
            // The API security analysis is about traffic that PRESENTS credentials
            // (`EventActorSummary$AuthFingerprint`), so the request carries some.
            (
                "authorization".to_string(),
                "Bearer reclamation-token".to_string(),
            ),
        ],
        body: Vec::new(),
        client_ip: "198.51.100.5".to_string(),
        edge_forwarded_for: None,
    };
    assert!(
        edge::decide(&**engine, stage, &request).is_some(),
        "setup: the web ACL in front of {stage} must decide the request it is sent"
    );
}

/// Record one request against `web_acl_id`'s bot-visibility log, the one per-web-ACL log
/// nothing in this API fills — WAF's own bot visibility writes it, so a test puts the
/// record there the way [`crate::top_path_statistics`] does.
fn record_traffic(
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    web_acl_id: &str,
    uri_path: &str,
) {
    engine
        .state::<ComAmazonawsWafv2Awswaf20190729State>()
        .lock()
        .bot_requests
        .entry((SCOPE.to_string(), web_acl_id.to_string()))
        .or_default()
        .push(BotRequestRecord {
            observed_at_millis: state::now_millis(),
            uri_path: uri_path.to_string(),
            bot_name: "reclamation-bot".to_string(),
            bot_category: "monitoring".to_string(),
            bot_organization: "reclamation".to_string(),
        });
}

/// How many records one web ACL has in each per-web-ACL map, in the order the rows of the
/// table below name them.
fn records_of(
    store: &ComAmazonawsWafv2Awswaf20190729State,
    web_acl: &Fronting,
) -> Vec<(&'static str, usize)> {
    let key = (SCOPE.to_string(), web_acl.id.clone());
    vec![
        (
            "the bindings it is in front of",
            store
                .web_acl_associations
                .values()
                .filter(|association| association.web_acl_arn == web_acl.arn)
                .count(),
        ),
        (
            "the requests its data plane recorded",
            store.bot_requests.get(&key).map_or(0, Vec::len),
        ),
        (
            "the requests its sampling holds",
            store.sampled_requests.get(&key).map_or(0, Vec::len),
        ),
        (
            "the rate counts of its own rules",
            store
                .rate_based_counts
                .keys()
                .filter(|instance| instance.scope == key.0 && instance.web_acl_id == key.1)
                .count(),
        ),
        (
            "the rate checks of its own rules",
            store
                .rate_based_evaluations
                .keys()
                .filter(|instance| instance.scope == key.0 && instance.web_acl_id == key.1)
                .count(),
        ),
        (
            "what its security analysis made of its traffic",
            store
                .api_security_events
                .keys()
                .filter(|(scope, web_acl_id, _)| scope == &key.0 && web_acl_id == &key.1)
                .count(),
        ),
    ]
}

/// RULE: deleting a web ACL takes every record this store keeps about it, and leaves the
/// records of the web ACL that is still there untouched.
#[tokio::test]
async fn deleting_a_web_acl_reclaims_every_record_this_store_keeps_about_it() {
    let (waf, engine) = Waf::sharing_engine();
    let state =
        state::service_state(&*engine).expect("the wafv2 store is reachable from the shared engine");

    let deleted = fronting(&waf, "reclaimed-acl").await;
    let kept = fronting(&waf, "kept-acl").await;
    for path in ["/api/v1/accounts/12345", "/api/v1/orders/99"] {
        decide(&engine, &deleted.stage, path);
        decide(&engine, &kept.stage, path);
        record_traffic(&engine, &deleted.id, path);
        record_traffic(&engine, &kept.id, path);
    }

    // Both web ACLs hold records in every map, so a row below cannot pass against a
    // service that recorded nothing in the first place.
    for web_acl in [&deleted, &kept] {
        for (case, held) in records_of(&state.lock(), web_acl) {
            assert!(
                held > 0,
                "case {case:?} of {}: the setup must leave records to reclaim, got {held}",
                web_acl.name
            );
        }
    }

    // A web ACL is deleted through its own API, which first needs nothing in front of it
    // ("you can't delete a web ACL if it's associated with a resource", `DeleteWebACL`).
    waf.ok(
        "DisassociateWebACL",
        json!({ "ResourceArn": &deleted.stage }),
    )
    .await;
    waf.ok(
        "DeleteWebACL",
        json!({
            "Name": &deleted.name,
            "Scope": SCOPE,
            "Id": &deleted.id,
            "LockToken": &deleted.lock_token,
        }),
    )
    .await;

    let store = state.lock();
    for (case, held) in records_of(&store, &deleted) {
        assert_eq!(
            held, 0,
            "case {case:?}: the delete must reclaim them, yet the store still holds {held}"
        );
    }
    // The control: the web ACL that is still there kept every record of its own, so the
    // delete reclaimed what belonged to the deleted one and nothing else.
    for (case, held) in records_of(&store, &kept) {
        assert!(
            held > 0,
            "case {case:?} of the web ACL that is still there: its records must survive \
             another web ACL's delete, got {held}"
        );
    }
}
