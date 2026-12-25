// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal lists an enumerated type's admissible values in.
//!
//! The rule these cases span: when a request carries a value outside a modelled enumerated
//! type, the refusal names the values that type admits —
//! `Member must satisfy enum value set: [ … ]` — and lists them in the order this front door's
//! own table of those values is walked: by ascending bucket, the bucket being the low bits of
//! the value's string hash, with two values that share a bucket read from the head each was
//! pushed onto. That order is computed from the declared values themselves, so it belongs to
//! the enumerated TYPE and not to a member, an operation, a binding or a depth — every member
//! of every operation targeting one type is listed alike — and it is neither the model's
//! declaration order nor the lexicographic one. Nothing is added to or dropped from the set:
//! only its order moves.
//!
//! The rows below therefore vary what the rule generalises over — which operation and member
//! carries the value, which enumerated type it targets, how many values that type declares,
//! whether two of them share a bucket, whether the stated order differs from the declared one
//! at all, and whether the value sits at a top-level member or inside a list — rather than
//! replaying one recorded request. A value carried as an ELEMENT of a list is refused at the
//! LIST, with the element shape's whole constraint set nested inside
//! `Member must satisfy constraint: [ … ]` and the collection quoted
//! (`crate::element_constraint_clauses`), so a row's expected clause states where this service
//! states that violation — the SET inside it is still the type's, listed alike at every depth.
//! Every case goes over the wire this service speaks (awsJson1_1, `POST /` with
//! `X-Amz-Target: Route53Resolver.<OperationName>`) through the router the emulator mounts, so
//! what is asserted is the HTTP behaviour.

use serde_json::{json, Value};
use service_com_amazonaws_route53resolver_route53resolver::ops::types::{
    ACTION_VALUES, BLOCK_RESPONSE_VALUES, FIREWALL_DOMAIN_UPDATE_OPERATION_VALUES,
    FIREWALL_FAIL_OPEN_STATUS_VALUES, FIREWALL_RULE_GROUP_ASSOCIATION_STATUS_VALUES,
    PROTOCOL_VALUES, RESOLVER_ENDPOINT_DIRECTION_VALUES, RULE_TYPE_OPTION_VALUES,
    SORT_ORDER_VALUES,
};

use super::harness::{call, emulator, error_type, string_member};

/// One case of the table below: what it is called, the operation and request that carries the
/// value, the member path the clause names, the value the clause quotes, the enumerated type's
/// declared value set, the order a refusal lists that set in, and whether the clause is stated
/// at a COLLECTION member — which nests the set inside the element shape's own constraint set.
type Row<'case> = (
    &'case str,
    &'case str,
    Value,
    &'case str,
    &'case str,
    &'case [&'case str],
    &'case [&'case str],
    bool,
);

/// The `Message` a refusal of this service carries, whichever casing the envelope spells the
/// member in.
fn message(body: &Value) -> String {
    string_member(body, "Message") + &string_member(body, "message")
}

/// One `CreateFirewallRule` request with every other member inside its own constraints, so the
/// member `set` names is the only thing that can be refused.
fn create_firewall_rule(set: &str, value: &str) -> Value {
    let mut body = json!({
        "CreatorRequestId": "enum-order-request",
        "FirewallRuleGroupId": "rslvr-frg-enum-order",
        "FirewallDomainListId": "rslvr-fdl-enum-order",
        "Priority": 100,
        "Action": "BLOCK",
        "Name": "enum-order-rule",
    });
    body[set] = json!(value);
    body
}

/// One `CreateResolverEndpoint` request with every other member inside its own constraints —
/// two IP addresses, which is the smallest the list admits — so only what `with` sets can be
/// refused.
fn create_resolver_endpoint(with: Value) -> Value {
    let mut body = json!({
        "CreatorRequestId": "enum-order-endpoint",
        "SecurityGroupIds": ["sg-enum-order"],
        "Direction": "OUTBOUND",
        "IpAddresses": [
            { "SubnetId": "subnet-enum-order-a" },
            { "SubnetId": "subnet-enum-order-b" },
        ],
    });
    for (member, value) in with.as_object().expect("an object of members to set") {
        body[member] = value.clone();
    }
    body
}

