// SPDX-License-Identifier: CC0-1.0

//! The `StatusReason` a CONCLUDED template generation reports, end to end over the awsQuery
//! wire.
//!
//! The rule under test: once a generated template's `Status` is `COMPLETE`, every read of
//! that record reports `StatusReason` as the one fixed sentence the service words a concluded
//! generation with — the same sentence whichever call started the generation, however many
//! resources it covered and wherever those resources came from. The sentence has no variable
//! part, so it is written out here rather than read back from the constant the implementation
//! reports: a test that asserted the implementation's own constant would pass whatever that
//! constant said.
//!
//! The table spans the class the rule generalises over: the call that started the generation
//! (the create and the update), the number of resources the generation covered (none, one,
//! three), and where they came from (a base stack, the request's own list, both). Each row is
//! read back through `DescribeGeneratedTemplate` and through the summary
//! `ListGeneratedTemplates` reports, which are the two reads that carry the member.

use std::time::{Duration, Instant};

use service_com_amazonaws_cloudformation_cloudformation::state::generated_template as generated;
use smithy_server_runtime::MultiServiceRouter;

use crate::generated_templates::{
    create_generated_template, describe_generated_template, listed_members, ListedResource,
};
use crate::stack_lifecycle::{call, create_stack, list_members, member, router, xml_text};

/// The sentence a concluded generation's `StatusReason` carries, as the service words it.
/// Fixed text: `DescribeGeneratedTemplateOutput$StatusReason` is documented only as "the
/// reason for the current template generation status", and the reason a concluded generation
/// states is this one for every record.
const CONCLUDED_REASON: &str = "Template complete";

/// How long a poll waits for a generation to conclude before the row fails. Generous: the
/// conclusion is due on the clock, and this bounds nothing the rule is about.
const CONCLUSION_DEADLINE: Duration = Duration::from_secs(60);

/// How long between two looks at a resource whose transition is not due yet.
const BETWEEN_LOOKS: Duration = Duration::from_millis(25);

/// The terminal status a base stack's own create reaches, which a generation over that stack
/// waits for: the generation covers the resources the stack HOLDS.
const STACK_CREATED: &str = "CREATE_COMPLETE";

/// A base stack declaring one resource.
const ONE_RESOURCE: &str = r#"{"Resources":{"Topic":{"Type":"AWS::SNS::Topic"}}}"#;

/// A base stack declaring three resources of two types, so a row covers more than one.
const THREE_RESOURCES: &str = r#"{"Resources":{
    "Alpha":{"Type":"AWS::SNS::Topic"},
    "Beta":{"Type":"AWS::SNS::Topic"},
    "Bucket":{"Type":"AWS::S3::Bucket"}
}}"#;

/// One resource a request lists itself.
const LISTED_BUCKET: ListedResource = ListedResource {
    resource_type: "AWS::S3::Bucket",
    logical_resource_id: "ListedBucket",
    identifier_key: "BucketName",
    identifier_value: "a-listed-bucket",
};

/// One row: a generated template to create, whether a second generation is started over it,
/// and what that generation covers.
struct Row {
    case: &'static str,
    /// The base stack's template, or `None` for a record that names no base stack.
    template: Option<&'static str>,
    /// The resources the create lists itself.
    listed: &'static [ListedResource],
    /// Whether `UpdateGeneratedTemplate` starts a second generation over the record, which is
    /// the OTHER call a conclusion can come from.
    updated: bool,
}

/// The rows: the call that started the generation, how many resources it covered, and where
/// they came from.
const ROWS: &[Row] = &[
    Row {
        case: "a create-started generation covering no resource at all",
        template: None,
        listed: &[],
        updated: false,
    },
    Row {
        case: "a create-started generation covering one resource of a base stack",
        template: Some(ONE_RESOURCE),
        listed: &[],
        updated: false,
    },
    Row {
        case: "a create-started generation covering three resources of a base stack",
        template: Some(THREE_RESOURCES),
        listed: &[],
        updated: false,
    },
    Row {
        case: "a create-started generation covering a base stack's resource and a listed one",
        template: Some(ONE_RESOURCE),
        listed: &[LISTED_BUCKET],
        updated: false,
    },
    Row {
        case: "an update-started generation over a record of one listed resource",
        template: None,
        listed: &[LISTED_BUCKET],
        updated: true,
    },
    Row {
        case: "an update-started generation over a record of three base-stack resources",
        template: Some(THREE_RESOURCES),
        listed: &[],
        updated: true,
    },
];

