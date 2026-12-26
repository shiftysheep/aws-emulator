// SPDX-License-Identifier: CC0-1.0

//! The handoff to the service that OWNS a resource, as the resource's own event stream
//! reports it, end to end over the awsQuery wire.
//!
//! RULE: a resource that clears CloudFormation's own template gate — including the
//! resolution of every `{{resolve:…}}` dynamic reference its properties carry — is then
//! handed to the service that owns it, and that handoff is recorded as the SECOND event of
//! the resource's transition: a `CREATE_IN_PROGRESS` whose `ResourceStatusReason` is the
//! fixed text `Resource creation Initiated`, standing between the event that opened the
//! transition (which carries no reason) and the terminal one. The gate runs AHEAD of the
//! handoff and never instead of it, so a resource reported created is one the owning
//! service really holds — which is what a client waiting for that record to learn that
//! provisioning began reads, and what tells a template-level refusal apart from a
//! service-level failure.
//!
//! The rows differ along what the rule generalises over: the FORM of the reference
//! (`ssm-secure`, `ssm`, none at all), whether it carries a version selector, whether it is
//! the whole property value or sits inside a longer one, the property path it stands at (a
//! top-level one and a published nested one), and the resource type — and so the owning
//! service — carrying it. Every row reads the resource back out of that owning service, so
//! the record of the handoff is checked against the resource the handoff really made.
//!
//! The carriers, the templates they are declared with and the readers of the event stream
//! and of what each owning service holds are `dynamic_references.rs`'s, which drives the
//! same carriers through the resolution the gate performs ahead of this handoff.

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{
    resource_status, status, IN_PROGRESS_SUFFIX, RESOURCE_CREATION_INITIATED,
};

use crate::dynamic_references::{
    copy_parameter, db_identifier, master_username, parameter_value, put_parameter,
    resource_events, template, Carrier, CARRIER,
};
use crate::stack_lifecycle::{
    acknowledging_iam, create_stack, iam, router, settled_stack, xml_text,
};
use crate::stack_resources::{resources_of, wire_resources};

/// One row of the table.
struct Row<'a> {
    case: &'a str,
    /// The stack name, which also seeds every resource name the row deploys so rows cannot
    /// collide.
    stack: &'a str,
    /// The parameter the row writes before deploying — its `Type` and its value — for a row
    /// whose property names one.
    held: Option<(&'a str, &'a str)>,
    /// The property value the carrier declares, with `{name}` standing for the parameter the
    /// row wrote.
    property: &'a str,
    carrier: Carrier,
    /// What the service that OWNS the resource must report for it once the deployment has
    /// handed it over ([`held_by_the_owning_service`]), with `{physical}` standing for the
    /// identifier the stack itself reports for the logical resource.
    held_by_the_owner: &'a str,
}

/// The identifier the stack reports for `logical_id` — the physical instance the service
/// that owns the resource must hold it under.
async fn physical_id(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    logical_id: &str,
) -> String {
    let (code, body) = resources_of(router, stack).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources({stack}) must answer 200, got {code} {body}"
    );
    wire_resources(&body)
        .into_iter()
        .find(|resource| resource.logical_id.as_deref() == Some(logical_id))
        .and_then(|resource| resource.physical_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {stack} to report an instance for {logical_id}")
        })
}

/// What the service that OWNS the carrier reports for the resource the deployment handed it,
/// or `None` when it holds no such resource at all.
///
/// Amazon RDS answers the `MasterUsername` of the DB instance the stack declared (a password
/// is a value no read of either service reports back, which is the whole reason those are the
/// properties a secure reference is supported in), IAM the user name of the user the stack
/// reports under `physical`, and Parameter Store the value it holds.
async fn held_by_the_owning_service(
    router: &MultiServiceRouter,
    carrier: Carrier,
    stack: &str,
    physical: &str,
) -> Option<String> {
    match carrier {
        Carrier::DatabasePassword | Carrier::DatabaseUsername => {
            master_username(router, &db_identifier(stack)).await
        }
        Carrier::UserPassword => {
            let (code, body) = iam(router, "GetUser", &[("UserName", physical)]).await;
            if code != 200 {
                return None;
            }
            xml_text(&body, "UserName")
        }
        Carrier::ParameterValue => parameter_value(router, &copy_parameter(stack)).await,
    }
}

