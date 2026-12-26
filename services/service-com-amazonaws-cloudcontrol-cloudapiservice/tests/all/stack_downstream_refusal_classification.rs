// SPDX-License-Identifier: CC0-1.0

//! WHICH `HandlerErrorCode` a resource operation on a type the OWNING service provisions
//! through an API of its own reports a refusal under, and what the diagnostic beside it
//! carries.
//!
//! The rule every case here holds the service to: **a refusal the owning service answered the
//! handler's own call with is reported under the verdict the error CLASS that service's model
//! declares for the answer — and under `GeneralServiceException`, "the downstream service
//! generated an error that doesn't map to any other handler error code"
//! (`smithy_query(query="doc",shape="GeneralServiceException")`), when that model declares no
//! error shape for the code it answered at all — with that service's own sentence as the
//! diagnostic, followed by the clause the handler's client states around the call it relayed;
//! `InvalidRequest`, "invalid input from the user has generated a generic exception"
//! (`smithy_query(query="doc",shape="InvalidRequestException")`), stays the verdict for a
//! fault the handler itself judges in the resource model against what the type's schema
//! publishes, stated in the handler's own sentence alone.**
//!
//! `AWS::CloudFormation::Stack` is the type the cases drive, because CloudFormation answers
//! the calls its handler makes — `CreateStack`, `UpdateStack` — with `ValidationError`, a code
//! none of those operations' modelled errors declare
//! (`smithy_query(query="operation",operation="CreateStack,UpdateStack")` lists
//! `AlreadyExistsException`, `InsufficientCapabilitiesException`, `LimitExceededException` and
//! `TokenAlreadyExistsException`), while the same handler judges a fault in the model itself
//! without calling anything.
//!
//! The rows differ along what the rule generalises over: which operation the refusal arises on
//! (a create, a patch), what the owning service refused (a template declaring types it does not
//! recognise, with one such type and with two; a request naming no template source at all) and
//! who judged the fault (that service, or the handler). The sentence a relayed row expects is
//! never written out here: it is pinned in the same run by asking CloudFormation itself to
//! validate the same template body.
//!
//! `owning_service_failure_classification` holds the same rule for the types whose resources
//! live in another service's STORE, so what the two suites assert together is WHO judged the
//! call rather than anything about one owning service.
//!
//! The two cases after the table are the other half of the same reading of an owning service's
//! answer: a property that service's own UPDATE declares no member for is applied by the call
//! that does carry it, so a patch of it takes effect even when the deployment beside it is
//! refused; and an update that service answers would deploy NOTHING is the update being asked
//! for — the resource already is what the model states — rather than a refusal of it.

use serde_json::{json, Value};

use super::cloudformation_stack_provisioning::{
    desired_state, provision, stack_status, terminal, ungated_template, CREATE_COMPLETE, STACK,
};
use super::emulator::{element, progress, text, Emulator, STATUS_FAILED};

/// The handler code for an error the OWNING service raised that this type's handler maps to
/// no other verdict.
const DOWNSTREAM: &str = "GeneralServiceException";

/// The handler code for a fault the handler itself judges in the resource model.
const MODEL_FAULT: &str = "InvalidRequest";

/// The property whose value CloudFormation's own update takes no member for, so that the
/// handler has to apply it with the call that does.
const PROTECTION: &str = "EnableTerminationProtection";

/// The template the stack is deployed from, by value.
const TEMPLATE_BODY: &str = "TemplateBody";

/// The parameter the stack of the round-trip case declares, so that a patch of it is a
/// deployment the owning service has something to do.
const SIZE: &str = "Size";

/// How the clause naming the relayed call OPENS: the service that answered and the status it
/// answered with, before that call's own request id.
///
/// `ValidationError` is HTTP 400 and CloudFormation is the service this type's handler calls,
/// so both are fixed for every row; the request id after them belongs to the relayed call and
/// is a per-run value, so no case states one.
const RELAYED_HEAD: &str = " (Service: CloudFormation, Status Code: 400, Request ID: ";

/// ...and how it ENDS: the attempts the relayed call took, which for a refusal of the caller's
/// own input is the one attempt that came back refused.
const RELAYED_TAIL: &str = ") (SDK Attempt Count: 1)";

/// A resource type no registry of this emulator declares, which is what makes a template
/// declaring it one CloudFormation will not deploy. Neither is the type the issue cited.
const UNKNOWN_TYPE: &str = "AWS::Imaginary::Widget";

/// A second one, for the row whose template declares more than one.
const OTHER_UNKNOWN_TYPE: &str = "AWS::Fictional::Gadget";

