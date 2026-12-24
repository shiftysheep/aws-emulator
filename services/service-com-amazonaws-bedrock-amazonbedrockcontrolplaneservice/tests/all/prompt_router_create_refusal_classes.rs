// SPDX-License-Identifier: CC0-1.0

//! Which CLASS and which SENTENCE a refused `CreatePromptRouter` reports, and which fault
//! settles it.
//!
//! RULE under test, asserted over a SET of refused creates rather than over one request: a
//! refused create is answered 400 in the modelled error class the fault it SETTLED belongs to,
//! with that fault's own sentence — a value the service cannot READ is a value this service
//! cannot take, so it is reported as `ValidationException` in its own requirement; a create
//! asking for a router of its own under a `promptRouterName` another LIVE router of the
//! account and region holds submits a name it cannot have, so it too is
//! `ValidationException`, in the sentence naming that name; a create RE-SUBMITTING the router
//! that holds the name asks for a resource that exists, so it is `ConflictException` in the
//! already-exists sentence naming the name asked for and the id of the router holding it; and
//! a `tags`
//! list longer than one resource may hold is the tag quota rather
//! than a value, so it is reported as `TooManyTagsException` in this service's one sentence
//! for a request list past that bound. A fault the service settles in the REQUEST is settled
//! first — a request whose parameters the service cannot read or whose tag list no resource
//! can carry never reaches the router the name would collide with — so a create carrying such
//! a fault beside a taken name reports that fault's SENTENCE and never an already-exists one.
//! Whichever class it is, the refusal writes nothing: the router holding the name reports
//! exactly what it was created with, and no refused create leaves a router behind.
//!
//! Grounding: `smithy_query(query="operation",operation="CreatePromptRouter")` declares
//! `ValidationException` ("Input validation failed. Check your request parameters and retry
//! the request."), `ConflictException` ("Error occurred because of a conflict while
//! performing an operation") and `TooManyTagsException` ("The request contains more tags than
//! can be associated with a resource (50 tags per resource)") all with `@httpError 400`;
//! `promptRouterName` is documented "The name must be unique within your Amazon Web Services
//! account in the current region"
//! (`smithy_query(query="doc",shape="CreatePromptRouterRequest",member="promptRouterName")`),
//! which is the uniqueness a second create breaks. `tags` is modelled `TagList`
//! `@length(0..200)`, so a list past the 50 one resource may hold is admitted at the boundary
//! and refused here.
//!
//! The crate's collision suite ([`crate::prompt_router_name_collision_is_a_conflict`]) holds
//! that refusal over the shape of the NAME, and [`crate::prompt_routers`] holds the value
//! refusals over the routing criteria's whole modelled range, and
//! [`crate::tag_quota_refusal_wording`] holds the tag-quota sentence over the resource families
//! that earn it; what is held HERE is that the faults are not interchangeable — each keeps its
//! own class and its own sentence, including when ONE create carries two, which is how a
//! collision reported in the wrong class or sentence slips through. The rows are one per fault,
//! one per combination and one on the quota's bound, no more, because this crate's single
//! integration-test target has to stay inside the link budget.
//!
//! The requests go through `crate::support` — the ONE harness every suite in this crate
//! drives the emulator with.

use serde_json::{json, Value};

// The sentence Amazon Bedrock answers for a name another prompt router already holds is read
// from the suite that owns that wording rather than restated here.
use crate::prompt_router_name_collision_is_a_conflict::{
    already_exists, name_already_taken, RESUBMITTED_ROUTER_CLASS, TAKEN_NAME_CLASS,
};
use crate::support::{emulator, label, Emulator};
// The tag quota and the sentence a request list past it earns are read from the suite that
// owns them, so every suite asserting that refusal asserts the one bound and the one sentence.
use crate::tagging::{numbered_tags, owned_tag_list, request_list_sentence, MAX_TAGS};

/// Foundation-model ARNs `PromptRouterTargetModel$modelArn` admits
/// (`smithy_query(query="shape",shape="PromptRouterTargetModel")`).
const MODEL_ARNS: &[&str] = &[
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-pro-v1:0",
    "arn:aws:bedrock:us-west-2::foundation-model/amazon.nova-lite-v1:0",
];

/// The name the router every collision row runs into holds, in a form `PromptRouterName`
/// admits (length 1..64, pattern `^([0-9a-zA-Z][ _-]?)+$`).
const HELD: &str = "class routing router";

/// A `routingCriteria.responseQualityDifference` the service reads: a multiple of the step it
/// accepts inside the modelled `@range(0..100)`.
const READABLE_QUALITY: f64 = 5.0;

