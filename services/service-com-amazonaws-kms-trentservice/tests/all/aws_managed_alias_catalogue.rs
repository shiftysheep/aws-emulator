// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the predefined Amazon Web Services alias CATALOGUE every account
//! and Region holds, driven over the wire through the shared [`super::harness`].
//!
//! The rule under test: the aliases Amazon Web Services creates are not something a call
//! makes — "the `ListAliases` response can include aliases that you created and associated
//! with your customer managed keys, and aliases that Amazon Web Services created and
//! associated with Amazon Web Services managed keys in your account … You can recognize
//! Amazon Web Services aliases because their names have the format `aws/<service-name>`"
//! (`smithy_query(query="doc",shape="ListAliases")`) — so a FRESH account's listing already
//! reports them, each naming an Amazon Web Services managed key (`KeyManager` `AWS`) that
//! resolves through every identifier form, and reporting them twice reports the same thing.
//!
//! The rows span what the rule generalises over: every service of the catalogue (including
//! entries the recorded suite never named), the page size the listing is read with, the
//! Region the endpoint serves, and whether the name was resolved before the listing or by
//! it.
//!
//! The second rule here is about those keys' NAMES: giving a key an alias, moving one onto
//! it and taking one off it each change that key's namespace, so each administers the key —
//! and the policy a key Amazon Web Services manages carries grants the account no such
//! action, so every one of them is refused `AccessDeniedException` and the catalogue is left
//! as it was, while the identical call on a key the CUSTOMER manages is served
//! ([`super::aws_managed_key_administration`] states that rule for the operations that
//! change the key itself).

use serde_json::{json, Value};
use service_com_amazonaws_kms_trentservice::state::PREDEFINED_AWS_ALIAS_SERVICES;

use super::harness::{
    alias_arn, call, create_alias, create_key, error_code, error_message, ok_in, describe_in, text,
    REGION,
};

/// The reserved prefix a predefined Amazon Web Services alias lives under.
const RESERVED_PREFIX: &str = "alias/aws/";

/// The alias name of one catalogue service.
fn catalogue_alias(service_name: &str) -> String {
    format!("{RESERVED_PREFIX}{service_name}")
}

/// Every alias `ListAliases` reports in `region`, read a page at a time with `limit` —
/// following `NextMarker` while `Truncated` says there is more, which is the paging
/// discipline the operation documents.
async fn paged_aliases(
    router: &smithy_server_runtime::MultiServiceRouter,
    region: &str,
    limit: usize,
) -> Vec<Value> {
    let mut entries: Vec<Value> = Vec::new();
    let mut marker: Option<String> = None;
    loop {
        let mut request = json!({"Limit": limit});
        if let Some(marker) = &marker {
            request["Marker"] = json!(marker);
        }
        let answer = ok_in(router, region, "ListAliases", &request).await;
        let page = answer["Aliases"].as_array().cloned().unwrap_or_default();
        assert!(
            page.len() <= limit,
            "case limit {limit}: a page must hold at most {limit} entries, got {answer}"
        );
        entries.extend(page);
        if answer["Truncated"] == json!(true) {
            marker = Some(text("paging", &answer, "NextMarker"));
            continue;
        }
        assert_eq!(
            answer["NextMarker"],
            Value::Null,
            "case limit {limit}: a last page carries no NextMarker, got {answer}"
        );
        return entries;
    }
}

/// The entry of `alias_name` in a listing, by its `AliasName`.
fn entry<'a>(listed: &'a [Value], alias_name: &str) -> Option<&'a Value> {
    listed
        .iter()
        .find(|entry| entry["AliasName"] == json!(alias_name))
}