/// RULE: a value outside a modelled enumerated type is refused HTTP 400 `ValidationException`
/// with the one clause for that violation, listing the type's admissible values in the order
/// this front door's table of them is walked.
///
/// The rows span every enumerated type this API filters, writes or reads a value of over the
/// wire: a two-value type both of whose values share a bucket (so the stated order is the
/// declared one reversed), three-value and four-value types whose stated order is neither the
/// declared one nor the lexicographic one, a four-value type two of whose values collide (the
/// case that pins which end of a bucket's chain is read first), a type whose stated order
/// happens to BE the declared one, and a value carried as an ELEMENT of a list rather than at
/// a top-level member — the same type stated alike whatever the binding.
#[tokio::test]
async fn a_refusal_lists_a_value_set_in_the_order_this_front_door_states_it() {
    let router = emulator();

    // (case, operation, request, member path, the value the clause quotes, the type's declared
    // value set, the order a refusal lists it in, whether the clause is stated at a collection)
    let rows: Vec<Row<'_>> = vec![
        (
            // `smithy_query(query="shape",shape="SortOrder")` declares ASCENDING, DESCENDING;
            // both sit in one bucket, so the chain is read back to front.
            "a query-logging page's sort order",
            "ListResolverQueryLogConfigs",
            json!({ "SortBy": "Name", "SortOrder": "SIDEWAYS" }),
            "sortOrder",
            "SIDEWAYS",
            SORT_ORDER_VALUES,
            &["DESCENDING", "ASCENDING"],
            false,
        ),
        (
            // The same type carried by another operation, listed alike.
            "a query-logging association page's sort order",
            "ListResolverQueryLogConfigAssociations",
            json!({ "SortBy": "Name", "SortOrder": "DESC" }),
            "sortOrder",
            "DESC",
            SORT_ORDER_VALUES,
            &["DESCENDING", "ASCENDING"],
            false,
        ),
        (
            // `smithy_query(query="shape",shape="BlockResponse")` declares NODATA, NXDOMAIN,
            // OVERRIDE — the stated order is not the declared one.
            "a firewall rule's block response",
            "CreateFirewallRule",
            create_firewall_rule("BlockResponse", "REFUSED"),
            "blockResponse",
            "REFUSED",
            BLOCK_RESPONSE_VALUES,
            &["NODATA", "OVERRIDE", "NXDOMAIN"],
            false,
        ),
        (
            "an updated firewall rule's block response",
            "UpdateFirewallRule",
            json!({
                "FirewallRuleGroupId": "rslvr-frg-enum-order",
                "FirewallDomainListId": "rslvr-fdl-enum-order",
                "BlockResponse": "REFUSED",
            }),
            "blockResponse",
            "REFUSED",
            BLOCK_RESPONSE_VALUES,
            &["NODATA", "OVERRIDE", "NXDOMAIN"],
            false,
        ),
        (
            // `smithy_query(query="shape",shape="Action")` declares ALLOW, BLOCK, ALERT — a
            // type whose buckets ascend in the declared order, so the listing is unchanged.
            "a firewall rule's action",
            "CreateFirewallRule",
            create_firewall_rule("Action", "REFUSE"),
            "action",
            "REFUSE",
            ACTION_VALUES,
            &["ALLOW", "BLOCK", "ALERT"],
            false,
        ),
        (
            // `smithy_query(query="shape",shape="FirewallRuleGroupAssociationStatus")`
            // declares COMPLETE, DELETING, UPDATING — the stated order is neither that nor
            // the lexicographic one.
            "a firewall association page's status filter",
            "ListFirewallRuleGroupAssociations",
            json!({ "FirewallRuleGroupId": "rslvr-frg-enum-order", "Status": "CREATING" }),
            "status",
            "CREATING",
            FIREWALL_RULE_GROUP_ASSOCIATION_STATUS_VALUES,
            &["UPDATING", "DELETING", "COMPLETE"],
            false,
        ),
        (
            // `smithy_query(query="shape",shape="FirewallFailOpenStatus")` declares ENABLED,
            // DISABLED, USE_LOCAL_RESOURCE_SETTING.
            "a VPC's firewall fail-open setting",
            "UpdateFirewallConfig",
            json!({ "ResourceId": "vpc-enum-order", "FirewallFailOpen": "OPEN" }),
            "firewallFailOpen",
            "OPEN",
            FIREWALL_FAIL_OPEN_STATUS_VALUES,
            &["ENABLED", "USE_LOCAL_RESOURCE_SETTING", "DISABLED"],
            false,
        ),
        (
            // `smithy_query(query="shape",shape="FirewallDomainUpdateOperation")` declares
            // ADD, REMOVE, REPLACE, DENY.
            "a domain list's update operation",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": "rslvr-fdl-enum-order",
                "Operation": "APPEND",
                "Domains": ["example.com"],
            }),
            "operation",
            "APPEND",
            FIREWALL_DOMAIN_UPDATE_OPERATION_VALUES,
            &["ADD", "REMOVE", "DENY", "REPLACE"],
            false,
        ),
        (
            // `smithy_query(query="shape",shape="RuleTypeOption")` declares FORWARD, SYSTEM,
            // RECURSIVE, DELEGATE — DELEGATE and FORWARD share a bucket, and the
            // later-declared of the two is listed first.
            "a resolver rule's type",
            "CreateResolverRule",
            json!({ "CreatorRequestId": "enum-order-rule", "RuleType": "DELEGATION" }),
            "ruleType",
            "DELEGATION",
            RULE_TYPE_OPTION_VALUES,
            &["DELEGATE", "FORWARD", "SYSTEM", "RECURSIVE"],
            false,
        ),
        (
            // `smithy_query(query="shape",shape="ResolverEndpointDirection")` declares
            // INBOUND, OUTBOUND, INBOUND_DELEGATION.
            "a resolver endpoint's direction",
            "CreateResolverEndpoint",
            create_resolver_endpoint(json!({ "Direction": "SIDEWAYS" })),
            "direction",
            "SIDEWAYS",
            RESOLVER_ENDPOINT_DIRECTION_VALUES,
            &["INBOUND_DELEGATION", "OUTBOUND", "INBOUND"],
            false,
        ),
        (
            // `smithy_query(query="shape",shape="Protocol")` declares DoH, Do53, DoH-FIPS —
            // carried as an ELEMENT of a list, so the clause is stated at the LIST, quoting the
            // collection the request carried, and the set is still the type's.
            "a resolver endpoint's protocol, inside its list",
            "CreateResolverEndpoint",
            create_resolver_endpoint(json!({ "Protocols": ["HTTP3"] })),
            "protocols",
            "[HTTP3]",
            PROTOCOL_VALUES,
            &["Do53", "DoH-FIPS", "DoH"],
            true,
        ),
    ];

    for (case, operation, request, path, value, declared, stated, at_a_collection) in rows {
        let (status, parsed) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside the enumerated type must be refused, got {status}: \
             {parsed}"
        );
        assert!(
            error_type(&parsed).contains("ValidationException"),
            "case {case:?}: the refusal must name ValidationException, got {parsed}"
        );
        let said = message(&parsed);
        let set = format!("Member must satisfy enum value set: [{}]", stated.join(", "));
        let requirement = if at_a_collection {
            format!("Member must satisfy constraint: [{set}]")
        } else {
            set
        };
        let expected = format!(
            "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
             constraint: {requirement}"
        );
        assert_eq!(
            said, expected,
            "case {case:?}: expected the clause {expected:?}, got {said:?}"
        );

        // The listing is the declared set RE-ORDERED: every value the model declares for the
        // type is listed exactly once, and no other value is. Both halves are sorted, so the
        // comparison is of SETS whatever order either side is written in.
        let mut sorted = listed(&said)
            .unwrap_or_else(|| panic!("case {case:?}: the message states no value set: {said:?}"));
        sorted.sort_unstable();
        let mut sorted_declared: Vec<String> =
            declared.iter().map(|value| (*value).to_string()).collect();
        sorted_declared.sort_unstable();
        assert_eq!(
            sorted, sorted_declared,
            "case {case:?}: the listed set must be the declared one re-ordered, got {said:?}"
        );
    }
}