/// A template whose resources declare `types`, one resource each — the shape of body whose
/// types CloudFormation holds to its own registry before it deploys anything.
fn template_declaring(types: &[&str]) -> String {
    let resources: Value = Value::Object(
        types
            .iter()
            .enumerate()
            .map(|(index, declared)| (format!("Resource{index}"), json!({ "Type": declared })))
            .collect(),
    );
    json!({ "Resources": resources }).to_string()
}

/// What CloudFormation itself answers about `body`, asked of that service's own
/// `ValidateTemplate` in the SAME run: the error code it names and the sentence it words.
///
/// A relayed row pins its expected sentence from here rather than writing one out, so what the
/// case asserts is that the handler carries the owning service's own wording through.
async fn validated_refusal(emulator: &Emulator, case: &str, body: &str) -> String {
    let (status, answered) = emulator
        .cfn("ValidateTemplate", &[("TemplateBody", body)])
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected CloudFormation to refuse the template, got {status} with body \
         {answered}"
    );
    assert_eq!(
        element(&answered, "Code"),
        "ValidationError",
        "case {case:?}: expected that service's own refusal of the body, got {answered}"
    );
    let sentence = element(&answered, "Message");
    assert!(
        !sentence.is_empty(),
        "case {case:?}: expected CloudFormation to word a refusal, got {answered}"
    );
    sentence
}

/// Hold `diagnostic` to the owning service's own `sentence` inside the clause naming the
/// relayed call: that sentence verbatim, then which service answered, with what status and
/// under which request id, then the attempts the call took.
fn assert_relayed(case: &str, diagnostic: &str, sentence: &str) {
    let head = format!("{sentence}{RELAYED_HEAD}");
    assert!(
        diagnostic.starts_with(&head),
        "case {case:?}: expected the diagnostic to open {head:?}, got {diagnostic:?}"
    );
    assert!(
        diagnostic.ends_with(RELAYED_TAIL),
        "case {case:?}: expected the diagnostic to end {RELAYED_TAIL:?}, got {diagnostic:?}"
    );
    let request_id = diagnostic
        .strip_prefix(&head)
        .and_then(|rest| rest.strip_suffix(RELAYED_TAIL))
        .unwrap_or_default();
    assert!(
        !request_id.is_empty(),
        "case {case:?}: expected the clause to name the relayed call's own request id, got \
         {diagnostic:?}"
    );
}

/// What a row expects the terminal event's `StatusMessage` to carry.
enum Diagnosis {
    /// The owning service's own refusal of this template BODY, pinned in the same run by
    /// asking that service to validate it, inside the clause naming the relayed call.
    RelayedValidation(String),
    /// The owning service's own fixed sentence for the refusal, inside the same clause.
    Relayed(&'static str),
    /// The handler's own sentence, whole — a fault it judged itself, so there is no relayed
    /// call to name.
    Handler(&'static str),
}

/// How a row's request addresses the type.
enum Request {
    /// A `CreateResource` carrying this desired state.
    Create(Value),
    /// An `UpdateResource` carrying this patch, against the stack the case provisioned.
    Patch(Value),
}

/// One row of the classification table.
struct Case {
    case: &'static str,
    makes: Request,
    /// The `HandlerErrorCode` the terminal `ProgressEvent` must report.
    code: &'static str,
    diagnosis: Diagnosis,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a create whose template declares a type CloudFormation does not recognise",
            makes: Request::Create(desired_state(
                "cc-class-one-unknown",
                &template_declaring(&[UNKNOWN_TYPE]),
            )),
            code: DOWNSTREAM,
            diagnosis: Diagnosis::RelayedValidation(template_declaring(&[UNKNOWN_TYPE])),
        },
        Case {
            case: "a create whose template declares two of them",
            makes: Request::Create(desired_state(
                "cc-class-two-unknown",
                &template_declaring(&[UNKNOWN_TYPE, OTHER_UNKNOWN_TYPE]),
            )),
            code: DOWNSTREAM,
            diagnosis: Diagnosis::RelayedValidation(template_declaring(&[
                UNKNOWN_TYPE,
                OTHER_UNKNOWN_TYPE,
            ])),
        },
        Case {
            case: "a create naming no source for a template at all",
            makes: Request::Create(json!({ "StackName": "cc-class-no-template" })),
            code: DOWNSTREAM,
            // That service's own sentence for a create that submits no template.
            diagnosis: Diagnosis::Relayed("Either Template URL or Template Body must be specified."),
        },
        Case {
            case: "a patch deploying a template CloudFormation does not recognise the types of",
            makes: Request::Patch(json!([{
                "op": "replace",
                "path": "/TemplateBody",
                "value": template_declaring(&[OTHER_UNKNOWN_TYPE]),
            }])),
            code: DOWNSTREAM,
            diagnosis: Diagnosis::RelayedValidation(template_declaring(&[OTHER_UNKNOWN_TYPE])),
        },
        Case {
            case: "a create naming a property the type does not declare",
            makes: Request::Create(json!({
                "StackName": "cc-class-undeclared",
                "TemplateBody": "{}",
                "Rubbish": "no such property",
            })),
            code: MODEL_FAULT,
            diagnosis: Diagnosis::Handler(
                "Rubbish is not a property of AWS::CloudFormation::Stack",
            ),
        },
        Case {
            case: "a patch asking for a property value of the wrong JSON type",
            makes: Request::Patch(json!([{
                "op": "add",
                "path": "/TimeoutInMinutes",
                "value": "thirty",
            }])),
            code: MODEL_FAULT,
            diagnosis: Diagnosis::Handler("TimeoutInMinutes must be a number"),
        },
    ]
}