/// A fresh account's `ListAliases` already reports the whole catalogue, each name under this
/// endpoint's own alias ARN and naming an Amazon Web Services managed key — read whole, and
/// read a page at a time.
#[tokio::test]
async fn a_fresh_account_lists_every_predefined_alias_with_its_managed_key() {
    let router = super::harness::router();

    // Rows: the page size the listing is read with. One entry per page is the strictest
    // paging the operation allows, and a page larger than the catalogue reads it whole.
    for limit in [1, 2, 100] {
        let listed = paged_aliases(&router, REGION, limit).await;
        assert_eq!(
            listed.len(),
            PREDEFINED_AWS_ALIAS_SERVICES.len(),
            "case limit {limit}: expected the catalogue and nothing else, got {listed:?}"
        );
        for service_name in PREDEFINED_AWS_ALIAS_SERVICES {
            let alias_name = catalogue_alias(service_name);
            let found = entry(&listed, &alias_name).unwrap_or_else(|| {
                panic!("case limit {limit}: ListAliases must report {alias_name}, got {listed:?}")
            });
            assert_eq!(
                found["AliasArn"],
                json!(alias_arn(REGION, &alias_name)),
                "case limit {limit}: expected this endpoint's alias ARN, got {found}"
            );
            let target = found["TargetKeyId"].as_str().unwrap_or_else(|| {
                panic!(
                    "case limit {limit}: a predefined alias names the managed key behind it, \
                     got {found}"
                )
            });
            // The key the entry names is a real key of this account: it describes, and it
            // is the key the alias itself resolves to.
            let by_key = describe_in(&router, REGION, target).await;
            assert_eq!(
                by_key["KeyManager"],
                json!("AWS"),
                "case limit {limit}: expected an Amazon Web Services managed key, got {by_key}"
            );
            assert_eq!(
                describe_in(&router, REGION, &alias_name).await,
                by_key,
                "case limit {limit}: the alias must resolve to the key it names"
            );
        }
    }

    // Reporting the catalogue twice reports the same thing: the records are reference data,
    // so a second read neither mints another key nor moves the first.
    assert_eq!(
        paged_aliases(&router, REGION, 100).await,
        paged_aliases(&router, REGION, 100).await,
        "case two reads: two reads of one unchanged account must agree"
    );
    let keys = ok_in(&router, REGION, "ListKeys", &json!({})).await;
    assert_eq!(
        keys["Keys"].as_array().map(Vec::len).unwrap_or_default(),
        PREDEFINED_AWS_ALIAS_SERVICES.len(),
        "case two reads: the account holds one managed key per catalogue name, got {keys}"
    );
}

/// A catalogue name a call resolves BEFORE the listing reports it is the same association:
/// the listing reports that very key, in the same place of the listing it would otherwise
/// hold, so resolving one does not reshuffle the page a caller is reading.
#[tokio::test]
async fn describing_a_catalogue_alias_first_gives_the_listing_the_same_key() {
    let router = super::harness::router();
    let first = catalogue_alias(PREDEFINED_AWS_ALIAS_SERVICES[0]);
    let metadata = describe_in(&router, REGION, &first).await;
    let key_id = text("first", &metadata, "KeyId");
    assert_eq!(
        metadata["KeyManager"],
        json!("AWS"),
        "case first: the key behind a predefined alias is managed by Amazon Web Services, \
         got {metadata}"
    );

    let listed = paged_aliases(&router, REGION, 100).await;
    let names: Vec<Value> = listed
        .iter()
        .map(|entry| entry["AliasName"].clone())
        .collect();
    let expected: Vec<Value> = PREDEFINED_AWS_ALIAS_SERVICES
        .iter()
        .map(|service_name| json!(catalogue_alias(service_name)))
        .collect();
    assert_eq!(
        names, expected,
        "case first: the listing reports the catalogue in its own order, got {listed:?}"
    );
    let found = entry(&listed, &first)
        .unwrap_or_else(|| panic!("case first: {first} must be listed, got {listed:?}"));
    assert_eq!(
        found["TargetKeyId"],
        json!(key_id),
        "case first: the alias must still name the key it resolved to, got {found}"
    );
}

/// The catalogue is this endpoint's own: each Region reports it, and an alias a caller
/// creates is listed beside it — and a listing narrowed to one key reports only that key's
/// aliases, so an alias with no target key is not among them.
#[tokio::test]
async fn the_catalogue_is_regional_and_a_key_filter_reports_only_that_keys_aliases() {
    let router = super::harness::router();

    for region in ["us-east-1", "eu-west-1", "ap-south-1"] {
        let listed = paged_aliases(&router, region, 100).await;
        for service_name in PREDEFINED_AWS_ALIAS_SERVICES {
            let alias_name = catalogue_alias(service_name);
            let found = entry(&listed, &alias_name).unwrap_or_else(|| {
                panic!("case {region}: every Region reports {alias_name}, got {listed:?}")
            });
            assert_eq!(
                found["AliasArn"],
                json!(alias_arn(region, &alias_name)),
                "case {region}: the ARN names this endpoint's Region, got {found}"
            );
            // Key material does not cross Regions, so each endpoint holds its own key for
            // the name.
            let elsewhere = paged_aliases(&router, "us-east-1", 100).await;
            if region != "us-east-1" {
                assert_ne!(
                    found["TargetKeyId"],
                    entry(&elsewhere, &alias_name)
                        .map(|entry| entry["TargetKeyId"].clone())
                        .unwrap_or(Value::Null),
                    "case {region}: expected this Region's own key for {alias_name}"
                );
            }
        }
    }

    // An alias of the caller's own, beside the catalogue.
    let metadata = create_key(&router, &json!({"Description": "filtered"})).await;
    let key_id = text("setup", &metadata, "KeyId");
    create_alias(&router, "setup", "alias/catalogue-neighbour", &key_id).await;
    let listed = paged_aliases(&router, REGION, 100).await;
    assert_eq!(
        listed.len(),
        PREDEFINED_AWS_ALIAS_SERVICES.len() + 1,
        "case one created alias: expected the catalogue and the created alias, got {listed:?}"
    );

    let filtered = ok_in(&router, REGION, "ListAliases", &json!({"KeyId": &key_id})).await;
    let entries = filtered["Aliases"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case the key filter: expected only that key's alias, got {filtered}"
    );
    assert_eq!(
        entries[0]["AliasName"],
        json!("alias/catalogue-neighbour"),
        "case the key filter: expected the created alias, got {filtered}"
    );
}

