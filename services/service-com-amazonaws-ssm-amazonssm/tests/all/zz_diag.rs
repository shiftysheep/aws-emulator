// SPDX-License-Identifier: CC0-1.0

//! The `Policies` a read reports for a parameter that carries NONE: the empty list it has.
//!
//! RULE under test: every parameter has "a list of policies associated with a parameter"
//! (`smithy_query(query="doc",shape="ParameterMetadata",member="Policies")`) whether or not
//! anything was attached to it, so a read reports the empty list rather than dropping the
//! member — a client enumerating a version's policies does not have to tell "none attached"
//! from "not reported". A document asks for a parameter to carry no policy in either of the two
//! ways `PutParameter` states ("all existing policies are preserved until you send new policies
//! or an empty policy", `PutParameterRequest$Policies`): an empty array, and an array of empty
//! policy objects — an empty object states no policy, so it is not reported as a policy with no
//! type.
//!
//! The companion rule, what a read reports for a policy that IS attached, is
//! `parameter_policy_text_round_trip.rs`; both are projections of the one reading of a stored
//! policy document, so they are asserted against the same two readers.
//!
//! Every call goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol").
//!
//! The rows differ along what the rule generalises over: whether the put carried the member at
//! all, which of the two ways of asking for no policy it used, how many empty objects the
//! document carries, and the tier the parameter is written in — "standard parameters … can't be
//! configured to use parameter policies"
//! (`smithy_query(query="doc",shape="PutParameterRequest",member="Tier")`), so a document is
//! only ever sent with an advanced one.

use serde_json::{json, Value};

use crate::parameter_store::{call, router};

/// RULE: a parameter carrying no policy reports the empty list, through both readers.
#[tokio::test]
async fn a_parameter_carrying_no_policy_reports_an_empty_list() {
    // (case, the name the parameter is written under, the `Policies` the put carries, the tier it
    // is written in)
    let rows: Vec<(&str, &str, Option<&str>, &str)> = vec![
        (
            "a standard parameter written with no Policies member at all",
            "/NoPolicies/standard",
            None,
            "Standard",
        ),
        (
            "an advanced parameter written with no Policies member at all",
            "/NoPolicies/advanced",
            None,
            "Advanced",
        ),
        (
            "a document asking for none as the empty array",
            "/NoPolicies/empty-array",
            Some("[]"),
            "Advanced",
        ),
        (
            "a document asking for none as one empty policy object",
            "/NoPolicies/empty-object",
            Some("[{}]"),
            "Advanced",
        ),
        (
            "a document carrying nothing but empty policy objects",
            "/NoPolicies/empty-objects",
            Some("[{},{}]"),
            "Advanced",
        ),
    ];

    for (case, name, policies, tier) in rows {
        let router = router();
        let mut request = json!({
            "Name": name,
            "Value": "no-policies",
            "Type": "String",
            "Tier": tier,
        });
        if let Some(policies) = policies {
            request["Policies"] = Value::String(policies.to_string());
        }
        let (status, response) = call(&router, "PutParameter", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the put must succeed, got {status} {response}"
        );

        let (status, listed) = call(
            &router,
            "DescribeParameters",
            &json!({ "ParameterFilters": [{ "Key": "Name", "Values": [name] }] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeParameters must be served, got {status} {listed}"
        );
        let parameters = listed["Parameters"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            parameters.len(),
            1,
            "case {case:?}: the listing reports the one parameter written, got {listed}"
        );
        assert_eq!(
            parameters[0]["Policies"],
            json!([]),
            "case {case:?}: DescribeParameters reports the empty list the parameter has, got {}",
            parameters[0]
        );

        let (status, history) =
            call(&router, "GetParameterHistory", &json!({ "Name": name })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetParameterHistory must be served, got {status} {history}"
        );
        let versions = history["Parameters"].as_array().cloned().unwrap_or_default();
        assert_eq!(
            versions.len(),
            1,
            "case {case:?}: the history reports the one version written, got {history}"
        );
        assert_eq!(
            versions[0]["Policies"],
            json!([]),
            "case {case:?}: GetParameterHistory reports the empty list too, got {}",
            versions[0]
        );
    }
}