#[tokio::test]
async fn a_refusal_is_reported_under_the_verdict_of_whoever_judged_the_call() {
    let emulator = Emulator::with_cloudformation();
    // One live stack for the rows that PATCH: every patch below is refused, so the stack is
    // the same resource for each of them.
    let patched = provision(
        "the stack the patches address",
        &emulator,
        &desired_state("cc-class-patched", &ungated_template(&[])),
    )
    .await;

    for row in cases() {
        let case = row.case;
        let accepted = match &row.makes {
            Request::Create(desired) => emulator.create_ok(STACK, desired, None).await,
            Request::Patch(patch) => {
                let (status, body) = emulator.update(STACK, &patched, patch, None).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the patch to be accepted, got {status} with body \
                     {body:?}"
                );
                progress(&body)
            }
        };
        let failed = terminal(case, &emulator, &text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&failed, "OperationStatus"),
            STATUS_FAILED,
            "case {case:?}: expected the request to fail, got {failed:?}"
        );
        assert_eq!(
            text(&failed, "ErrorCode"),
            row.code,
            "case {case:?}: expected the {:?} handler verdict, got {failed:?}",
            row.code
        );
        let diagnostic = text(&failed, "StatusMessage");
        match row.diagnosis {
            Diagnosis::RelayedValidation(body) => {
                let sentence = validated_refusal(&emulator, case, &body).await;
                assert_relayed(case, &diagnostic, &sentence);
            }
            Diagnosis::Relayed(sentence) => assert_relayed(case, &diagnostic, sentence),
            Diagnosis::Handler(sentence) => {
                assert_eq!(
                    diagnostic, sentence,
                    "case {case:?}: expected the handler's own sentence, got {failed:?}"
                );
                assert!(
                    !diagnostic.contains(RELAYED_HEAD),
                    "case {case:?}: expected no relayed call to be named, got {diagnostic:?}"
                );
            }
        }
    }

    // ...and the stack the patches addressed is as it was: a refused patch deploys nothing.
    let reported = stack_status(&emulator, &patched).await;
    assert_eq!(
        reported, CREATE_COMPLETE,
        "expected the refused patches to leave the stack alone, got {reported:?}"
    );
}

