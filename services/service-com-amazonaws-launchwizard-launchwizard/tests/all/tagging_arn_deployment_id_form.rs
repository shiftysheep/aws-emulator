// SPDX-License-Identifier: CC0-1.0

//! Cover for the BOUNDARY between the two refusals the shared tagging layer makes, driven
//! over HTTP through the same router the production emulator serves with.
//!
//! The rule under test: the three resource-tagging operations are served by the shared
//! tagging layer in front of this service, and that layer READS the `resourceArn` before
//! anything is looked up — so the FORM of the deployment id the ARN carries decides WHICH
//! refusal a call that names no stored deployment gets. An id in the form a `deploymentId`
//! is minted in (a hyphenated UUID: five hex groups laid out 8-4-4-4-12, RFC 4122 §3, the
//! form `GetDeployment` hands back and `state::is_deployment_id` accepts) makes the ARN
//! parseable, so the call reaches the lookup and is refused as an absent RESOURCE: HTTP
//! 404, wire code `NotFoundException`, the fixed sentence `Resource was not found`. An id
//! in any other form leaves the ARN unparseable, so the call never reaches the lookup and
//! is refused as a malformed REQUEST: HTTP 400, wire code `BadRequestException`, the fixed
//! sentence `Invalid input resource arn`. Neither code is this service's own modelled
//! `ResourceNotFoundException`/`ValidationException`, and neither message renders the id
//! the caller sent.
//!
//! The sibling suites span the operations, the payloads and the ARN's scope; this one
//! spans the one axis they fix — the id's FORM — because that is where the two refusals
//! meet. Every row is generated FROM the published 8-4-4-4-12 layout rather than written
//! out: each of its five groups appears at its own length (in form) and at one character
//! under and one over it (out of form), beside the hyphenation that layout fixes (none,
//! one too few, one too many, a trailing one), a group holding a character that is no hex
//! digit, the empty id, and an id the modelled `DeploymentId` itself admits
//! (`smithy_query(query="shape",shape="DeploymentId")`: `@length(min: 2, max: 128)` over
//! `@pattern("^[a-zA-Z0-9-]+$")`) that is not laid out as a UUID — which the layer refuses
//! as unparseable all the same, because the ARN is read by the tagging layer and not by
//! this service's own input validation.

use crate::harness::Harness;
use crate::resource_tagging::{deployment_arn, deployment_to_tag};
use crate::tagging_layer_invalid_arn::assert_bad_request;
use crate::tagging_layer_not_found::{
    assert_tagging_not_found, call, NOT_FOUND, TAGGING_OPERATIONS,
};

/// The group lengths of a UUID's canonical text form (RFC 4122 §3), which is the form a
/// `deploymentId` is minted in and therefore the form a deployment ARN's resource field
/// carries. Written out here rather than imported from the crate, so a row cannot agree
/// with a layout that is wrong.
const CANONICAL_GROUPS: [usize; 5] = [8, 4, 4, 4, 12];

/// An id laid out as `lengths` hyphen-separated groups of hex digits, the digits walking
/// `0123456789abcdef` so every row reads differently from the next and none of them is a
/// value this emulator ever minted.
fn hex_groups(lengths: &[usize]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut rendered = String::new();
    let mut taken = 0usize;
    for (index, length) in lengths.iter().enumerate() {
        if index > 0 {
            rendered.push('-');
        }
        for _ in 0..*length {
            rendered.push(DIGITS[taken % DIGITS.len()] as char);
            taken += 1;
        }
    }
    rendered
}

/// One row: a label, the deployment id the ARN carries, and whether that id is in the
/// form a minted `deploymentId` takes — which is what decides which of the two refusals
/// the call gets.
struct Form {
    case: String,
    id: String,
    in_form: bool,
}