/// RULE: a value the enumerated type ADMITS is not refused for its own value set — the clause
/// above is about the value and not about the member carrying one.
///
/// One row per type whose admitted value the rows above rejected a neighbour of, taking a
/// value the issue's recordings did not cite wherever the type declares more than one.
#[tokio::test]
async fn a_value_the_type_admits_is_not_refused_for_its_value_set() {
    let router = emulator();

    // (case, operation, request)
    for (case, operation, request) in [
        (
            "the sort order the set lists last",
            "ListResolverQueryLogConfigs",
            json!({ "SortBy": "Name", "SortOrder": "ASCENDING" }),
        ),
        (
            "the block response the set lists in the middle",
            "CreateFirewallRule",
            create_firewall_rule("BlockResponse", "OVERRIDE"),
        ),
        (
            "the association status the set lists first",
            "ListFirewallRuleGroupAssociations",
            json!({ "FirewallRuleGroupId": "rslvr-frg-enum-order", "Status": "UPDATING" }),
        ),
        (
            "the fail-open setting the set lists in the middle",
            "UpdateFirewallConfig",
            json!({ "ResourceId": "vpc-enum-order", "FirewallFailOpen": "USE_LOCAL_RESOURCE_SETTING" }),
        ),
        (
            "the domain operation the set lists third",
            "UpdateFirewallDomains",
            json!({
                "FirewallDomainListId": "rslvr-fdl-enum-order",
                "Operation": "DENY",
                "Domains": ["example.com"],
            }),
        ),
        (
            "the protocol the set lists second, inside its list",
            "CreateResolverEndpoint",
            create_resolver_endpoint(json!({ "Protocols": ["DoH-FIPS"] })),
        ),
    ] {
        let (status, parsed) = call(&router, operation, request).await;
        let said = message(&parsed);
        assert!(
            !said.contains("enum value set"),
            "case {case:?}: a value the type admits must pass the value set, got {said:?}"
        );
        // A value the set refused would be stated as a boundary constraint clause, so this row
        // sees no such clause at all — a call that failed a rule of the SERVICE instead (a
        // resource this suite never created, a member another member requires) is the only
        // failure it may see.
        assert!(
            !said.contains("failed to satisfy constraint"),
            "case {case:?}: a value the type admits must not be refused by the constraint walk, \
             got {status}: {parsed}"
        );
    }
}