/// Read the record until the generation it carries has concluded, answering the body of the
/// read that reported it.
///
/// The conclusion is due on the clock, so the poll waits for the CONDITION: it looks again
/// until the read reports `COMPLETE` or [`CONCLUSION_DEADLINE`] passes.
async fn read_the_concluded_generation(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
) -> String {
    let deadline = Instant::now() + CONCLUSION_DEADLINE;
    loop {
        let (status, body) = describe_generated_template(router, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeGeneratedTemplate answered {status} with {body}"
        );
        if xml_text(&body, "Status").as_deref() == Some(generated::status::COMPLETE) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the generation to conclude, last read {body}"
        );
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

/// Deploy the base stack a row's generation covers and look again until its create has
/// settled, so the generation is taken over the resources the stack holds.
///
/// Waits for the CONDITION rather than for a span, the same way
/// [`read_the_concluded_generation`] does.
async fn deploy_the_base_stack(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    template: &str,
) {
    let (status, body) = create_stack(router, name, template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack({name}) answered {status} with {body}"
    );
    let deadline = Instant::now() + CONCLUSION_DEADLINE;
    loop {
        let (status, body) = call(router, "DescribeStacks", &[member("StackName", name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks({name}) answered {status} with {body}"
        );
        if xml_text(&body, "StackStatus").as_deref() == Some(STACK_CREATED) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name:?} created, last read {body}"
        );
        tokio::time::sleep(BETWEEN_LOOKS).await;
    }
}

#[tokio::test]
async fn a_concluded_generation_reports_the_same_reason_whatever_it_covered() {
    let router = router();
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let name = format!("concluded-generation-{index}");
        let mut extra: Vec<(String, String)> = Vec::new();
        if let Some(template) = row.template {
            let stack = format!("concluded-generation-base-{index}");
            deploy_the_base_stack(&router, case, &stack, template).await;
            extra.push(member("StackName", &stack));
        }
        for (position, listed) in row.listed.iter().enumerate() {
            extra.extend(listed_members(position, listed));
        }
        let (status, body) = create_generated_template(&router, &name, &extra).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateGeneratedTemplate answered {status} with {body}"
        );
        // The first generation concludes before a second is started over the record, so the
        // reason an update-started row asserts is the UPDATE's conclusion and not the
        // create's.
        read_the_concluded_generation(&router, case, &name).await;
        if row.updated {
            let (status, body) = call(
                &router,
                "UpdateGeneratedTemplate",
                &[member("GeneratedTemplateName", &name)],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: UpdateGeneratedTemplate answered {status} with {body}"
            );
        }
        let described = read_the_concluded_generation(&router, case, &name).await;
        assert_eq!(
            xml_text(&described, "StatusReason").as_deref(),
            Some(CONCLUDED_REASON),
            "case {case:?}: expected the concluded generation's reason {CONCLUDED_REASON:?}, \
             got {described}"
        );

        // The same record's summary reports the same reason, so the two reads of the member
        // cannot disagree.
        let (status, listing) = call(&router, "ListGeneratedTemplates", &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListGeneratedTemplates answered {status} with {listing}"
        );
        let summary = list_members(&listing, "Summaries")
            .into_iter()
            .find(|entry| xml_text(entry, "GeneratedTemplateName").as_deref() == Some(&name))
            .unwrap_or_else(|| panic!("case {case:?}: expected {name:?} listed, got {listing}"));
        assert_eq!(
            xml_text(&summary, "StatusReason").as_deref(),
            Some(CONCLUDED_REASON),
            "case {case:?}: expected the summary to report the same reason \
             {CONCLUDED_REASON:?}, got {summary}"
        );
    }
}
