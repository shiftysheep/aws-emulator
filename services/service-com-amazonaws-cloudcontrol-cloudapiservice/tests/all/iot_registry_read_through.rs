// SPDX-License-Identifier: CC0-1.0

//! Cloud Control API over the things and job templates AWS IoT holds.
//!
//! The rule every case here holds the service to: **a resource of a type another service of
//! this emulator owns is resolved, enumerated, provisioned, patched and removed in THAT
//! service's own state, whichever API created it — "you can use this action to return
//! information about an existing resource in your account and Amazon Web Services Region,
//! whether those resources were provisioned using Cloud Control API" (`GetResource`) — and it
//! answers to the identifier the type's schema declares.** For `AWS::IoT::Thing` that
//! identifier is the thing's own name (`primaryIdentifier` `/properties/ThingName`) and for
//! `AWS::IoT::JobTemplate` the template's id (`/properties/JobTemplateId`), so a thing
//! `iot:CreateThing` registered is one `UpdateResource` patches, a job template
//! `CreateResource` provisioned is one `iot:DescribeJobTemplate` serves, and one a
//! `DeleteResource` removed is one that service reports as not found.
//!
//! Both directions of that rule are asserted per row, because a store held privately by one
//! side shows up only in one of them: a resource the OWNING service created being acted on
//! through this API, and a resource this API created being read back through the owning
//! service's own API.
//!
//! The rows differ along what the rule generalises over: which API the resource came into
//! being through, which type it is of, how many attributes the thing carries (none, one,
//! several), and which patch operation changes them (`add`, `replace`, `remove`).
//!
//! `ssm_parameter_read_through`, `sns_topic_read_through` and `native_resource_resolution`
//! hold the same rule for other owning services, so what is asserted across the suites is
//! where a resource LIVES rather than anything about one owning service.

use serde_json::{json, Map, Value};

use super::emulator::{descriptions, text, Emulator};
use super::unsupported_actions::{assert_unsupported, inert_patch};

/// The type whose resources live in the AWS IoT service's thing registry.
const THING: &str = "AWS::IoT::Thing";

/// The type whose resources live in the AWS IoT service's job-template store.
const JOB_TEMPLATE: &str = "AWS::IoT::JobTemplate";

/// Which API a row's resource came into being through — the axis the rule generalises over,
/// since a resource of either provenance is the SAME resource to both APIs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Through {
    /// The owning service's own API (`iot:CreateThing`, `iot:CreateJobTemplate`).
    OwningApi,
    /// This service (`CreateResource`).
    CloudControl,
}

/// One row of the thing table: how the thing came into being, what it carries, and the patch
/// that changes it.
struct ThingCase {
    /// What this row is about.
    name: &'static str,
    /// Which API registered the thing.
    through: Through,
    /// The attributes the create carried.
    attributes: &'static [(&'static str, &'static str)],
    /// The patch document the update carries.
    patch: Value,
    /// The attributes the thing carries once that patch has been applied.
    patched: &'static [(&'static str, &'static str)],
}

/// The attribute map a resource model carries its attributes as
/// (`AttributePayload.Attributes`).
fn payload(attributes: &[(&str, &str)]) -> Value {
    let mut named = Map::new();
    for (name, value) in attributes {
        named.insert((*name).to_string(), json!(value));
    }
    json!({ "Attributes": Value::Object(named) })
}

/// One row of the job-template table: how the template came into being, and what it carries.
struct TemplateCase {
    /// What this row is about.
    name: &'static str,
    /// Which API created the template.
    through: Through,
    /// What the job document does.
    description: &'static str,
    /// The job document the template deploys.
    document: &'static str,
    /// The tags the template carries.
    tags: &'static [(&'static str, &'static str)],
}

/// The tag set a resource model carries its tags as: one `{ Key, Value }` object per tag, in
/// the key order every read of a tag set reports them in.
fn tag_list(tags: &[(&str, &str)]) -> Value {
    Value::Array(
        tags.iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect(),
    )
}