#[tokio::test]
async fn a_patch_the_owning_service_refuses_keeps_what_the_same_patch_already_applied() {
    let case = "a patch that turns protection on and deploys a template CloudFormation refuses";
    let emulator = Emulator::with_cloudformation();
    let identifier = provision(
        case,
        &emulator,
        &desired_state("cc-class-mixed", &ungated_template(&[])),
    )
    .await;
    let before = emulator.properties(STACK, &identifier).await;
    assert_eq!(
        before[PROTECTION],
        json!(false),
        "case {case:?}: expected the stack to start unprotected, got {before:?}"
    );

    let body = template_declaring(&[UNKNOWN_TYPE]);
    let patch = json!([
        { "op": "replace", "path": "/EnableTerminationProtection", "value": true },
        { "op": "replace", "path": "/TemplateBody", "value": body },
    ]);
    let (status, accepted) = emulator.update(STACK, &identifier, &patch, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the patch to be accepted, got {status} with body {accepted:?}"
    );
    let failed = terminal(case, &emulator, &text(&progress(&accepted), "RequestToken")).await;
    assert_eq!(
        (
            text(&failed, "OperationStatus"),
            text(&failed, "ErrorCode"),
            text(&failed, "Operation"),
        ),
        (
            STATUS_FAILED.to_string(),
            DOWNSTREAM.to_string(),
            "UPDATE".to_string(),
        ),
        "case {case:?}: expected the update to fail with the downstream verdict, got {failed:?}"
    );
    let sentence = validated_refusal(&emulator, case, &body).await;
    assert_relayed(case, &text(&failed, "StatusMessage"), &sentence);

    // The template the update would have deployed was refused, so the stack keeps the one it
    // had — and keeps the protection the SAME patch had already applied through the call that
    // carries it, which is a change of its own rather than part of the deployment.
    let after = emulator.properties(STACK, &identifier).await;
    assert_eq!(
        after[PROTECTION],
        json!(true),
        "case {case:?}: expected the applied protection to survive the refused deployment, got \
         {after:?}"
    );
    assert_eq!(
        after[TEMPLATE_BODY], before[TEMPLATE_BODY],
        "case {case:?}: expected the stack to keep the template it had, got {after:?}"
    );
    let reported = stack_status(&emulator, &identifier).await;
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: expected the stack to keep its own status, got {reported:?}"
    );
    let described = emulator
        .cfn_ok("DescribeStacks", &[("StackName", &identifier)])
        .await;
    assert_eq!(
        element(&described, PROTECTION),
        "true",
        "case {case:?}: expected CloudFormation's own read to report the protection, got \
         {described}"
    );
}

#[tokio::test]
async fn a_patch_of_termination_protection_is_applied_where_the_stack_lives() {
    let emulator = Emulator::with_cloudformation();
    // The stack the patches address carries a parameter, so a row can ask for a deployment
    // beside the protection as well as for the protection alone.
    let mut desired = desired_state("cc-class-protection", &ungated_template(&[SIZE]));
    desired["Parameters"] = json!({ SIZE: "small" });
    let identifier = provision("the stack whose protection is patched", &emulator, &desired).await;

    // The rows differ along the value the patch asks for, in both directions, and along whether
    // the same patch asks for a deployment too: the property is one CloudFormation's own update
    // declares no member for, so a patch of it ALONE leaves that update nothing to deploy — which
    // is the update being asked for and not a refusal of it. What proves the value was applied
    // is the owning service's own read reporting it.
    for (case, wanted, size) in [
        ("protection turned on by a patch that deploys nothing else", true, None),
        ("protection lifted by a patch that deploys nothing else", false, None),
        ("protection turned on beside a deployment", true, Some("medium")),
        ("protection lifted beside a deployment", false, Some("large")),
    ] {
        let mut operations = vec![json!({
            "op": "replace",
            "path": "/EnableTerminationProtection",
            "value": wanted,
        })];
        if let Some(size) = size {
            operations.push(json!({
                "op": "replace",
                "path": format!("/Parameters/{SIZE}"),
                "value": size,
            }));
        }
        let patch = Value::Array(operations);
        let settled = emulator.update_and_settle(STACK, &identifier, &patch).await;
        assert_eq!(
            text(&settled, "Identifier"),
            identifier,
            "case {case:?}: expected the patch to address the same stack, got {settled:?}"
        );
        let after = emulator.properties(STACK, &identifier).await;
        assert_eq!(
            after[PROTECTION],
            json!(wanted),
            "case {case:?}: expected the model to round-trip the patched value, got {after:?}"
        );
        if let Some(size) = size {
            assert_eq!(
                after["Parameters"][SIZE],
                json!(size),
                "case {case:?}: expected the same patch's deployment to have been made, got \
                 {after:?}"
            );
        }
        let described = emulator
            .cfn_ok("DescribeStacks", &[("StackName", &identifier)])
            .await;
        assert_eq!(
            element(&described, PROTECTION),
            wanted.to_string(),
            "case {case:?}: expected CloudFormation's own read to report it, got {described}"
        );
    }

    // And a patch that re-states the model the read reported asks for nothing at all, which is
    // the same answer: the resource is already what it states.
    let held = emulator.properties(STACK, &identifier).await;
    let patch = json!([{
        "op": "replace",
        "path": format!("/Parameters/{SIZE}"),
        "value": held["Parameters"][SIZE],
    }]);
    let settled = emulator.update_and_settle(STACK, &identifier, &patch).await;
    assert_eq!(
        text(&settled, "Identifier"),
        identifier,
        "a patch that changes nothing: expected it to settle on the same stack, got {settled:?}"
    );
    let after = emulator.properties(STACK, &identifier).await;
    assert_eq!(
        after, held,
        "a patch that changes nothing: expected the resource to be as it was, got {after:?}"
    );
}
