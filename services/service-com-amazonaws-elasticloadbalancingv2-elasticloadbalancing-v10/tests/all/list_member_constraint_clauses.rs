// SPDX-License-Identifier: CC0-1.0

//! WHERE a constraint broken by one of a LIST's elements is reported, and what that clause
//! quotes — over the wire, through the router.
//!
//! The rule: a request refused before any handler runs earns one clause per violation, and a
//! constraint broken by a list's ELEMENTS is one clause stated at the LIST MEMBER — the whole
//! list as the quoted value (`[<element>, …]`), the member named with neither a position nor
//! the collection step, and the element shape's WHOLE declared constraint set nested inside
//! `Member must satisfy constraint: [ … ]`. So however many of a list's elements broke
//! however many of the element shape's constraints, one offending list is ONE validation
//! error about one member, and the clause advertises every requirement an element has to
//! satisfy rather than only the one that happened to fail. Nothing else moves: the 400, the
//! `ValidationError` code, the envelope and the clause of a member that is not a list element
//! stay the boundary validator's.
//!
//! The rows differ along what the rule generalises over: the operation and the list member
//! (three of them), the CLASS of constraint the element shape declares (an enumerated value
//! set, a `@length` maximum, a `@length` minimum and a `@pattern`), how many of the list's
//! elements break one (the first, the second, all of them), how many elements the list
//! carries, and whether the request also breaks a constraint on a member that is NOT a list
//! element.

use crate::listener_rules::create_load_balancer;
use crate::provisioning_loop::{action, call, emulator, p};
use crate::target_group_attributes_and_modification::unescaped;
use smithy_server_runtime::MultiServiceRouter;

/// The awsQuery error code every refusal below carries.
const VALIDATION_ERROR: &str = "ValidationError";

/// The constraint set `TagKey` declares, in the order a clause states it: the `@length`
/// maximum, then its minimum, then the `@pattern`
/// (`smithy_query(query="shape",shape="TagKeys")` — the list's member targets `TagKey`, which
/// carries `@length` min 1 max 128 and that expression).
const TAG_KEY_SET: &str = "Member must have length less than or equal to 128, \
                           Member must have length greater than or equal to 1, \
                           Member must satisfy regular expression pattern: \
                           ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$";

/// The constraint set `RemoveIpamPools`' element shape declares: the one value
/// `RemoveIpamPoolEnum` admits (`smithy_query(query="shape",shape="RemoveIpamPoolEnum")`).
const REMOVE_IPAM_POOL_SET: &str = "Member must satisfy enum value set: [ipv4]";

/// The constraint set `DescribeTargetHealthInput$Include`'s element shape declares, in the
/// order the model declares those values
/// (`smithy_query(query="shape",shape="DescribeTargetHealthInputIncludeEnum")`): this service
/// publishes no other order for them.
const INCLUDE_OPTION_SET: &str = "Member must satisfy enum value set: [AnomalyDetection, All]";

/// The clause a constraint broken by the elements of `member` earns: the whole list as the
/// value, the member named with no position, and the element shape's set nested inside the
/// wrapper every such clause carries.
fn element_clause(member: &str, submitted: &[&str], set: &str) -> String {
    format!(
        "Value '[{}]' at '{member}' failed to satisfy constraint: Member must satisfy \
         constraint: [{set}]",
        submitted.join(", ")
    )
}

/// The whole message a refusal naming ONE violation states.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// `count` copies of `unit` — a value of a stated length made of one character the member's
/// own `@pattern` admits, so the only requirement it breaks is a length bound.
fn repeated(unit: char, count: usize) -> String {
    std::iter::repeat_n(unit, count).collect()
}

/// Send `form` and assert it is refused `400 ValidationError` with exactly `want`.
async fn refused_with(
    router: &MultiServiceRouter,
    case: &str,
    form: &[(String, String)],
    want: &str,
) {
    let reply = call(router, form).await;
    let stated = reply.text("Message").map(|text| unescaped(&text));
    assert_eq!(
        (reply.status, reply.error_code(), stated),
        (400, VALIDATION_ERROR.to_string(), Some(want.to_string())),
        "case {case:?}: expected 400 {VALIDATION_ERROR} with {want:?}, got {} body {}",
        reply.status,
        reply.body
    );
}

/// One row of the grouped-clause table: the case, the operation, the form fields beside
/// `Action`/`Version` and the resource ARN, the list member the clause must be stated at, the
/// elements it must quote, and the element shape's set.
struct Row {
    case: &'static str,
    operation: &'static str,
    fields: Vec<(String, String)>,
    member: &'static str,
    submitted: Vec<String>,
    set: &'static str,
}