/// The attributes the owning service's own read reports for `thing`, required to be answered.
async fn described_thing(emulator: &Emulator, case: &str, thing: &str) -> Value {
    let (status, body) = emulator
        .iot("GET", &format!("/things/{thing}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: iot:DescribeThing expected HTTP 200, got {status} with body {body:?}"
    );
    body
}

/// The attribute map `iot:DescribeThing` reports, as the resource model carries it — so one
/// value is compared against the other rather than two spellings of it.
fn described_payload(described: &Value) -> Value {
    json!({ "Attributes": described.get("attributes").cloned().unwrap_or(json!({})) })
}

#[tokio::test]
async fn a_thing_is_one_resource_through_both_apis() {
    let emulator = Emulator::with_iot();
    // One row per provenance and attribute set, each with the patch that changes it and the
    // attributes the thing carries afterwards.
    let rows = [
        ThingCase {
            name: "created through the owning API with one attribute, replaced",
            through: Through::OwningApi,
            attributes: &[("stage", "one")],
            patch: json!([{
                "op": "replace",
                "path": "/AttributePayload/Attributes/stage",
                "value": "two",
            }]),
            patched: &[("stage", "two")],
        },
        ThingCase {
            name: "created through the owning API with no attributes, one added",
            through: Through::OwningApi,
            attributes: &[],
            patch: json!([{
                "op": "add",
                "path": "/AttributePayload/Attributes/stage",
                "value": "one",
            }]),
            patched: &[("stage", "one")],
        },
        ThingCase {
            name: "created through Cloud Control with several attributes, one removed",
            through: Through::CloudControl,
            attributes: &[("site", "berlin"), ("stage", "one")],
            patch: json!([{ "op": "remove", "path": "/AttributePayload/Attributes/site" }]),
            patched: &[("stage", "one")],
        },
        ThingCase {
            name: "created through Cloud Control with no attributes, the whole payload replaced",
            through: Through::CloudControl,
            attributes: &[],
            patch: json!([{
                "op": "replace",
                "path": "/AttributePayload",
                "value": { "Attributes": { "site": "lisbon", "stage": "two" } },
            }]),
            patched: &[("site", "lisbon"), ("stage", "two")],
        },
    ];

    for (row, ThingCase { name: case, through, attributes, patch, patched: expected }) in
        rows.iter().enumerate()
    {
        let thing = format!("cc-iot-thing-{row}");
        let created = payload(attributes);
        match through {
            Through::OwningApi => {
                let body = json!({ "attributePayload": { "attributes": created["Attributes"] } });
                emulator
                    .iot_ok("POST", &format!("/things/{thing}"), Some(&body))
                    .await;
            }
            Through::CloudControl => {
                let desired = json!({ "ThingName": thing, "AttributePayload": created });
                let identifier = emulator.provision(THING, &desired).await;
                assert_eq!(
                    identifier, thing,
                    "case {case:?}: expected the thing's own name to identify it, got \
                     {identifier:?}"
                );
            }
        }

        // The OWNING service holds the thing, whichever API registered it, and this service
        // reports the model that service's own read reports — its identity, the ARN and the id
        // that service minted, and the attributes it holds.
        let described = described_thing(&emulator, case, &thing).await;
        assert_eq!(
            described_payload(&described),
            created,
            "case {case:?}: expected iot:DescribeThing to report the attributes the create \
             carried, got {described:?}"
        );
        let model = emulator.properties(THING, &thing).await;
        let expected_model = json!({
            "ThingName": thing,
            "Arn": described["thingArn"],
            "Id": described["thingId"],
            "AttributePayload": created,
        });
        assert_eq!(
            model, expected_model,
            "case {case:?}: expected GetResource to report {expected_model:?}, got {model:?}"
        );

        // ...and the patch is applied THERE: the owning service's own read reports what the
        // update left behind.
        let settled = emulator.update_and_settle(THING, &thing, patch).await;
        assert_eq!(
            text(&settled, "Identifier"),
            thing,
            "case {case:?}: expected the patched resource to keep its identifier, got \
             {settled:?}"
        );
        let patched = payload(expected);
        let described = described_thing(&emulator, case, &thing).await;
        assert_eq!(
            described_payload(&described),
            patched,
            "case {case:?}: expected iot:DescribeThing to report the patched attributes \
             {patched:?}, got {described:?}"
        );
        let model = emulator.properties(THING, &thing).await;
        assert_eq!(
            model["AttributePayload"], patched,
            "case {case:?}: expected GetResource to report the patched attributes {patched:?}, \
             got {model:?}"
        );

        // ...and a delete removes it from the owning service, which no longer holds it.
        emulator.delete_and_settle(THING, &thing).await;
        let (status, body) = emulator
            .iot("GET", &format!("/things/{thing}"), None)
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected iot:DescribeThing to report the deleted thing as not \
             found, got {status} with body {body:?}"
        );
    }
}

