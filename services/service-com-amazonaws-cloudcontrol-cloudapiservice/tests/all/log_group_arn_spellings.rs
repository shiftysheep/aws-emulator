// SPDX-License-Identifier: CC0-1.0

//! The ARN spellings an `AWS::Logs::LogGroup`'s resource model carries.
//!
//! The rule every case here holds the emulator to: **the resource model this API reports
//! carries every read-only property the type's registry schema declares, with the value the
//! OWNING service computes for it — so a type whose owning service publishes TWO ARN
//! spellings for a resource, each declared as a property of its own, has both of them in
//! every model a read or a listing reports.** For a log group those are `Arn`, the spelling
//! CloudWatch Logs scopes a group's events with (`logs:DescribeLogGroups$logGroups$arn`, "this
//! version of the ARN includes a trailing :* after the log group name"), and `LogGroupArn`,
//! the spelling without that suffix (`logs:DescribeLogGroups$logGroups$logGroupArn`, "this
//! version of the ARN doesn't include a trailing :* after the log group name") — the one that
//! service's own `logGroupIdentifier` inputs and the `resourceArn` of its tagging operations
//! take. A client reads the property to feed it into those calls, and cannot derive it by
//! trimming the other without guessing at a value AWS publishes.
//!
//! The rows differ along what the rule generalises over: which surface created the group
//! (this API or the owning service's own write API), the shape of the group's name, the class
//! it is of, whether it carries a retention or a tag set, and whether the model was read back
//! through `GetResource` or through `ListResources`.
//!
//! `schema_projected_read_model` holds the other bound on the same key set — that nothing
//! BEYOND the schema's properties is projected — and `full_resource_model` the rule that a
//! patch may not name a read-only property at all.

use serde_json::{json, Map, Value};

use super::emulator::{
    code, descriptions, message, properties_of, text, Emulator, SIGNING_REGION,
};

/// The type whose owning service publishes both ARN spellings.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The schema property carrying the spelling with the trailing `:*`.
const ARN: &str = "Arn";

/// The schema property carrying the spelling without it.
const LOG_GROUP_ARN: &str = "LogGroupArn";

/// The suffix one spelling carries and the other does not.
const EVENT_SCOPE_SUFFIX: &str = ":*";