#[tokio::test]
async fn a_constraint_a_lists_elements_broke_is_one_clause_at_the_list_member() {
    let (router, _engine) = emulator();
    let load_balancer = create_load_balancer(&router, "list-element-clause-lb").await;
    let target_group = crate::provisioning_loop::create_http_target_group(
        &router,
        "list-element-clause-tg",
    )
    .await;

    // A key one character past the member's maximum, and one far past it: the bound is what
    // the row is about, so every other requirement of the element shape is satisfied.
    let over_long = repeated('q', 129);
    let far_over_long = repeated('r', 600);
    // A key outside the member's character class, and one under its length floor.
    let outside_the_class = "edge*key".to_string();
    let empty_key = String::new();

    let rows: Vec<Row> = vec![
        Row {
            case: "the one pool value outside the enumerated set",
            operation: "ModifyIpPools",
            fields: vec![
                p("LoadBalancerArn", &load_balancer),
                p("RemoveIpamPools.member.1", "ipv6"),
            ],
            member: "removeIpamPools",
            submitted: vec!["ipv6".to_string()],
            set: REMOVE_IPAM_POOL_SET,
        },
        Row {
            case: "the SECOND pool value outside the set, the first inside it",
            operation: "ModifyIpPools",
            fields: vec![
                p("LoadBalancerArn", &load_balancer),
                p("RemoveIpamPools.member.1", "ipv4"),
                p("RemoveIpamPools.member.2", "IPV4"),
            ],
            member: "removeIpamPools",
            submitted: vec!["ipv4".to_string(), "IPV4".to_string()],
            set: REMOVE_IPAM_POOL_SET,
        },
        Row {
            case: "two pool values outside the set",
            operation: "ModifyIpPools",
            fields: vec![
                p("LoadBalancerArn", &load_balancer),
                p("RemoveIpamPools.member.1", "ipv6"),
                p("RemoveIpamPools.member.2", "dualstack"),
            ],
            member: "removeIpamPools",
            submitted: vec!["ipv6".to_string(), "dualstack".to_string()],
            set: REMOVE_IPAM_POOL_SET,
        },
        Row {
            case: "a tag key one character past the element's length maximum",
            operation: "RemoveTags",
            fields: vec![
                p("ResourceArns.member.1", &load_balancer),
                p("TagKeys.member.1", &over_long),
            ],
            member: "tagKeys",
            submitted: vec![over_long.clone()],
            set: TAG_KEY_SET,
        },
        Row {
            case: "a tag key far past that maximum, beside one inside it",
            operation: "RemoveTags",
            fields: vec![
                p("ResourceArns.member.1", &load_balancer),
                p("TagKeys.member.1", "kept"),
                p("TagKeys.member.2", &far_over_long),
            ],
            member: "tagKeys",
            submitted: vec!["kept".to_string(), far_over_long.clone()],
            set: TAG_KEY_SET,
        },
        Row {
            case: "a tag key outside the element's character class",
            operation: "RemoveTags",
            fields: vec![
                p("ResourceArns.member.1", &load_balancer),
                p("TagKeys.member.1", &outside_the_class),
            ],
            member: "tagKeys",
            submitted: vec![outside_the_class.clone()],
            set: TAG_KEY_SET,
        },
        Row {
            case: "a tag key under the element's length floor",
            operation: "RemoveTags",
            fields: vec![
                p("ResourceArns.member.1", &load_balancer),
                p("TagKeys.member.1", &empty_key),
            ],
            member: "tagKeys",
            submitted: vec![empty_key.clone()],
            set: TAG_KEY_SET,
        },
        Row {
            case: "two tag keys breaking two different requirements of the element",
            operation: "RemoveTags",
            fields: vec![
                p("ResourceArns.member.1", &load_balancer),
                p("TagKeys.member.1", &over_long),
                p("TagKeys.member.2", &outside_the_class),
            ],
            member: "tagKeys",
            submitted: vec![over_long.clone(), outside_the_class.clone()],
            set: TAG_KEY_SET,
        },
        Row {
            case: "an include option outside the enumerated set",
            operation: "DescribeTargetHealth",
            fields: vec![
                p("TargetGroupArn", &target_group),
                p("Include.member.1", "anomalydetection"),
            ],
            member: "include",
            submitted: vec!["anomalydetection".to_string()],
            set: INCLUDE_OPTION_SET,
        },
        Row {
            case: "an include option outside the set beside one inside it",
            operation: "DescribeTargetHealth",
            fields: vec![
                p("TargetGroupArn", &target_group),
                p("Include.member.1", "All"),
                p("Include.member.2", "none"),
            ],
            member: "include",
            submitted: vec!["All".to_string(), "none".to_string()],
            set: INCLUDE_OPTION_SET,
        },
    ];

    for row in rows {
        let mut form = action(row.operation);
        form.extend(row.fields);
        let quoted: Vec<&str> = row.submitted.iter().map(String::as_str).collect();
        let want = one_error(&element_clause(row.member, &quoted, row.set));
        refused_with(&router, row.case, &form, &want).await;
    }

    // And nothing a refused request asked for was done: the load balancer still carries the
    // tag one of the rows above tried to remove under an unacceptable key beside it.
    let mut form = action("AddTags");
    form.push(p("ResourceArns.member.1", &load_balancer));
    form.push(p("Tags.member.1.Key", "kept"));
    form.push(p("Tags.member.1.Value", "yes"));
    let added = call(&router, &form).await;
    assert_eq!(
        added.status, 200,
        "case seeding a tag: expected 200, got {} body {}",
        added.status, added.body
    );
    let mut form = action("RemoveTags");
    form.push(p("ResourceArns.member.1", &load_balancer));
    form.push(p("TagKeys.member.1", "kept"));
    form.push(p("TagKeys.member.2", &repeated('q', 129)));
    let refused = call(&router, &form).await;
    assert_eq!(
        (refused.status, refused.error_code().as_str()),
        (400, VALIDATION_ERROR),
        "case a removal with one unacceptable key: expected 400 {VALIDATION_ERROR}, got {} body \
         {}",
        refused.status,
        refused.body
    );
    let mut form = action("DescribeTags");
    form.push(p("ResourceArns.member.1", &load_balancer));
    let after = call(&router, &form).await;
    assert_eq!(
        (after.status, after.text("Key")),
        (200, Some("kept".to_string())),
        "case after the refusal: the tag the refused call named must still be there, got {} \
         body {}",
        after.status,
        after.body
    );
}

