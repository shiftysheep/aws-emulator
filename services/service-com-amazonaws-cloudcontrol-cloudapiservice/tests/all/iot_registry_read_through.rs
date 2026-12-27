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
//! several), which patch operation changes them (`add`, `replace`, `remove`), how a job
//! template names the document it deploys (the document itself, or the S3 link to it) and
//! how many tags it carries (none, one, several).
//!
//! That a resource lives in the owning service's store is asserted through that service's own
//! ENUMERATION as well as through its single-resource read: a template this API provisioned
//! is one `iot:ListJobTemplates` reports, and one a `DeleteResource` removed is one it stops
//! reporting while the templates that delete did not name are still reported.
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

/// How a row names the job document its template deploys: the type's schema declares both
/// forms and the owning service's own create takes either ("The job document. Required if you
/// don't specify a value for documentSource" / "An S3 link, or S3 object URL, to the job
/// document").
#[derive(Debug, Clone, Copy)]
enum Document {
    /// The document itself.
    Inline(&'static str),
    /// The S3 link that names it instead.
    Source(&'static str),
}

impl Document {
    /// The resource-model property this form is carried as, the member the owning service's
    /// own API carries it as, and the value both carry.
    fn carried_as(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Inline(document) => ("Document", "document", document),
            Self::Source(source) => ("DocumentSource", "documentSource", source),
        }
    }
}

/// One row of the job-template table: how the template came into being, and what it carries.
struct TemplateCase {
    /// What this row is about.
    name: &'static str,
    /// Which API created the template.
    through: Through,
    /// What the job document does.
    description: &'static str,
    /// How the template names the document it deploys.
    document: Document,
    /// The tags the template carries.
    tags: &'static [(&'static str, &'static str)],
}

/// The template `template`, created the way `case` says: through the owning service's own
/// `iot:CreateJobTemplate` or through this service's `CreateResource`, naming the document in
/// whichever form the row takes and carrying the tags it carries.
///
/// The ONE place a row of either table is created, so what the two tables differ in is the
/// rows rather than how a row is driven.
async fn given_template(emulator: &Emulator, case: &TemplateCase, template: &str) {
    let name = case.name;
    let (property, member, value) = case.document.carried_as();
    match case.through {
        Through::OwningApi => {
            let mut body = json!({ "description": case.description, member: value });
            if !case.tags.is_empty() {
                body["tags"] = tag_list(case.tags);
            }
            emulator
                .iot_ok("PUT", &format!("/job-templates/{template}"), Some(&body))
                .await;
        }
        Through::CloudControl => {
            let mut desired = json!({
                "JobTemplateId": template,
                "Description": case.description,
                property: value,
            });
            if !case.tags.is_empty() {
                desired["Tags"] = tag_list(case.tags);
            }
            let identifier = emulator.provision(JOB_TEMPLATE, &desired).await;
            assert_eq!(
                identifier, template,
                "case {name:?}: expected the template's own id to identify it, got {identifier:?}"
            );
        }
    }
}

/// The tags the owning service's own TAG plane reports for `arn`, required to be answered: a
/// tag written through either API is one a client reads where it reads every other IoT
/// resource's tags.
async fn reported_tags(emulator: &Emulator, case: &str, arn: &str) -> Vec<(String, String)> {
    let (status, tagged) = emulator
        .iot("GET", &format!("/tags?resourceArn={arn}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: iot:ListTagsForResource expected HTTP 200 for {arn:?}, got {status} with \
         body {tagged:?}"
    );
    tagged["tags"]
        .as_array()
        .map(|entries| {
            entries
                .iter()
                .map(|tag| (text(tag, "Key"), text(tag, "Value")))
                .collect()
        })
        .unwrap_or_default()
}

/// The tag set a row carries, as a read of one reports it.
fn expected_tags(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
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
            document: Document::Inline("{\"operation\":\"noop\"}"),
            tags: &[("owner", "fleet-team"), ("stage", "prod")],
        },
        TemplateCase {
            name: "created through the owning API",
            through: Through::OwningApi,
            description: "a template the owning service created",
            document: Document::Inline("{\"operation\":\"reboot\"}"),
            tags: &[],
        },
    ];