/// Every id form the rule is asserted over, generated from [`CANONICAL_GROUPS`]: the
/// layout itself and each of its groups one character under and one over, then the
/// hyphenation the layout fixes, a non-hex character, the empty id, and a token the
/// modelled `DeploymentId` admits that is not a UUID at all.
fn id_forms() -> Vec<Form> {
    let canonical = hex_groups(&CANONICAL_GROUPS);
    let mut forms = vec![
        Form {
            case: "the canonical 8-4-4-4-12 layout".to_string(),
            id: canonical.clone(),
            in_form: true,
        },
        Form {
            case: "the canonical layout in upper-case hex".to_string(),
            id: canonical.to_uppercase(),
            in_form: true,
        },
        Form {
            case: "the canonical layout with its hyphens removed".to_string(),
            id: canonical.replace('-', ""),
            in_form: false,
        },
        Form {
            case: "the canonical layout with one hyphen removed".to_string(),
            id: canonical.replacen('-', "", 1),
            in_form: false,
        },
        Form {
            case: "the canonical layout with a trailing hyphen".to_string(),
            id: format!("{canonical}-"),
            in_form: false,
        },
        Form {
            case: "a sixth hex group".to_string(),
            id: hex_groups(&[8, 4, 4, 4, 12, 4]),
            in_form: false,
        },
        Form {
            case: "only four hex groups".to_string(),
            id: hex_groups(&[8, 4, 4, 12]),
            in_form: false,
        },
        Form {
            case: "a group holding a character that is no hex digit".to_string(),
            id: format!("{}z", &canonical[..canonical.len() - 1]),
            in_form: false,
        },
        Form {
            case: "no id at all".to_string(),
            id: String::new(),
            in_form: false,
        },
        Form {
            case: "a token the modelled DeploymentId admits but no UUID layout".to_string(),
            id: "lw-deployment-0001".to_string(),
            in_form: false,
        },
    ];

    // Each published group length, one character under it and one over: the layout is a
    // set of exact lengths, so every neighbour of every one of them is out of form.
    for group in 0..CANONICAL_GROUPS.len() {
        for (label, delta) in [("one character short", -1isize), ("one character long", 1)] {
            let mut lengths = CANONICAL_GROUPS;
            // Saturating only guards the arithmetic; no published length is 0 or 1, so
            // every row below really is the neighbour its label names.
            lengths[group] = lengths[group].saturating_add_signed(delta);
            forms.push(Form {
                case: format!("hex group {group} {label}"),
                id: hex_groups(&lengths),
                in_form: false,
            });
        }
    }
    forms
}

#[tokio::test]
async fn the_deployment_ids_form_decides_which_tagging_refusal_answers() {
    let harness = Harness::new();
    // A deployment exists throughout, so neither refusal below is about an empty store.
    let live = deployment_to_tag(&harness, "arn-id-form-neighbour").await;
    let payload = vec![("Owner".to_string(), "team".to_string())];

    for form in id_forms() {
        let arn = deployment_arn(&form.id);
        for operation in TAGGING_OPERATIONS {
            let case = format!("{operation} on {}", form.case);
            let reply = call(&harness, operation, &arn, &payload).await;
            if form.in_form {
                // Parseable, so the lookup ran and found nothing: the resource refusal.
                assert_tagging_not_found(&case, &reply, &form.id);
            } else {
                // Unparseable, so no lookup ran: the malformed-request refusal, which
                // must NOT be reported as a resource that is merely absent.
                assert_bad_request(&case, &reply, &form.id);
                assert_ne!(
                    reply.error_code.as_deref(),
                    Some(NOT_FOUND),
                    "case {case:?}: an id outside the deployment-id form is a malformed \
                     request, not an absent resource, got body {}",
                    reply.body
                );
            }
        }
    }

    // And the stored deployment, whose id IS in that form, is still served by all three
    // operations — so the two refusals above are answers to the ARN that was sent and not
    // to every call.
    let arn = deployment_arn(&live);
    for operation in TAGGING_OPERATIONS {
        let reply = call(&harness, operation, &arn, &payload).await;
        assert_eq!(
            reply.status, 200,
            "case {operation:?}: the deployment that exists must still be served, got {} \
             with body {}",
            reply.status, reply.body
        );
    }
}
