// SPDX-License-Identifier: CC0-1.0

//! The ARN an `AWS::Logs::LogGroup`'s resource model carries, and the one it does not.
//!
//! The rule every case here holds the emulator to: **the resource model this API reports is the
//! type's registry schema and only it, so a log group carries the ONE ARN property that schema
//! declares — `Arn`, the spelling CloudWatch Logs scopes a group's events with
//! (`logs:DescribeLogGroups$logGroups$arn`, "this version of the ARN includes a trailing :*
//! after the log group name") — and the OTHER spelling that service's own reader answers
//! beside it (`logGroupArn`, "this version of the ARN doesn't include a trailing :* after the
//! log group name") is no property of this type and is projected into no model.** A client
//! diffs the model it reads against its desired state, or round-trips it into an update, so a
//! key the schema does not declare is drift that does not exist and a document a
//! schema-validating client rejects — which is the same reason `storedBytes` is projected into
//! no model either.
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

/// The type whose owning service publishes two ARN spellings, of which the schema declares one.
const LOG_GROUP: &str = "AWS::Logs::LogGroup";

/// The schema property carrying the spelling with the trailing `:*`.
const ARN: &str = "Arn";

/// The spelling the owning service's own reader answers beside it, which this type's schema
/// declares no property for.
const UNDECLARED_ARN_PROPERTY: &str = "LogGroupArn";

/// The suffix the declared spelling carries and the undeclared one does not.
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

/// Hold `model` to the one declared spelling, against the `entry` the owning service's reader
/// answered: the declared property carries that reader's scoped ARN, and the reader's OTHER
/// spelling — which it really does answer — appears in the model under no key at all.
fn assert_one_spelling(case: &str, model: &Value, entry: &Value) {
    let reported = model[ARN].as_str().unwrap_or_default().to_string();
    assert_eq!(
        model[ARN].as_str(),
        entry["arn"].as_str(),
        "case {case:?}: expected {ARN} to be the spelling the owning service's reader \
         answers, got {model:?} against {entry:?}"
    );
    assert!(
        reported.ends_with(EVENT_SCOPE_SUFFIX),
        "case {case:?}: expected {ARN} to carry the event scope {EVENT_SCOPE_SUFFIX:?}, got \
         {reported:?}"
    );
    assert!(
        reported.starts_with(&format!("arn:aws:logs:{SIGNING_REGION}:")),
        "case {case:?}: expected {ARN} in the Region the call was signed for, got {reported:?}"
    );

    // The owning service's reader really does answer the other spelling, so the row is
    // discriminating: a model projecting what that reader answers would carry it.
    let answered = entry["logGroupArn"].as_str().unwrap_or_default();
    assert!(
        !answered.is_empty() && !answered.ends_with(EVENT_SCOPE_SUFFIX),
        "case {case:?}: the owning service's reader must answer the unscoped spelling for the \
         row to discriminate, got {entry:?}"
    );
    assert!(
        model.get(UNDECLARED_ARN_PROPERTY).is_none(),
        "case {case:?}: {UNDECLARED_ARN_PROPERTY} is no property of {LOG_GROUP}, so no model \
         may carry it, got {model:?}"
    );
    let keys: Vec<String> = model
        .as_object()
        .map(|members| members.keys().cloned().collect())
        .unwrap_or_default();
    assert!(
        !keys.iter().any(|key| model[key].as_str() == Some(answered)),
        "case {case:?}: the unscoped spelling must appear under no key of the model, got \
         {model:?}"
    );
}

#[tokio::test]
async fn a_read_model_carries_only_the_arn_spelling_the_schema_declares() {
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
            case: "a tag set, which the model carries beside the ARN",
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
        assert_one_spelling(case, &model, &entry);

        // The listing projects the resource the same way, so the model is the resource's
        // rather than one call's.
        let listed = emulator.list(LOG_GROUP, None, None).await;
        let found = descriptions(&listed)
            .into_iter()
            .find(|description| text(description, "Identifier") == identifier)
            .unwrap_or_else(|| panic!("case {case:?}: the listing must report the group"));
        assert_one_spelling(case, &properties_of(&found), &entry);
    }
}

#[tokio::test]
async fn the_reported_spelling_is_stable_and_the_undeclared_one_is_the_owning_services_own() {
    let emulator = Emulator::with_cloudwatch_logs();
    let tags = json!([{ "Key": "team", "Value": "platform" }]);
    let identifier = emulator
        .provision(
            LOG_GROUP,
            &desired_state("arn-spellings-consumed", &[("Tags", tags.clone())]),
        )
        .await;
    let model = emulator.properties(LOG_GROUP, &identifier).await;
    let scoped = model[ARN].as_str().unwrap_or_default().to_string();
    let without = scoped
        .strip_suffix(EVENT_SCOPE_SUFFIX)
        .unwrap_or_default()
        .to_string();

    // The unscoped spelling is the owning service's own value, not this type's: its tagging
    // surface takes it and the scoped one is no value that surface accepts.
    let listed = emulator
        .logs_ok("ListTagsForResource", json!({ "resourceArn": &without }))
        .await;
    assert_eq!(
        listed["tags"],
        json!({ "team": "platform" }),
        "expected the tag set of the group that ARN names, got {listed:?}"
    );
    let (status, body) = emulator
        .logs("ListTagsForResource", json!({ "resourceArn": &scoped }))
        .await;
    assert_eq!(
        status, 400,
        "the scoped spelling is no value that surface takes, got {status} with {body:?}"
    );

    // A switch turned through that surface is the one this API's read then reports, and the
    // model still carries the one ARN property, unchanged.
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
        "expected the switch turned through the owning service's own ARN, got {after:?}"
    );
    assert_eq!(
        after[ARN].as_str(),
        Some(scoped.as_str()),
        "a read-only property is stable across reads, got {after:?}"
    );
    assert!(
        after.get(UNDECLARED_ARN_PROPERTY).is_none(),
        "{UNDECLARED_ARN_PROPERTY} is no property of {LOG_GROUP}, got {after:?}"
    );
}

#[tokio::test]
async fn a_patch_may_not_name_the_declared_spelling() {
    let emulator = Emulator::with_cloudwatch_logs();
    let identifier = emulator
        .provision(LOG_GROUP, &desired_state("arn-spellings-patched", &[]))
        .await;
    let before = emulator.properties(LOG_GROUP, &identifier).await;

    let patch = json!([{ "op": "replace", "path": "/Arn", "value": "arn:aws:logs:::bogus:*" }]);
    let (status, body) = emulator.update(LOG_GROUP, &identifier, &patch, None).await;
    assert_eq!(
        status, 400,
        "expected HTTP 400, got {status} with body {body:?}"
    );
    assert_eq!(
        code(&body),
        "ValidationException",
        "unexpected error code in {body:?}"
    );
    assert_eq!(
        message(&body),
        "Invalid patch update: readOnlyProperties [/properties/Arn] cannot be updated",
        "unexpected wording"
    );
    let after = emulator.properties(LOG_GROUP, &identifier).await;
    assert_eq!(
        after, before,
        "expected the refused patch to leave the model alone, got {after:?}"
    );
}