#[tokio::test]
async fn a_job_template_is_one_resource_through_both_apis() {
    let emulator = Emulator::with_iot();
    // One row per provenance, each with the description and the document the template
    // deploys and the tags it carries (none, and several).
    let rows = [
        TemplateCase {
            name: "provisioned through Cloud Control",
            through: Through::CloudControl,
            description: "the rollout this template deploys",
            document: "{\"operation\":\"noop\"}",
            tags: &[("owner", "fleet-team"), ("stage", "prod")],
        },
        TemplateCase {
            name: "created through the owning API",
            through: Through::OwningApi,
            description: "a template the owning service created",
            document: "{\"operation\":\"reboot\"}",
            tags: &[],
        },
    ];

    for (
        row,
        TemplateCase {
            name: case,
            through,
            description,
            document,
            tags,
        },
    ) in rows.iter().enumerate()
    {
        let template = format!("cc-iot-template-{row}");
        match through {
            Through::OwningApi => {
                let body = json!({ "description": description, "document": document });
                emulator
                    .iot_ok("PUT", &format!("/job-templates/{template}"), Some(&body))
                    .await;
            }
            Through::CloudControl => {
                let desired = json!({
                    "JobTemplateId": template,
                    "Description": description,
                    "Document": document,
                    "Tags": tag_list(tags),
                });
                let identifier = emulator.provision(JOB_TEMPLATE, &desired).await;
                assert_eq!(
                    identifier, template,
                    "case {case:?}: expected the template's own id to identify it, got \
                     {identifier:?}"
                );
            }
        }

        // The OWNING service holds the template, whichever API created it: its own read
        // reports the description and the document the desired state carried.
        let (status, described) = emulator
            .iot("GET", &format!("/job-templates/{template}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: iot:DescribeJobTemplate expected HTTP 200, got {status} with body \
             {described:?}"
        );
        assert_eq!(
            (
                described["jobTemplateId"].as_str(),
                described["description"].as_str(),
                described["document"].as_str(),
            ),
            (Some(template.as_str()), Some(*description), Some(*document)),
            "case {case:?}: expected iot:DescribeJobTemplate to report what the create \
             carried, got {described:?}"
        );

        // ...and this service reports the model that read reports, under the ARN the owning
        // service minted.
        let model = emulator.properties(JOB_TEMPLATE, &template).await;
        let mut expected_model = json!({
            "JobTemplateId": template,
            "Arn": described["jobTemplateArn"],
            "Description": description,
            "Document": document,
        });
        if !tags.is_empty() {
            expected_model["Tags"] = tag_list(tags);
        }
        assert_eq!(
            model, expected_model,
            "case {case:?}: expected GetResource to report {expected_model:?}, got {model:?}"
        );
        // ...including the tags, which the owning service's own TAG plane reports for the
        // template's ARN: a tag written through this API is one a client reads where it reads
        // every other IoT resource's tags.
        let arn = text(&described, "jobTemplateArn");
        let (status, tagged) = emulator
            .iot("GET", &format!("/tags?resourceArn={arn}"), None)
            .await;
        let reported: Vec<(String, String)> = tagged["tags"]
            .as_array()
            .map(|entries| {
                entries
                    .iter()
                    .map(|tag| (text(tag, "Key"), text(tag, "Value")))
                    .collect()
            })
            .unwrap_or_default();
        let expected_tags: Vec<(String, String)> = tags
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect();
        assert_eq!(
            (status, reported),
            (200, expected_tags.clone()),
            "case {case:?}: expected iot:ListTagsForResource to report {expected_tags:?} for \
             {arn:?}, got {status} with body {tagged:?}"
        );
        let listed = emulator.list(JOB_TEMPLATE, None, None).await;
        let identifiers: Vec<String> = descriptions(&listed)
            .iter()
            .map(|description| text(description, "Identifier"))
            .collect();
        assert!(
            identifiers.contains(&template),
            "case {case:?}: expected the inventory of the type to report {template:?}, got \
             {identifiers:?}"
        );

        // ...and a delete removes it from the owning service, which reports it in its own
        // words afterwards.
        emulator.delete_and_settle(JOB_TEMPLATE, &template).await;
        let (status, body) = emulator
            .iot("GET", &format!("/job-templates/{template}"), None)
            .await;
        assert_eq!(
            (status, body["message"].as_str()),
            (
                404,
                Some(format!("Job Template {template} cannot be found.").as_str()),
            ),
            "case {case:?}: expected iot:DescribeJobTemplate to report the deleted template as \
             not found, got {status} with body {body:?}"
        );
    }
}

#[tokio::test]
async fn a_job_template_takes_no_update_because_its_provider_declares_none() {
    let emulator = Emulator::with_iot();
    let template = "cc-iot-template-unchangeable";
    let desired = json!({
        "JobTemplateId": template,
        "Description": "a template nothing changes in place",
        "Document": "{\"operation\":\"noop\"}",
    });
    let identifier = emulator.provision(JOB_TEMPLATE, &desired).await;

    // Everything a job template deploys is settled when AWS IoT makes it — that service
    // publishes no call that changes one — so its provider declares no update handler and the
    // action is refused before any handler is asked.
    let (status, body) = emulator
        .update(JOB_TEMPLATE, &identifier, &inert_patch(), None)
        .await;
    assert_unsupported(
        status,
        &body,
        JOB_TEMPLATE,
        "UPDATE",
        "an update of a job template",
    );

    // ...and the template is still there, which is what makes the refusal about the ACTION
    // rather than about the resource.
    let model = emulator.properties(JOB_TEMPLATE, &identifier).await;
    assert_eq!(
        model["JobTemplateId"].as_str(),
        Some(template),
        "case \"a refused update\": expected the template to be untouched, got {model:?}"
    );
}