/// One row of the table: how the group came to exist and what it is.
struct Group {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The group's name, which is the type's primary identifier.
    name: &'static str,
    /// The properties beyond the identity the group is created with.
    properties: Vec<(&'static str, Value)>,
    /// Whether the OWNING service's own write API created the group, rather than this one.
    created_natively: bool,
}

/// The desired state `properties` with the group's name added, as a create carries it.
fn desired_state(name: &str, properties: &[(&'static str, Value)]) -> Value {
    let mut model = Map::new();
    model.insert("LogGroupName".to_string(), json!(name));
    for (property, value) in properties {
        model.insert((*property).to_string(), value.clone());
    }
    Value::Object(model)
}

/// The group named `name`, created through whichever surface the row names, answering the
/// identifier this API resolves it by.
async fn provisioned(emulator: &Emulator, row: &Group) -> String {
    if row.created_natively {
        let mut request = Map::new();
        request.insert("logGroupName".to_string(), json!(row.name));
        for (property, value) in &row.properties {
            // The owning service's own members for the same properties, spelled as its model
            // spells them.
            let member = match *property {
                "LogGroupClass" => "logGroupClass",
                "RetentionInDays" => "retentionInDays",
                "Tags" => "tags",
                other => panic!("case {:?}: {other} has no owning-API member here", row.case),
            };
            let value = if *property == "Tags" {
                // That API takes a tag MAP where a resource model carries a list of pairs.
                Value::Object(
                    value
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .map(|entry| (text(entry, "Key"), json!(text(entry, "Value"))))
                        .collect(),
                )
            } else {
                value.clone()
            };
            request.insert(member.to_string(), value);
        }
        emulator
            .logs_ok("CreateLogGroup", Value::Object(request))
            .await;
        return row.name.to_string();
    }
    emulator
        .provision(LOG_GROUP, &desired_state(row.name, &row.properties))
        .await
}

/// The entry the owning service's own reader answers for the group named `name`.
async fn described(emulator: &Emulator, case: &str, name: &str) -> Value {
    let described = emulator
        .logs_ok("DescribeLogGroups", json!({ "logGroupNamePrefix": name }))
        .await;
    described["logGroups"]
        .as_array()
        .and_then(|groups| groups.first().cloned())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the owning service's reader must report {name:?}, it answered {described:?}")
        })
}

/// Hold `model` to both spellings, against the `entry` the owning service's reader answered.
fn assert_both_spellings(case: &str, model: &Value, entry: &Value) {
    let reported = model[ARN].as_str().unwrap_or_default().to_string();
    let without = model[LOG_GROUP_ARN].as_str().unwrap_or_default().to_string();
    assert_eq!(
        model[ARN].as_str(),
        entry["arn"].as_str(),
        "case {case:?}: expected {ARN} to be the spelling the owning service's reader \
         answers, got {model:?} against {entry:?}"
    );
    assert_eq!(
        model[LOG_GROUP_ARN].as_str(),
        entry["logGroupArn"].as_str(),
        "case {case:?}: expected {LOG_GROUP_ARN} to be the spelling the owning service's \
         reader answers, got {model:?} against {entry:?}"
    );
    assert!(
        reported.ends_with(EVENT_SCOPE_SUFFIX),
        "case {case:?}: expected {ARN} to carry the event scope {EVENT_SCOPE_SUFFIX:?}, got \
         {reported:?}"
    );
    assert!(
        !without.ends_with(EVENT_SCOPE_SUFFIX),
        "case {case:?}: expected {LOG_GROUP_ARN} to carry no event scope, got {without:?}"
    );
    assert_eq!(
        reported,
        format!("{without}{EVENT_SCOPE_SUFFIX}"),
        "case {case:?}: expected the two spellings to be the same ARN, got {reported:?} and \
         {without:?}"
    );
    assert!(
        without.starts_with(&format!("arn:aws:logs:{SIGNING_REGION}:")),
        "case {case:?}: expected {LOG_GROUP_ARN} in the Region the call was signed for, got \
         {without:?}"
    );
}

#[tokio::test]
async fn a_read_model_carries_both_arn_spellings_the_owning_service_publishes() {
    let emulator = Emulator::with_cloudwatch_logs();
    let rows = [
        Group {
            case: "a group this API created with nothing beyond its identity",
            name: "arn-spellings-plain",
            properties: Vec::new(),
            created_natively: false,
        },
        Group {
            case: "a name carrying the path separators a group name may carry",
            name: "/aws-emulator/arn-spellings/nested",
            properties: Vec::new(),
            created_natively: false,
        },
        Group {
            case: "a class other than the default one, and a retention",
            name: "arn-spellings-infrequent",
            properties: vec![
                ("LogGroupClass", json!("INFREQUENT_ACCESS")),
                ("RetentionInDays", json!(7)),
            ],
            created_natively: false,
        },
        Group {
            case: "a tag set, which the model carries beside the ARNs",
            name: "arn.spellings-tagged",
            properties: vec![("Tags", json!([{ "Key": "team", "Value": "platform" }]))],
            created_natively: false,
        },
        Group {
            case: "a group the OWNING service's own write API created",
            name: "/aws-emulator/arn-spellings/native",
            properties: vec![("RetentionInDays", json!(1))],
            created_natively: true,
        },
    ];

    for row in &rows {
        let case = row.case;
        let identifier = provisioned(&emulator, row).await;
        let entry = described(&emulator, case, row.name).await;

        let model = emulator.properties(LOG_GROUP, &identifier).await;
        assert_both_spellings(case, &model, &entry);

        // The listing projects the resource the same way, so the model is the resource's
        // rather than one call's.
        let listed = emulator.list(LOG_GROUP, None, None).await;
        let found = descriptions(&listed)
            .into_iter()
            .find(|description| text(description, "Identifier") == identifier)
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report the group"));
        assert_both_spellings(case, &properties_of(&found), &entry);
    }
}

#[tokio::test]
async fn the_reported_spelling_is_the_one_the_owning_services_own_calls_take() {
    let emulator = Emulator::with_cloudwatch_logs();
    let tags = json!([{ "Key": "team", "Value": "platform" }]);
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &desired_state("arn-spellings-consumed", &[("Tags", tags.clone())]),
        )
        .await;
    let model = emulator.properties(LOG_GROUP, &identifier).await;
    let without = model[LOG_GROUP_ARN]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let scoped = model[ARN].as_str().unwrap_or_default().to_string();