/// One the service does not: a value inside that range which is not such a multiple.
const UNREADABLE_QUALITY: f64 = 2.5;

/// The sentence a create carrying no target model is refused in: the member documents "At
/// least one model must be specified"
/// (`smithy_query(query="doc",shape="CreatePromptRouterRequest",member="models")`).
const EMPTY_MODELS_MESSAGE: &str = "At least one model must be specified in models";

/// The sentence a `responseQualityDifference` the service cannot read is refused in, naming
/// the step the accepted values are multiples of.
fn quality_step_message() -> String {
    format!(
        "Response quality difference must be a value multiple of {}",
        service_com_amazonaws_bedrock_amazonbedrockcontrolplaneservice::state::RESPONSE_QUALITY_DIFFERENCE_STEP
    )
}

/// The fault a row carries, of the ones this operation refuses a well-formed create for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The `routingCriteria.responseQualityDifference` is not one the service reads.
    QualityStep,
    /// The create carries no target model at all.
    EmptyModels,
    /// The create's own `tags` list is longer than one resource may hold.
    TagQuota,
    /// Every value is readable, the name is one another live router holds, and every other
    /// member is that router's: the create re-submits the router that exists.
    ResubmittedRouter,
    /// Every value is readable and the name is one another live router holds, but the create
    /// asks for a router of its own under it.
    TakenName,
}

impl Fault {
    /// The modelled error class this fault is settled in: the tag quota is the bound
    /// `TooManyTagsException` itself documents, a value this service cannot take — a criteria
    /// it cannot read, a missing target model, a name another router of the account and region
    /// holds — is the validation class, and a create re-submitting the router that holds the
    /// name is the resource-state conflict with that router.
    fn class(self) -> &'static str {
        match self {
            Fault::TagQuota => "TooManyTagsException",
            Fault::ResubmittedRouter => RESUBMITTED_ROUTER_CLASS,
            Fault::TakenName | Fault::QualityStep | Fault::EmptyModels => TAKEN_NAME_CLASS,
        }
    }
}

/// One refused create: the fault (or faults) it carries, and the sentence that fault belongs
/// to.
struct Row {
    /// The fault, or the combination of faults, as the assertions name it.
    case: &'static str,
    /// Whether the create asks for the name the holder already has.
    held_name: bool,
    /// The `responseQualityDifference` the create carries.
    quality_difference: f64,
    /// Whether the create carries a target model at all — `PromptRouterTargetModels`
    /// declares no `@length`, and the member documents "At least one model must be
    /// specified".
    carries_a_model: bool,
    /// How many tags the create's own `tags` list carries; `None` leaves the optional member
    /// out altogether.
    tags: Option<usize>,
    /// The fault the refusal must report, which for a create carrying two is the one
    /// settled first.
    reported: Fault,
}

/// A create body carrying only the required members, plus the optional `tags` list when the
/// row asks for one.
fn create_body(
    name: &str,
    quality_difference: f64,
    carries_a_model: bool,
    tags: Option<usize>,
) -> Value {
    let models = if carries_a_model {
        json!([{ "modelArn": MODEL_ARNS[0] }])
    } else {
        json!([])
    };
    let mut body = json!({
        "promptRouterName": name,
        "models": models,
        "fallbackModel": { "modelArn": MODEL_ARNS[1] },
        "routingCriteria": { "responseQualityDifference": quality_difference },
    });
    if let Some(count) = tags {
        body["tags"] = owned_tag_list(&numbered_tags(0, count));
    }
    body
}

async fn create(emu: &Emulator, body: Value) -> crate::support::Reply {
    emu.call("POST", "/prompt-routers", Some(body)).await
}

async fn get(emu: &Emulator, arn: &str) -> crate::support::Reply {
    emu.call("GET", &format!("/prompt-routers/{}", label(arn)), None)
        .await
}

