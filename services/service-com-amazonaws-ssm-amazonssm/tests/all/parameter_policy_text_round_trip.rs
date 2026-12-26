// SPDX-License-Identifier: CC0-1.0

//! The `PolicyText` every read of a parameter reports for a stored policy: the policy as
//! Parameter Store holds it.
//!
//! RULE under test, one level more general than any one document: "the JSON text of the policy"
//! (`smithy_query(query="doc",shape="ParameterInlinePolicy",member="PolicyText")`) is the POLICY
//! — the type it is of, the generation of the policy document it is written in and the
//! attributes it configures — rendered as one compact JSON object, and each attribute is
//! reported in the form the thing it states has: the time an expiration comes due is an INSTANT,
//! so it is reported as that instant and not as whichever of the admitted spellings the put was
//! written in, while a count and the unit beside it are quantities the caller stated and keep
//! the JSON type and the spelling they arrived in. What a read answers with is therefore the
//! policy and never the caller's typography: the spacing of the submitted document, the order
//! its members stood in and a sub-second part an instant does not have are no part of what was
//! configured.
//!
//! RECORDED BEHAVIOUR this is read from (corpus `simparity-wire-aws-v1`, fixture
//! `ssm-put-parameter-advanced-tier-policy-attribute-refusals` step `task#8`): an expiration
//! policy stored by an advanced-tier put is read back as one compact object carrying `Type`,
//! `Version` and `Attributes`, with the instant reported WITHOUT the zero sub-second part the
//! put stated it with — the form `PutParameter`'s own documented example of an expiration policy
//! is written in.
//!
//! The rows differ along what the rule generalises over: the SPELLING of the submitted document
//! (compact, spaced the way a JSON encoder writes it, indented over several lines), the ORDER
//! its members stand in, whether it states the policy-document generation at all, the form the
//! instant inside it is stated in (on the second, with a zero sub-second part, with one it
//! really has, at another offset), the JSON type of a count, and how many policies one document
//! carries.
//!
//! Every call goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol") — and BOTH reads that report a
//! version's policies are asserted on, so a listing and a history cannot disagree about the
//! text they report.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router};