    // The tagging surface of the owning service reads `resourceArn` AS AN ARN, and the
    // spelling it takes is the one with no event scope on it: the property's whole point is
    // that a client feeds it onward rather than trimming the other.
    let listed = emulator
        .logs_ok("ListTagsForResource", json!({ "resourceArn": &without }))
        .await;
    assert_eq!(
        listed["tags"],
        json!({ "team": "platform" }),
        "expected the tag set of the group the reported {LOG_GROUP_ARN} names, got {listed:?}"
    );
    let (status, body) = emulator
        .logs("ListTagsForResource", json!({ "resourceArn": &scoped }))
        .await;
    assert_eq!(
        status, 400,
        "the scoped spelling is no value that surface takes, got {status} with {body:?}"
    );

    // And the same spelling is what that service's `logGroupIdentifier` inputs take: a switch
    // turned through it is the one this API's read then reports.
    emulator
        .logs_ok(
            "PutLogGroupDeletionProtection",
            json!({ "logGroupIdentifier": &without, "deletionProtectionEnabled": true }),
        )
        .await;
    let after = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        after["DeletionProtectionEnabled"],
        json!(true),
        "expected the switch turned through the reported {LOG_GROUP_ARN}, got {after:?}"
    );
    assert_eq!(
        after[LOG_GROUP_ARN].as_str(),
        Some(without.as_str()),
        "a read-only property is stable across reads, got {after:?}"
    );
}

#[tokio::test]
async fn a_patch_may_not_name_either_spelling() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(LOG_GROUP, &desired_state("arn-spellings-patched", &[]))
        .await;
    let before = emulator.properties(LOG_GROUP, &identifier).await;

    // (case, the patch, the pointers the refusal names)
    let rows: [(&str, Value, &str); 3] = [
        (
            "the scoped spelling",
            json!([{ "op": "replace", "path": "/Arn", "value": "arn:aws:logs:::bogus:*" }]),
            "/properties/Arn",
        ),
        (
            "the spelling the owning service's own calls take",
            json!([{ "op": "replace", "path": "/LogGroupArn", "value": "arn:aws:logs:::bogus" }]),
            "/properties/LogGroupArn",
        ),
        (
            "both at once, listed as the schema declares them",
            json!([
                { "op": "replace", "path": "/LogGroupArn", "value": "arn:aws:logs:::bogus" },
                { "op": "replace", "path": "/Arn", "value": "arn:aws:logs:::bogus:*" },
            ]),
            "/properties/Arn, /properties/LogGroupArn",
        ),
    ];

    for (case, patch, pointers) in rows {
        let (status, body) = emulator.update(LOG_GROUP, &identifier, &patch, None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ValidationException",
            "case {case:?}: unexpected error code in {body:?}"
        );
        assert_eq!(
            message(&body),
            format!("Invalid patch update: readOnlyProperties [{pointers}] cannot be updated"),
            "case {case:?}: unexpected wording"
        );
        let after = emulator.properties(LOG_GROUP, &identifier).await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the refused patch to leave the model alone, got {after:?}"
        );
    }
}
