// SPDX-License-Identifier: CC0-1.0

//! The VALUE half of a constraint refusal's clause: the bytes the caller submitted, however
//! long they were.
//!
//! RULE, one level above the recorded case: **a constraint clause this service refuses a
//! request with quotes the value that broke the constraint exactly as the request carried it —
//! `1 validation error detected: Value '<the submitted value>' at '<member path>' failed to
//! satisfy constraint: Member must have length less than or equal to <the modelled maximum>` —
//! whatever that value's length, and never a prefix of it followed by a byte-count marker,
//! which is wire text Amazon Web Services never emits.** The message is the only place the
//! server reports the offending input back, so a client comparing the echo against what it
//! sent, or recovering the rejected value from it, has to find its own bytes there.
//!
//! The rows span what the rule generalises over: WHICH operation refuses (a create, an update
//! and a tagging call), WHERE the offending member sits (a member of the input itself, and a
//! member of a STRUCTURE inside a list, at the first and at a later position), and HOW LONG the
//! value is — one past each member's own declared maximum, over maxima spanning the model
//! (`TagValue` 0..256, which is the framework's own echo ceiling, `AppConfigValue` 1..4096 and
//! `PolicyDocument` 0..102400, the longest this model declares). Each row also drives the
//! value AT the bound, which is accepted, and shows that the refusal left the stored record
//! exactly as it was.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the multi-service
//! router into the mounted service — so what is asserted is what a client sees. The harness
//! comes from [`super::domain_lifecycle`] and the application and tagging calls from
//! [`super::application_updates`] and [`super::resource_tags`]; this suite adds no second copy
//! of either.

use serde_json::{json, Value};

use super::application_updates::{create_application, get_application, update_application};
use super::domain_lifecycle::{
    error_code, settled_domain, string_member, Answer, Emulator, PREFIX,
};
use super::resource_tags::{add_tags, domain_arn, stored_tags};

/// The two halves of the marker the framework's own constraint walk writes in place of a value
/// longer than its echo ceiling (`<prefix>... [<n> bytes]`,
/// `vendor/smithy-schema-server/src/constraints.rs`). No AWS message carries either.
const ELISION: [&str; 2] = ["... [", " bytes]"];

/// `AppConfigValue`'s declared maximum (`smithy_query(query="shape",shape="AppConfigValue")`
/// gives `@length` 1..4096), which every `appConfigs` entry's `value` is held to.
const APP_CONFIG_VALUE_MAX: usize = 4096;

/// `TagValue`'s declared maximum (`smithy_query(query="shape",shape="TagValue")` gives
/// `@length` 0..256) — the same figure as the framework's own echo ceiling, so one character
/// past it is the SHORTEST value that walk elides.
const TAG_VALUE_MAX: usize = 256;

/// `PolicyDocument`'s declared maximum
/// (`smithy_query(query="shape",shape="PolicyDocument")` gives `@length` 0..102400), the
/// longest value any member of this model admits.
const POLICY_DOCUMENT_MAX: usize = 102_400;

/// One of `AppConfigType`'s values
/// (`smithy_query(query="shape",shape="AppConfigType")`), so a row carries a configuration
/// setting the model admits.
const APP_CONFIG_KEY: &str = "opensearchDashboards.dashboardAdmin.users";

/// Where the offending value sits in the request, which is what decides the call a row drives
/// and the member path its clause names.
#[derive(Clone, Copy)]
enum Member {
    /// `CreateApplication`'s `appConfigs`: the `value` of the entry at this 0-based position.
    AppConfigOnCreate(usize),
    /// `UpdateApplication`'s `appConfigs`: the `value` of the entry at this 0-based position.
    AppConfigOnUpdate(usize),
    /// `CreateDomain`'s `AccessPolicies`, a member of the input itself.
    AccessPoliciesOnCreate,
    /// `UpdateDomainConfig`'s `AccessPolicies`, the same member on the update path.
    AccessPoliciesOnUpdate,
    /// `AddTags`'s `TagList`: the `Value` of the entry at this 0-based position.
    TagValue(usize),
}

/// One member whose declared maximum a request can break.
struct Row {
    case: &'static str,
    member: Member,
    /// The maximum the member's target shape declares — the figure the clause states and the
    /// length the accepted leg sends.
    max: usize,
    /// The member path the clause names: the path the framework's own validating walk reports
    /// the violation at, which this rule leaves exactly as that walk writes it.
    path: &'static str,
}