    for (row, template_case) in rows.iter().enumerate() {
        let TemplateCase {
            name: case,
            description,
            document,
            tags,
            ..
        } = template_case;
        let template = format!("cc-iot-template-{row}");
        let (property, member, value) = document.carried_as();
        given_template(&emulator, template_case, &template).await;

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
                described[member].as_str(),
            ),
            (Some(template.as_str()), Some(*description), Some(value)),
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
            property: value,
        });
        if !tags.is_empty() {
            expected_model["Tags"] = tag_list(tags);
        }
        assert_eq!(
            model, expected_model,
            "case {case:?}: expected GetResource to report {expected_model:?}, got {model:?}"
        );
        // ...including the tags, which the owning service's own TAG plane reports for the
        // template's ARN.
        let arn = text(&described, "jobTemplateArn");
        let reported = reported_tags(&emulator, case, &arn).await;
        let wanted = expected_tags(tags);
        assert_eq!(
            reported, wanted,
            "case {case:?}: expected iot:ListTagsForResource to report {wanted:?} for {arn:?}, \
             got {reported:?}"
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

/// The entries `iot:ListJobTemplates` reports, in the order it reports them — the owning
/// service's OWN enumeration of its job-template store.
async fn listed_templates(emulator: &Emulator, case: &str) -> Vec<Value> {
    let (status, body) = emulator.iot("GET", "/job-templates", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: iot:ListJobTemplates expected HTTP 200, got {status} with body {body:?}"
    );
    body["jobTemplates"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The ids those entries name.
fn listed_ids(entries: &[Value]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| text(entry, "jobTemplateId"))
        .collect()
}

#[tokio::test]
async fn the_owning_service_enumerates_the_templates_whichever_api_created_them() {
    let emulator = Emulator::with_iot();
    // One row per provenance and per form the document takes, with the tag sets the rule
    // generalises over (none, one, several) — a template is a record of the OWNING service's
    // store whichever API created it, so every row has to be one that store enumerates.
    let rows = [
        TemplateCase {
            name: "provisioned through Cloud Control with an inline document and two tags",
            through: Through::CloudControl,
            description: "the rollout this template deploys",
            document: Document::Inline("{\"operation\":\"noop\"}"),
            tags: &[("owner", "fleet-team"), ("stage", "prod")],
        },
        TemplateCase {
            name: "provisioned through Cloud Control naming an S3 document source",
            through: Through::CloudControl,
            description: "a template whose document lives in Amazon S3",
            document: Document::Source("https://s3.amazonaws.com/documents/reboot.json"),
            tags: &[("owner", "fleet-team")],
        },
        TemplateCase {
            name: "created through the owning API with an inline document and no tags",
            through: Through::OwningApi,
            description: "a template the owning service created",
            document: Document::Inline("{\"operation\":\"reboot\"}"),
            tags: &[],
        },
        TemplateCase {
            name: "created through the owning API naming an S3 document source, one tag",
            through: Through::OwningApi,
            description: "a second template of that provenance",
            document: Document::Source("https://s3.amazonaws.com/documents/inspect.json"),
            tags: &[("stage", "dev")],
        },
    ];

    // Every row's template, with the id it answers to and the API it came into being
    // through, so the deletes below can act on the Cloud Control ones alone.
    let mut provisioned: Vec<(String, &TemplateCase)> = Vec::new();
    for (row, case) in rows.iter().enumerate() {
        let template = format!("cc-iot-inventory-{row}");
        given_template(&emulator, case, &template).await;
        provisioned.push((template, case));
    }

    // The owning service's OWN enumeration reports every one of them, in the id order its
    // store keys them by, and each entry carries what the create left in that store: the ARN
    // that service mints for the id and the description the model carried.
    let entries = listed_templates(&emulator, "the whole inventory").await;
    let listed = listed_ids(&entries);
    let mut expected: Vec<String> = provisioned
        .iter()
        .map(|(template, _)| template.clone())
        .collect();
    expected.sort();
    assert_eq!(
        listed, expected,
        "case \"the whole inventory\": expected iot:ListJobTemplates to report {expected:?} in \
         id order, got {entries:?}"
    );
    for (template, case) in &provisioned {
        let name = case.name;
        let entry = entries
            .iter()
            .find(|entry| text(entry, "jobTemplateId") == *template)
            .cloned()
            .unwrap_or(Value::Null);
        let described = emulator
            .iot_ok("GET", &format!("/job-templates/{template}"), None)
            .await;
        let arn = text(&described, "jobTemplateArn");
        assert!(
            arn.ends_with(&format!(":jobtemplate/{template}")),
            "case {name:?}: expected the owning service to hold an ARN naming the template, got \
             {arn:?}"
        );
        assert_eq!(
            (
                text(&entry, "jobTemplateArn"),
                text(&entry, "description"),
            ),
            (arn.clone(), case.description.to_string()),
            "case {name:?}: expected the listed entry to carry what the store holds for the \
             template, got {entry:?} against {described:?}"
        );
        // ...and the tags the row carries are the ones that service's own tag plane reports
        // for that ARN, whichever API wrote them.
        let reported = reported_tags(&emulator, name, &arn).await;
        let wanted = expected_tags(case.tags);
        assert_eq!(
            reported, wanted,
            "case {name:?}: expected iot:ListTagsForResource to report {wanted:?} for {arn:?}, \
             got {reported:?}"
        );
    }

    // ...and a Cloud Control delete removes the template from THAT store, so the owning
    // service's own enumeration stops reporting it while every template this delete did not
    // name is still reported.
    for (template, case) in provisioned
        .iter()
        .filter(|(_, case)| case.through == Through::CloudControl)
    {
        let name = case.name;
        emulator.delete_and_settle(JOB_TEMPLATE, template).await;
        let entries = listed_templates(&emulator, name).await;
        assert!(
            !listed_ids(&entries).contains(template),
            "case {name:?}: expected iot:ListJobTemplates to stop reporting the deleted \
             template {template:?}, got {entries:?}"
        );
    }
    let entries = listed_templates(&emulator, "what the deletes left").await;
    let mut remaining: Vec<String> = provisioned
        .iter()
        .filter(|(_, case)| case.through == Through::OwningApi)
        .map(|(template, _)| template.clone())
        .collect();
    remaining.sort();
    assert_eq!(
        listed_ids(&entries),
        remaining,
        "case \"what the deletes left\": expected iot:ListJobTemplates to report {remaining:?}, \
         got {entries:?}"
    );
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