/// RULE: the ORDER is the only thing this front door restates — a value outside a `@length`
/// bound, a `@range` or a `@pattern` is refused in the framework's own clause, with no value
/// set named at all.
///
/// The rows span the other constraint classes this model declares on an input member, so the
/// restating cannot leak into a clause it does not own.
#[tokio::test]
async fn another_constraint_class_states_no_value_set() {
    let router = emulator();

    // (case, operation, request, the requirement the clause states)
    for (case, operation, request, requirement) in [
        (
            "a page size above its maximum",
            "ListResolverQueryLogConfigs",
            json!({ "MaxResults": 101 }),
            "Member must have value less than or equal to 100",
        ),
        (
            "a page size below its minimum",
            "ListFirewallRuleGroupAssociations",
            json!({ "MaxResults": 0 }),
            "Member must have value greater than or equal to 1",
        ),
        (
            "a rule-group id past its length maximum",
            "UpdateFirewallConfig",
            json!({ "ResourceId": "v".repeat(65), "FirewallFailOpen": "ENABLED" }),
            "Member must have length less than or equal to 64",
        ),
        (
            "an absent required member",
            "UpdateFirewallConfig",
            json!({ "FirewallFailOpen": "ENABLED" }),
            "Member must not be null",
        ),
    ] {
        let (status, parsed) = call(&router, operation, request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: the value must be refused, got {status}: {parsed}"
        );
        let said = message(&parsed);
        assert!(
            said.contains(requirement) && !said.contains("enum value set"),
            "case {case:?}: expected the clause to state {requirement:?} and no value set, got \
             {said:?}"
        );
    }
}

/// RULE: every enumerated type this service's model declares is listed by the SAME derivation,
/// so a type no row above drives is listed in the order its own buckets ascend too.
///
/// The one type the model declares a single value for is the edge of that derivation: a set of
/// one is stated as that value, whatever the order.
#[tokio::test]
async fn a_single_valued_type_is_stated_as_its_one_value() {
    let router = emulator();

    // `smithy_query(query="shape",shape="FirewallDomainImportOperation")` declares REPLACE
    // alone.
    let (status, parsed) = call(
        &router,
        "ImportFirewallDomains",
        json!({
            "FirewallDomainListId": "rslvr-fdl-enum-order",
            "Operation": "APPEND",
            "DomainFileUrl": "s3://enum-order/domains.txt",
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"an import operation outside its one admitted value\": the value must be refused, \
         got {status}: {parsed}"
    );
    let said = message(&parsed);
    assert_eq!(
        said,
        "1 validation error detected: Value 'APPEND' at 'operation' failed to satisfy constraint: \
         Member must satisfy enum value set: [REPLACE]",
        "case \"an import operation outside its one admitted value\": expected the one-value set, \
         got {said:?}"
    );
}

/// The values the `Member must satisfy enum value set: [ … ]` clause of `said` lists, in the
/// order it lists them, or `None` for a message stating no value set.
fn listed(said: &str) -> Option<Vec<String>> {
    let (_, set) = said.split_once("enum value set: [")?;
    let (set, _) = set.split_once(']')?;
    Some(set.split(", ").map(str::to_string).collect())
}