#[tokio::test]
async fn a_member_that_is_no_list_element_keeps_its_own_clause_beside_the_grouped_one() {
    let (router, _engine) = emulator();
    let load_balancer = create_load_balancer(&router, "mixed-clause-lb").await;

    // One request breaking a constraint on a list's ELEMENTS and one on a member that is not
    // a list element at all: the grouped clause is stated at the list member, the other keeps
    // the member path the validating walk reports it at, and the envelope counts both.
    let mut form = action("ModifyIpPools");
    form.push(p("LoadBalancerArn", &load_balancer));
    form.push(p("IpamPools.Ipv4IpamPoolId", "not-a-pool"));
    form.push(p("RemoveIpamPools.member.1", "ipv6"));
    let reply = call(&router, &form).await;
    let stated = reply
        .text("Message")
        .map(|text| unescaped(&text))
        .unwrap_or_default();
    assert_eq!(
        (reply.status, reply.error_code().as_str()),
        (400, VALIDATION_ERROR),
        "case a grouped clause beside an ungrouped one: expected 400 {VALIDATION_ERROR}, got {} \
         body {}",
        reply.status,
        reply.body
    );
    assert!(
        stated.starts_with("2 validation errors detected: "),
        "case a grouped clause beside an ungrouped one: expected both violations counted, got \
         {stated:?}"
    );
    let grouped = element_clause("removeIpamPools", &["ipv6"], REMOVE_IPAM_POOL_SET);
    assert!(
        stated.contains(&grouped),
        "case a grouped clause beside an ungrouped one: expected {grouped:?} in {stated:?}"
    );
    let ungrouped = "Value 'not-a-pool' at 'ipamPools.ipv4IpamPoolId' failed to satisfy \
                     constraint: Member must satisfy regular expression pattern: \
                     ^(ipam-pool-)[a-zA-Z0-9]+$";
    assert!(
        stated.contains(ungrouped),
        "case a grouped clause beside an ungrouped one: expected {ungrouped:?} in {stated:?}"
    );
    // The grouped clause names the list member and nothing of the walk's own element path.
    assert!(
        !stated.contains("removeIpamPools.1.member"),
        "case a grouped clause beside an ungrouped one: the clause must not name an element \
         position, got {stated:?}"
    );
}

#[tokio::test]
async fn a_list_whose_elements_the_model_admits_is_served() {
    let (router, _engine) = emulator();
    let load_balancer = create_load_balancer(&router, "admitted-elements-lb").await;

    // The other side of every row above: the one value the enumerated element shape admits is
    // not refused at all, so the clause is about the VALUES, not about the member.
    let mut form = action("ModifyIpPools");
    form.push(p("LoadBalancerArn", &load_balancer));
    form.push(p("RemoveIpamPools.member.1", "ipv4"));
    let reply = call(&router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case the admitted pool value: expected 200, got {} body {}",
        reply.status, reply.body
    );

    // And a tag key inside every requirement of its element shape is accepted too.
    let mut form = action("RemoveTags");
    form.push(p("ResourceArns.member.1", &load_balancer));
    form.push(p("TagKeys.member.1", &repeated('q', 128)));
    let reply = call(&router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case a tag key at the element's maximum: expected 200, got {} body {}",
        reply.status, reply.body
    );
}