/// The names of a key Amazon Web Services manages are not the account's to change: giving
/// that key another alias, moving one onto it and taking its own alias away are each
/// administration of it, so each is refused for want of permission and the catalogue is
/// left exactly as it was — while the identical call on a key the CUSTOMER manages is
/// served.
#[tokio::test]
async fn the_account_may_not_administer_the_aliases_of_a_managed_key() {
    let router = super::harness::router();
    let caller = service_com_amazonaws_kms_trentservice::state::caller_identity_arn();
    let managed_alias = catalogue_alias(PREDEFINED_AWS_ALIAS_SERVICES[0]);
    let managed = describe_in(&router, REGION, &managed_alias).await;
    let managed_arn = text("setup", &managed, "Arn");
    let customer = create_key(&router, &json!({"Description": "customer managed"})).await;
    let customer_id = text("setup", &customer, "KeyId");
    create_alias(&router, "setup", "alias/movable", &customer_id).await;

    // Rows: the operation, the request aimed at the key Amazon Web Services manages, and
    // the same request aimed at the customer managed key. The `CreateAlias` rows span both
    // a name of the caller's own and one in the reserved namespace, since what is refused
    // is the KEY rather than the name — the reserved namespace's own refusal is about "a
    // customer managed CMK" (`super::aliases`).
    let rows: Vec<(&str, Value, Value)> = vec![
        (
            "CreateAlias",
            json!({"AliasName": "alias/given-to-the-managed-key", "TargetKeyId": &managed_arn}),
            json!({"AliasName": "alias/given-to-the-customer-key", "TargetKeyId": &customer_id}),
        ),
        (
            "CreateAlias",
            json!({"AliasName": format!("{RESERVED_PREFIX}taken-by-the-account"),
                   "TargetKeyId": &managed_arn}),
            // The control for a reserved name is the row above: a reserved name on a
            // customer managed key is refused for the NAME, which is a rule of its own.
            Value::Null,
        ),
        (
            "UpdateAlias",
            json!({"AliasName": "alias/movable", "TargetKeyId": &managed_arn}),
            json!({"AliasName": "alias/movable", "TargetKeyId": &customer_id}),
        ),
        (
            "DeleteAlias",
            json!({"AliasName": &managed_alias}),
            json!({"AliasName": "alias/movable"}),
        ),
    ];

    for (operation, refused_request, served_request) in rows {
        let before = paged_aliases(&router, REGION, 100).await;
        let case = format!("{operation} {refused_request}");
        let (status, payload) = call(&router, REGION, operation, &refused_request).await;
        assert_eq!(
            status, 400,
            "case {case}: expected HTTP 400, got {status} with {payload}"
        );
        assert_eq!(
            error_code(&payload),
            "AccessDeniedException",
            "case {case}: the key's own policy grants the account no such action, got {payload}"
        );
        assert_eq!(
            error_message(&payload),
            format!(
                "User: {caller} is not authorized to perform: kms:{operation} on resource: \
                 {managed_arn} because no resource-based policy allows the kms:{operation} action"
            ),
            "case {case}: expected AWS's denial sentence, got {payload}"
        );
        assert_eq!(
            paged_aliases(&router, REGION, 100).await,
            before,
            "case {case}: a refused call must leave every alias as it was"
        );

        if served_request.is_null() {
            continue;
        }
        let case = format!("{operation} {served_request}");
        let (status, payload) = call(&router, REGION, operation, &served_request).await;
        assert_eq!(
            status, 200,
            "case {case}: the identical call on a customer managed key must be served, got \
             {status} with {payload}"
        );
    }
}