/// The table: every access the model gives this rule, over the maxima it declares.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a tag value one past its bound, the shortest value the walk elides",
            member: Member::TagValue(0),
            max: TAG_VALUE_MAX,
            path: "tagList.1.member.value",
        },
        Row {
            case: "an application configuration value one past its bound, on the create",
            member: Member::AppConfigOnCreate(0),
            max: APP_CONFIG_VALUE_MAX,
            path: "appConfigs.1.member.value",
        },
        Row {
            case: "an application configuration value one past its bound, on the update",
            member: Member::AppConfigOnUpdate(0),
            max: APP_CONFIG_VALUE_MAX,
            path: "appConfigs.1.member.value",
        },
        Row {
            case: "the SECOND application configuration value one past its bound",
            member: Member::AppConfigOnUpdate(1),
            max: APP_CONFIG_VALUE_MAX,
            path: "appConfigs.2.member.value",
        },
        Row {
            case: "a domain access policy one past its bound, on the create",
            member: Member::AccessPoliciesOnCreate,
            max: POLICY_DOCUMENT_MAX,
            path: "accessPolicies",
        },
        Row {
            case: "a domain access policy one past its bound, on the update",
            member: Member::AccessPoliciesOnUpdate,
            max: POLICY_DOCUMENT_MAX,
            path: "accessPolicies",
        },
    ]
}