#[tokio::test]
async fn a_resource_handed_to_its_owning_service_reports_that_its_creation_was_initiated() {
    let rows: &[Row<'_>] = &[
        Row {
            case: "the recorded case: ssm-secure with a version selector on a DB instance's \
                   master password",
            stack: "handoff-secure-version",
            held: Some(("SecureString", "a-real-secret")),
            property: "{{resolve:ssm-secure:{name}:1}}",
            carrier: Carrier::DatabasePassword,
            held_by_the_owner: "probeadmin",
        },
        Row {
            case: "ssm-secure with no version selector on the same property",
            stack: "handoff-secure-latest",
            held: Some(("SecureString", "a-real-secret")),
            property: "{{resolve:ssm-secure:{name}}}",
            carrier: Carrier::DatabasePassword,
            held_by_the_owner: "probeadmin",
        },
        Row {
            case: "ssm-secure in a published NESTED property path, on another owning service",
            stack: "handoff-secure-nested",
            held: Some(("SecureString", "a-real-secret")),
            property: "{{resolve:ssm-secure:{name}}}",
            carrier: Carrier::UserPassword,
            held_by_the_owner: "{physical}",
        },
        Row {
            case: "a plain ssm reference, whose resolved value the owning service reports back",
            stack: "handoff-plain-username",
            held: Some(("String", "resolvedadmin")),
            property: "{{resolve:ssm:{name}}}",
            carrier: Carrier::DatabaseUsername,
            held_by_the_owner: "resolvedadmin",
        },
        Row {
            case: "a plain ssm reference INSIDE a longer value, on a third owning service",
            stack: "handoff-plain-embedded",
            held: Some(("String", "middle")),
            property: "head-{{resolve:ssm:{name}}}-tail",
            carrier: Carrier::ParameterValue,
            held_by_the_owner: "head-middle-tail",
        },
        Row {
            case: "a property carrying no reference at all is handed over the same way",
            stack: "handoff-no-reference",
            held: None,
            property: "an-example-master-password",
            carrier: Carrier::DatabasePassword,
            held_by_the_owner: "probeadmin",
        },
    ];

    for row in rows {
        let router = router();
        let name = format!("/{}/source", row.stack);
        if let Some((parameter_type, value)) = row.held {
            put_parameter(&router, row.case, &name, parameter_type, value).await;
        }
        let property = row.property.replace("{name}", &name);
        let (code, created) = create_stack(
            &router,
            row.stack,
            &template(row.carrier, &property, row.stack),
            // Acknowledged for every row, so the one declaring an IAM resource is accepted
            // and the others are unaffected.
            &acknowledging_iam(&[]),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {:?}: CreateStack must answer 200, got {code} {created}",
            row.case
        );
        let described = settled_stack(&router, row.case, row.stack).await;
        let reported = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reported,
            status::CREATE_COMPLETE,
            "case {:?}: expected the deployment to complete, got {reported:?} in {described}",
            row.case
        );

        // The resource's own transition, oldest first: the stream is answered "in reverse
        // chronological order", so the walk reads backwards from the answer.
        let mut events = resource_events(&router, row.stack, CARRIER).await;
        events.reverse();
        assert!(
            events.len() >= 3,
            "case {:?}: expected the resource's transition to be opened, initiated and ended, \
             got {events:?}",
            row.case
        );
        assert_eq!(
            events
                .first()
                .map(|(event_status, reason)| (event_status.as_str(), reason.as_str())),
            Some((resource_status::CREATE_IN_PROGRESS, "")),
            "case {:?}: expected the resource's transition to open with a reasonless {}, got \
             {events:?}",
            row.case,
            resource_status::CREATE_IN_PROGRESS
        );
        // The handoff itself: the SECOND event of the resource, which is what says the
        // deployment got past CloudFormation's own gate and asked the owning service for the
        // resource, rather than reporting one nothing was asked for.
        assert_eq!(
            events
                .get(1)
                .map(|(event_status, reason)| (event_status.as_str(), reason.as_str())),
            Some((
                resource_status::CREATE_IN_PROGRESS,
                RESOURCE_CREATION_INITIATED
            )),
            "case {:?}: expected the second event of {CARRIER} to be {} \
             {RESOURCE_CREATION_INITIATED:?}, got {events:?}",
            row.case,
            resource_status::CREATE_IN_PROGRESS
        );
        // Exactly one such record per create: the resource's creation was initiated once.
        assert_eq!(
            events
                .iter()
                .filter(|(_, reason)| reason == RESOURCE_CREATION_INITIATED)
                .count(),
            1,
            "case {:?}: expected exactly one initiating event for {CARRIER}, got {events:?}",
            row.case
        );
        // ...and the whole stream is ONE transition: its only terminal record is the last
        // one, so nothing a later transition of the same logical id recorded is being read
        // as part of this one.
        assert_eq!(
            events
                .iter()
                .filter(|(event_status, _)| !event_status.ends_with(IN_PROGRESS_SUFFIX))
                .count(),
            1,
            "case {:?}: expected {CARRIER} to report one transition, ended once, got \
             {events:?}",
            row.case
        );
        assert_eq!(
            events
                .last()
                .map(|(event_status, reason)| (event_status.as_str(), reason.as_str())),
            Some((resource_status::CREATE_COMPLETE, "")),
            "case {:?}: expected the resource's transition to end on a reasonless {}, got \
             {events:?}",
            row.case,
            resource_status::CREATE_COMPLETE
        );

        // ...and the resource the handoff reports really is in the service that owns it: the
        // record of an initiated create is backed by the create itself.
        let instance = physical_id(&router, row.case, row.stack, CARRIER).await;
        let expected = row.held_by_the_owner.replace("{physical}", &instance);
        let held = held_by_the_owning_service(&router, row.carrier, row.stack, &instance).await;
        assert_eq!(
            held.as_deref(),
            Some(expected.as_str()),
            "case {:?}: expected the owning service to hold the resource as {expected:?}, got \
             {held:?}",
            row.case
        );
    }
}