/// The ARNs `ListPromptRouters` reports for the routers this account created (`type=custom`,
/// the other member of `PromptRouterType`).
async fn custom_arns(emu: &Emulator) -> Vec<String> {
    let reply = emu.call("GET", "/prompt-routers?type=custom", None).await;
    assert_eq!(
        reply.status, 200,
        "ListPromptRouters(type=custom) must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply
        .get("promptRouterSummaries")
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "promptRouterSummaries must be a present array, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|summary| {
            summary
                .get("promptRouterArn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn each_refused_create_is_answered_in_the_class_and_sentence_its_fault_belongs_to() {
    // One row per fault the operation refuses a well-formed create for — including the one
    // settled in a class of its own — then one per combination of a request fault with the
    // collision: the rows that say which fault is reported when a request carries both.
    let rows = [
        Row {
            case: "a value the step does not admit",
            held_name: false,
            quality_difference: UNREADABLE_QUALITY,
            carries_a_model: true,
            tags: None,
            reported: Fault::QualityStep,
        },
        Row {
            case: "no target model at all",
            held_name: false,
            quality_difference: READABLE_QUALITY,
            carries_a_model: false,
            tags: None,
            reported: Fault::EmptyModels,
        },
        Row {
            case: "a tags list one past what a resource may carry",
            held_name: false,
            quality_difference: READABLE_QUALITY,
            carries_a_model: true,
            tags: Some(MAX_TAGS + 1),
            reported: Fault::TagQuota,
        },
        Row {
            case: "a name another live router holds, re-submitting that router",
            held_name: true,
            quality_difference: READABLE_QUALITY,
            carries_a_model: true,
            tags: None,
            reported: Fault::ResubmittedRouter,
        },
        Row {
            case: "a held name beside a value the step does not admit",
            held_name: true,
            quality_difference: UNREADABLE_QUALITY,
            carries_a_model: true,
            tags: None,
            reported: Fault::QualityStep,
        },
        Row {
            case: "a held name beside an empty model list",
            held_name: true,
            quality_difference: READABLE_QUALITY,
            carries_a_model: false,
            tags: None,
            reported: Fault::EmptyModels,
        },
        Row {
            case: "a held name beside a tags list past the bound",
            held_name: true,
            quality_difference: READABLE_QUALITY,
            carries_a_model: true,
            tags: Some(MAX_TAGS * 2),
            reported: Fault::TagQuota,
        },
        Row {
            // The row that bounds the quota refusal: a list exactly AT the bound is one a
            // resource may carry, so what is left is the name — and since the holder carries
            // no tags, the create asks for a router of its own under it.
            case: "a held name beside a tags list exactly at the bound",
            held_name: true,
            quality_difference: READABLE_QUALITY,
            carries_a_model: true,
            tags: Some(MAX_TAGS),
            reported: Fault::TakenName,
        },
    ];

    let emu = emulator();
    let holder = create(&emu, create_body(HELD, READABLE_QUALITY, true, None)).await;
    assert_eq!(
        holder.status, 200,
        "the create holding {HELD:?} must be admitted, got {} {:?}",
        holder.status, holder.body
    );
    let held_arn = holder.text("promptRouterArn");
    let before = get(&emu, &held_arn).await;
    assert_eq!(
        before.status, 200,
        "the router holding {HELD:?} must be readable, got {} {:?}",
        before.status, before.body
    );

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = if row.held_name {
            HELD.to_string()
        } else {
            format!("fresh class router {index}")
        };

        let reply = create(
            &emu,
            create_body(
                &name,
                row.quality_difference,
                row.carries_a_model,
                row.tags,
            ),
        )
        .await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: the create must be refused, got {} {:?}",
            reply.status, reply.body
        );
        // The class is the one the fault that was settled belongs to: the tag quota is the
        // bound `TooManyTagsException` documents, and every value this service cannot take is
        // the validation class the recorded answers carry.
        let expected_class = row.reported.class();
        assert_eq!(
            reply.error.as_deref(),
            Some(expected_class),
            "case {case:?}: the refusal belongs to {expected_class}, got {:?} in {:?}",
            reply.error,
            reply.body
        );

        // What tells the faults apart inside one class is the SENTENCE: only a create the
        // service can read end to end reports the taken name, so a create carrying a request
        // fault as well states that fault's own requirement instead.
        let expected_message = match row.reported {
            Fault::QualityStep => quality_step_message(),
            Fault::EmptyModels => EMPTY_MODELS_MESSAGE.to_string(),
            Fault::TagQuota => request_list_sentence(),
            Fault::ResubmittedRouter => already_exists(&name, &held_arn),
            Fault::TakenName => name_already_taken(&name),
        };
        let stated = reply
            .body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            stated, expected_message,
            "case {case:?}: expected the message {expected_message:?}, got {:?}",
            reply.body
        );

        // Whichever fault it reported, the refusal wrote nothing: the router holding the name
        // reports exactly what it was created with, member for member.
        let after = get(&emu, &held_arn).await;
        assert_eq!(
            after.body, before.body,
            "case {case:?}: the refused create must leave the router holding {HELD:?} \
             untouched, it was {:?} and is now {:?}",
            before.body, after.body
        );
    }

    // And no refused create left a router behind: the account holds the one the admitted
    // create minted, and nothing else.
    let listed = custom_arns(&emu).await;
    assert_eq!(
        listed,
        vec![held_arn.clone()],
        "no refused create may mint a router, the listing reported {listed:?}"
    );
}