/// A value of exactly `length` characters for the member `row` is about: a policy document is
/// read as JSON by the handler behind the boundary, so the one this sends is a document of
/// that length rather than a run of characters.
fn value_of(row: &Row, length: usize) -> String {
    match row.member {
        Member::AccessPoliciesOnCreate | Member::AccessPoliciesOnUpdate => {
            let framing = r#"{"Sid":""#.len() + r#""}"#.len();
            format!(r#"{{"Sid":"{}"}}"#, "s".repeat(length - framing))
        }
        _ => "u".repeat(length),
    }
}

/// The `appConfigs` list a row sends: one entry per position up to the offending one, with the
/// value under test at `position` and a short, admissible value at every other.
fn app_configs(position: usize, value: &str) -> Value {
    Value::Array(
        (0..=position)
            .map(|index| {
                json!({
                    "key": APP_CONFIG_KEY,
                    "value": if index == position { value.to_string() } else {
                        format!("arn:aws:iam::123456789012:user/user-{index}")
                    },
                })
            })
            .collect(),
    )
}

/// The resources a row's calls are addressed to, created once for the whole table.
struct Addressed {
    /// The application `UpdateApplication` rows change.
    application_id: String,
    /// The domain whose configuration the `UpdateDomainConfig` row changes.
    domain: String,
    /// The ARN the `AddTags` row attaches to.
    tag_target: String,
}

/// Send `value` as the member `row` is about, and answer what the service replied.
///
/// `suffix` names the domain a create row mints, so the accepted and the refused leg of one row
/// never name the same new domain.
async fn carrying(
    emulator: &Emulator,
    addressed: &Addressed,
    row: &Row,
    value: &str,
    suffix: &str,
) -> Answer {
    match row.member {
        Member::AppConfigOnCreate(position) => {
            create_application(
                emulator,
                json!({
                    "name": format!("quoted-{suffix}"),
                    "appConfigs": app_configs(position, value),
                }),
            )
            .await
        }
        Member::AppConfigOnUpdate(position) => {
            update_application(
                emulator,
                &addressed.application_id,
                json!({ "appConfigs": app_configs(position, value) }),
            )
            .await
        }
        Member::AccessPoliciesOnCreate => {
            emulator
                .create(json!({
                    "DomainName": format!("quoted-{suffix}"),
                    "AccessPolicies": value,
                }))
                .await
        }
        Member::AccessPoliciesOnUpdate => {
            emulator
                .update_config(&addressed.domain, json!({ "AccessPolicies": value }))
                .await
        }
        Member::TagValue(position) => {
            let tags: Vec<Value> = (0..=position)
                .map(|index| {
                    json!({
                        "Key": format!("quoted-{index}"),
                        "Value": if index == position { value.to_string() } else {
                            "v".to_string()
                        },
                    })
                })
                .collect();
            add_tags(emulator, &addressed.tag_target, Value::Array(tags)).await
        }
    }
}

/// The message of a refusal, which is where the clause lives.
fn message(answer: &Answer, case: &str) -> String {
    string_member(&answer.body, "message", case)
}

/// RULE: a clause refusing a value past its declared maximum quotes that value in full, at the
/// member path the offending value sits at, with the modelled maximum as the requirement — and
/// a value AT the maximum is accepted.
#[tokio::test]
async fn a_length_clause_quotes_the_whole_submitted_value() {
    let emulator = Emulator::new();
    let created = create_application(
        &emulator,
        json!({
            "name": "quoted-values",
            "appConfigs": [{ "key": APP_CONFIG_KEY, "value": "arn:aws:iam::123456789012:user/held" }],
        }),
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case \"CreateApplication\": expected 200, got {} with {:?}",
        created.status, created.body
    );
    let addressed = Addressed {
        application_id: string_member(&created.body, "id", "CreateApplication"),
        domain: "quoted-config-target".to_string(),
        tag_target: domain_arn(&emulator, "quoted-tag-target").await,
    };
    let created_domain = emulator
        .create(json!({ "DomainName": addressed.domain }))
        .await;
    assert_eq!(
        created_domain.status, 200,
        "case \"CreateDomain({})\": expected 200, got {} with {:?}",
        addressed.domain, created_domain.status, created_domain.body
    );
    // A configuration change is refused while the one the create started is still in flight, so
    // the row that updates this domain's policy waits for the CONDITION a client waits for —
    // the domain reporting itself created with nothing in flight — rather than for a span.
    settled_domain(&emulator, &addressed.domain).await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let submitted = value_of(row, row.max + 1);
        let refused = carrying(
            &emulator,
            &addressed,
            row,
            &submitted,
            &format!("over-{index}"),
        )
        .await;
        assert_eq!(
            (refused.status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected the modelled refusal of a value past its bound, got {} \
             with {:?}",
            refused.status,
            refused.body
        );
        let stated = message(&refused, case);
        let expected = format!(
            "1 validation error detected: Value '{submitted}' at '{}' failed to satisfy \
             constraint: Member must have length less than or equal to {}",
            row.path, row.max
        );
        for marker in ELISION {
            assert!(
                !stated.contains(marker),
                "case {case:?}: expected the submitted value quoted whole, got a clause \
                 carrying {marker:?} ({} characters quoted of {} submitted)",
                stated.len(),
                submitted.len()
            );
        }
        assert_eq!(
            stated,
            expected,
            "case {case:?}: expected the clause to quote the {} characters submitted at {:?}, \
             got a message of {} characters",
            submitted.len(),
            row.path,
            stated.len()
        );

        // The refusal wrote nothing: the application still holds the configuration the create
        // left it, and the tagged domain still carries the one tag it was given.
        let held = get_application(&emulator, &addressed.application_id).await;
        assert_eq!(
            held.body["appConfigs"],
            json!([{ "key": APP_CONFIG_KEY, "value": "arn:aws:iam::123456789012:user/held" }]),
            "case {case:?}: a refused call must leave the stored value untouched, got {:?}",
            held.body["appConfigs"]
        );
        assert_eq!(
            stored_tags(&emulator, &addressed.tag_target, case).await,
            Vec::new(),
            "case {case:?}: a refused call must attach no tag"
        );

        // …and the same member AT its declared maximum is accepted, so the clause above is
        // about the one character past the bound and not about the member.
        let at_bound = value_of(row, row.max);
        let accepted = carrying(
            &emulator,
            &addressed,
            row,
            &at_bound,
            &format!("atmax-{index}"),
        )
        .await;
        assert_eq!(
            accepted.status,
            200,
            "case {case:?}: expected a value of exactly {} characters to be accepted, got {} \
             with {:?}",
            at_bound.len(),
            accepted.status,
            accepted.body
        );
        // Undo what the accepted leg wrote, so the next row reads the record the create left.
        if matches!(row.member, Member::AppConfigOnUpdate(_)) {
            let restored = update_application(
                &emulator,
                &addressed.application_id,
                json!({
                    "appConfigs": [{
                        "key": APP_CONFIG_KEY,
                        "value": "arn:aws:iam::123456789012:user/held",
                    }],
                }),
            )
            .await;
            assert_eq!(
                restored.status, 200,
                "case {case:?}: expected the restoring update to be taken, got {} with {:?}",
                restored.status, restored.body
            );
        }
        if matches!(row.member, Member::TagValue(_)) {
            let removed = emulator
                .call(
                    "POST",
                    &format!("{PREFIX}/tags-removal"),
                    Some(json!({
                        "ARN": addressed.tag_target,
                        "TagKeys": ["quoted-0"],
                    })),
                )
                .await;
            assert_eq!(
                removed.status, 200,
                "case {case:?}: expected the tag removal to be taken, got {} with {:?}",
                removed.status, removed.body
            );
        }
    }
}