/// Store the policies `texts` state as the `Policies` of a new ADVANCED parameter named `name`,
/// and answer the document exactly as it was submitted.
///
/// The document is assembled from the per-policy texts the row states, so each element's own
/// bytes are known to the assertions: a `Policies` value is "a JSON array" of them.
/// "Standard parameters … can't be configured to use parameter policies"
/// (`smithy_query(query="doc",shape="PutParameterRequest",member="Tier")`), so every put here is
/// an advanced one.
async fn put_with_policies(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    texts: &[&str],
) -> String {
    let document = format!("[{}]", texts.join(","));
    let (status, response) = call(
        router,
        "PutParameter",
        &json!({
            "Name": name,
            "Value": "policy-text",
            "Type": "String",
            "Tier": "Advanced",
            "Policies": &document,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutParameter with {document} must succeed, got {status} {response}"
    );
    document
}

/// The policies `DescribeParameters` reports for `name`.
async fn listed_policies(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Value> {
    let (status, response) = call(
        router,
        "DescribeParameters",
        &json!({ "ParameterFilters": [{ "Key": "Name", "Values": [name] }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeParameters must be served, got {status} {response}"
    );
    let parameters = response["Parameters"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        parameters.len(),
        1,
        "case {case:?}: the listing reports the one parameter written, got {response}"
    );
    parameters[0]["Policies"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The policies `GetParameterHistory` reports for the one version of `name`.
async fn history_policies(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<Value> {
    let (status, response) = call(router, "GetParameterHistory", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetParameterHistory must be served, got {status} {response}"
    );
    let entries = response["Parameters"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        entries.len(),
        1,
        "case {case:?}: the history reports the one version written, got {response}"
    );
    entries[0]["Policies"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `PolicyText` of each policy a read reported, in the order it reported them.
fn texts_of(policies: &[Value]) -> Vec<String> {
    policies
        .iter()
        .map(|policy| {
            policy["PolicyText"]
                .as_str()
                .unwrap_or("<unset>")
                .to_string()
        })
        .collect()
}

/// The expiration policy carried by most rows, written compactly with its instant on the second:
/// the form a read reports a stored expiration in.
const EXPIRATION: &str =
    r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}}"#;

/// RULE: every read reports each policy as the policy the store holds.
#[tokio::test]
async fn a_read_reports_each_policy_as_the_store_holds_it() {
    // (case, the name the parameter is written under, the text of each policy the put submitted,
    // the text of each policy a read reports)
    let rows: Vec<(&str, &str, Vec<&str>, Vec<&str>)> = vec![
        (
            "a policy already written the way a read reports one",
            "/PolicyText/compact",
            vec![EXPIRATION],
            vec![EXPIRATION],
        ),
        (
            "one policy spaced the way a JSON encoder writes it",
            "/PolicyText/spaced",
            vec![r#"{"Type": "Expiration", "Version": "1.0", "Attributes": {"Timestamp": "2099-12-31T00:00:00Z"}}"#],
            vec![EXPIRATION],
        ),
        (
            "an instant stated with a zero sub-second part",
            "/PolicyText/zero-millis",
            vec![r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00.000Z"}}"#],
            vec![EXPIRATION],
        ),
        (
            "an instant stated with a sub-second part it really has",
            "/PolicyText/millis",
            vec![r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00.500Z"}}"#],
            vec![r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T00:00:00.500Z"}}"#],
        ),
        (
            "an instant stated at another offset",
            "/PolicyText/offset",
            vec![r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2099-12-31T05:30:00+05:30"}}"#],
            vec![EXPIRATION],
        ),
        (
            "the members in another order, the attributes first",
            "/PolicyText/reordered",
            vec![r#"{"Attributes":{"Timestamp":"2099-12-31T00:00:00Z"},"Version":"1.0","Type":"Expiration"}"#],
            vec![EXPIRATION],
        ),
        (
            "a policy stating no generation of its own",
            "/PolicyText/no-version",
            vec![r#"{"Type":"Expiration","Attributes":{"Timestamp":"2099-12-31T00:00:00Z"}}"#],
            vec![EXPIRATION],
        ),
        (
            "a policy indented over several lines",
            "/PolicyText/indented",
            vec![
                "{\n  \"Type\": \"Expiration\",\n  \"Version\": \"1.0\",\n  \"Attributes\": {\n    \"Timestamp\": \"2099-12-31T00:00:00Z\"\n  }\n}",
            ],
            vec![EXPIRATION],
        ),
        (
            "two policies, each reported as its own policy in document order",
            "/PolicyText/two",
            vec![
                EXPIRATION,
                r#"{"Type": "ExpirationNotification", "Version": "1.0", "Attributes": {"Before": "1", "Unit": "Days"}}"#,
            ],
            vec![
                EXPIRATION,
                r#"{"Type":"ExpirationNotification","Version":"1.0","Attributes":{"Before":"1","Unit":"Days"}}"#,
            ],
        ),
        (
            "a notification whose count is a JSON number rather than text",
            "/PolicyText/number",
            vec![
                EXPIRATION,
                r#"{"Type":"ExpirationNotification","Version":"1.0","Attributes":{"Before":6,"Unit":"Hours"}}"#,
            ],
            vec![
                EXPIRATION,
                r#"{"Type":"ExpirationNotification","Version":"1.0","Attributes":{"Before":6,"Unit":"Hours"}}"#,
            ],
        ),
        (
            "a no-change notification, whose period the caller stated",
            "/PolicyText/no-change",
            vec![r#"{"Type": "NoChangeNotification", "Version": "1.0", "Attributes": {"After": "2", "Unit": "Days"}}"#],
            vec![r#"{"Type":"NoChangeNotification","Version":"1.0","Attributes":{"After":"2","Unit":"Days"}}"#],
        ),
    ];

    for (case, name, texts, reported_as) in rows {
        let router = router();
        let document = put_with_policies(&router, case, name, &texts).await;
        let wanted: Vec<String> = reported_as.iter().map(|text| (*text).to_string()).collect();

        for (reader, reported) in [
            ("DescribeParameters", listed_policies(&router, case, name).await),
            ("GetParameterHistory", history_policies(&router, case, name).await),
        ] {
            assert_eq!(
                texts_of(&reported),
                wanted,
                "case {case:?}: {reader} reports the policies the document {document} stated, \
                 got {reported:?}"
            );
            // The text a read reports IS the policy it reports beside it: the type comes from
            // that very text, so a reader cannot report one policy's text under another's type.
            for policy in &reported {
                let text = policy["PolicyText"].as_str().unwrap_or_default();
                let parsed: Value = serde_json::from_str(text).unwrap_or_else(|_| {
                    panic!("case {case:?}: {reader} reports JSON text, got {policy}")
                });
                assert_eq!(
                    policy["PolicyType"],
                    parsed["Type"],
                    "case {case:?}: {reader} reports the type the policy's own text declares, \
                     got {policy}"
                );
            }
        }
    }
}

/// RULE, for the document a LATER put replaces the set with: what a read reports is the policies
/// in force, not the ones they replaced — so what is reported follows the store rather than the
/// first write.
#[tokio::test]
async fn a_replacing_put_is_read_back_as_its_own_policies() {
    let case = "a put replacing the policy set of a parameter";
    let router = router();
    let name = "/PolicyText/replaced";
    put_with_policies(&router, case, name, &[EXPIRATION]).await;

    let replacing = r#"{"Type": "Expiration", "Version": "1.0", "Attributes": {"Timestamp": "2098-06-30T12:00:00.000Z"}}"#;
    let reported_as =
        r#"{"Type":"Expiration","Version":"1.0","Attributes":{"Timestamp":"2098-06-30T12:00:00Z"}}"#;
    let (status, response) = call(
        &router,
        "PutParameter",
        &json!({
            "Name": name,
            "Value": "policy-text-again",
            "Type": "String",
            "Tier": "Advanced",
            "Overwrite": true,
            "Policies": format!("[{replacing}]"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the replacing put must succeed, got {status} {response}"
    );

    let reported = listed_policies(&router, case, name).await;
    assert_eq!(
        texts_of(&reported),
        vec![reported_as.to_string()],
        "case {case:?}: the listing reports the document in force, got {reported:?}"
    );

    // The version the first put wrote keeps its own document: a history entry reports the
    // policies THAT version was stored with.
    let (status, history) = call(&router, "GetParameterHistory", &json!({ "Name": name })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the history must be served, got {status} {history}"
    );
    let entries = history["Parameters"].as_array().cloned().unwrap_or_default();
    let per_version: Vec<Vec<String>> = entries
        .iter()
        .map(|entry| {
            texts_of(&entry["Policies"].as_array().cloned().unwrap_or_default())
        })
        .collect();
    assert_eq!(
        per_version,
        vec![
            vec![EXPIRATION.to_string()],
            vec![reported_as.to_string()]
        ],
        "case {case:?}: each version reports the policies its own put stored, got {history}"
    );
}
