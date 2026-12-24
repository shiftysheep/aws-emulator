// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a request it cannot resolve, and how a failure it raises names
//! its error shape — end to end over its own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path (`MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share), so the
//! refusal a case asserts is the one a client sees: its status, its error shape as the body
//! names it, and its message.
//!
//! The rules these cases pin:
//!
//! * a request that does not set EXACTLY ONE member of a union-typed input member is the
//!   modelled `ValidationException` (400), stating the rule the union documents over the
//!   alternatives the model declares — not the generated reader's internal phrasing;
//! * a value outside the `@length` and `@pattern` the model declares for the arm the request
//!   chose is that same refusal, stated BEFORE the store is read, rather than a lookup miss;
//! * a framework name under the prefix AWS keeps for its managed frameworks names a framework
//!   in AWS's own catalogue, which this emulator publishes nothing in, so the create reports
//!   the modelled `ResourceNotFoundException` (404);
//! * a failure this service RAISES names its error shape in the body by its fully qualified
//!   shape id, while a refusal the framework's own request validation states ahead of a
//!   handler keeps the bare shape name.

use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::{Schema, ShapeId, ShapeType};
use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateEnvironmentInput, CreateFrameworkInput, EnvironmentLookup, GetEnvironmentInput,
    CREATE_ENVIRONMENT_INPUT_SCHEMA, CREATE_FRAMEWORK_INPUT_SCHEMA, GET_ENVIRONMENT_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_failure, Answer, Assurance};

/// This service's Smithy namespace, which the shape ids below name their shapes in.
const MODEL_NAMESPACE: &str = "com.amazonaws.assurance";

/// The namespace this service's wire names an error shape it RAISED in, which every such
/// failure's `__type` carries (`crate::service`'s `wire` module states it).
const WIRE_NAMESPACE: &str = "com.amazon.truenorthfrontendservice";

/// The whole message a refusal of the environment lookup's arity carries.
const EXACTLY_ONE_ARM: &str = "Exactly one of 'environmentArn' or 'domain' must be provided";

// The `GetEnvironment` request body as the MODEL lays it out, written out here so a case can
// state any number of the lookup's arms — including none and both, which the generated
// `EnvironmentLookup` (one Rust variant, always exactly one arm) cannot express. The shape
// ids, the member names and the member indices are the model's own
// (`smithy_query(query="operation",operation="GetEnvironment")`).
static ARM_ENVIRONMENT_ARN: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.assurance#EnvironmentLookup$environmentArn",
        MODEL_NAMESPACE,
        "environmentArn",
    ),
    ShapeType::String,
    "environmentArn",
    0,
);

static ARM_DOMAIN: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.assurance#EnvironmentLookup$domain",
        MODEL_NAMESPACE,
        "domain",
    ),
    ShapeType::String,
    "domain",
    1,
);

static LOOKUP_MEMBER: Schema = Schema::new_member(
    ShapeId::from_static(
        "com.amazonaws.assurance#GetEnvironmentInput$lookup",
        MODEL_NAMESPACE,
        "lookup",
    ),
    ShapeType::Union,
    "lookup",
    0,
);

static RAW_GET_ENVIRONMENT_INPUT: Schema = Schema::new_struct(
    ShapeId::from_static(
        "com.amazonaws.assurance#GetEnvironmentInput",
        MODEL_NAMESPACE,
        "GetEnvironmentInput",
    ),
    ShapeType::Structure,
    &[&LOOKUP_MEMBER],
);

/// The arms of one hand-written lookup, each as the member schema to write it under and the
/// value to write.
struct Arms<'a>(&'a [(&'static Schema, String)]);

impl SerializableStruct for Arms<'_> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        for (member, value) in self.0 {
            s.write_string(member, value.as_str())?;
        }
        Ok(())
    }
}

/// A `GetEnvironment` request stating exactly the arms it was given.
struct RawLookupRequest(Vec<(&'static Schema, String)>);

impl SerializableStruct for RawLookupRequest {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        s.write_struct(&LOOKUP_MEMBER, &Arms(&self.0))
    }
}

/// Ask this service to resolve an environment through the generated input shape.
async fn get_environment(emulator: &Assurance, lookup: EnvironmentLookup) -> Answer {
    emulator
        .call(
            "GetEnvironment",
            GET_ENVIRONMENT_INPUT_SCHEMA,
            &GetEnvironmentInput { lookup },
        )
        .await
}

/// Ask this service to resolve an environment through a body stating `arms` and nothing else.
async fn get_environment_stating(emulator: &Assurance, arms: &[(&'static Schema, &str)]) -> Answer {
    let arms: Vec<(&'static Schema, String)> = arms
        .iter()
        .map(|(member, value)| (*member, (*value).to_string()))
        .collect();
    emulator
        .call(
            "GetEnvironment",
            &RAW_GET_ENVIRONMENT_INPUT,
            &RawLookupRequest(arms),
        )
        .await
}

/// Assert `answer`'s body names `shape` the way a failure this service RAISED names it: by its
/// fully qualified shape id in this service's wire namespace.
fn assert_raised_shape(case: &str, answer: &Answer, shape: &str) {
    let qualified = format!("{WIRE_NAMESPACE}#{shape}");
    assert!(
        answer.mentions(&qualified),
        "case {case:?}: expected the body to name {qualified:?}, got {}",
        answer.render()
    );
}

/// RULE: a request that does not set exactly one member of a union-typed input member is the
/// modelled `ValidationException`, stating the rule the union documents.
///
/// The rows differ along the ARITY the request stated — none and two, the two ways to break
/// the rule — beside the one arity the rule admits, which is served.
#[tokio::test]
async fn a_lookup_that_does_not_state_exactly_one_arm_is_the_modelled_validation_exception() {
    let emulator = Assurance::new();
    let arn = state::environment_arn("eu-west-1", "a0000001-0000-4000-8000-000000000001");

    for (case, arms) in [
        ("no arm at all", vec![]),
        (
            "both arms at once",
            vec![
                (&ARM_ENVIRONMENT_ARN, arn.as_str()),
                (&ARM_DOMAIN, "payments-governance"),
            ],
        ),
    ] {
        let refused = get_environment_stating(&emulator, &arms).await;
        assert_failure(case, &refused, 400, "ValidationException", EXACTLY_ONE_ARM);
        assert_raised_shape(case, &refused, "ValidationException");
        assert!(
            !refused.mentions("union 'EnvironmentLookup'"),
            "case {case:?}: the reader's own phrasing must not reach the client, got {}",
            refused.render()
        );
    }

    // One arm is the arity the rule admits: the request reaches the handler, which answers
    // from the store — nothing of this refusal is in the way.
    let served = get_environment_stating(
        &emulator,
        &[(&ARM_DOMAIN, "payments-governance")],
    )
    .await;
    assert_failure(
        "the one arity the rule admits",
        &served,
        404,
        "ResourceNotFoundException",
        &state::environment_not_found_by_domain_message(),
    );
}

/// RULE: a lookup value outside the `@length` and `@pattern` the model declares for its arm is
/// refused as invalid input before the store is read; a value inside that form is resolved
/// against the store, and reported found or not found.
///
/// The rows span what the rule generalises over: which arm carries the value, which half of
/// the form it breaks (each published length bound and one past it, the character set, the
/// first and last character) and which of the forms an arm admits it takes.
#[tokio::test]
async fn a_lookup_value_outside_its_arms_declared_form_is_refused_before_the_store_is_read() {
    let emulator = Assurance::new();
    let created = emulator.environment("lookup-forms").await;
    let environment_id = state::environment_id_of(&created).to_string();

    // (case, the lookup, the status, the error shape, the message)
    let rows: Vec<(&str, EnvironmentLookup, u16, &str, String)> = vec![
        (
            "a domain carrying an underscore and upper case",
            EnvironmentLookup::Domain("Not_A_Domain".to_string()),
            400,
            "ValidationException",
            state::environment_lookup::domain_form_message(),
        ),
        (
            "a domain one character short of the published minimum",
            EnvironmentLookup::Domain("ab".to_string()),
            400,
            "ValidationException",
            state::environment_lookup::domain_form_message(),
        ),
        (
            "a domain one character past the published maximum",
            EnvironmentLookup::Domain(format!("a{}c", "b".repeat(63))),
            400,
            "ValidationException",
            state::environment_lookup::domain_form_message(),
        ),
        (
            "a domain ending with a hyphen",
            EnvironmentLookup::Domain("payments-".to_string()),
            400,
            "ValidationException",
            state::environment_lookup::domain_form_message(),
        ),
        (
            "a UUID written in upper case",
            EnvironmentLookup::Domain("E5EF8367-609C-4404-8CBD-35279EA20FD0".to_string()),
            400,
            "ValidationException",
            state::environment_lookup::domain_form_message(),
        ),
        (
            "a reference carrying an underscore",
            EnvironmentLookup::environmentArn("environment_1".to_string()),
            400,
            "ValidationException",
            state::environment_lookup::environment_arn_form_message(),
        ),
        (
            "an ARN of another service",
            EnvironmentLookup::environmentArn("arn:aws:s3:::a-bucket/an-object".to_string()),
            400,
            "ValidationException",
            state::environment_lookup::environment_arn_form_message(),
        ),
        (
            "a reference one character past the published maximum",
            EnvironmentLookup::environmentArn("a".repeat(2049)),
            400,
            "ValidationException",
            state::environment_lookup::environment_arn_form_message(),
        ),
        (
            "a domain prefix inside the form that no environment publishes under",
            EnvironmentLookup::Domain("no-such-domain".to_string()),
            404,
            "ResourceNotFoundException",
            state::environment_not_found_by_domain_message(),
        ),
        (
            "a well-formed UUID no environment carries",
            EnvironmentLookup::Domain("e5ef8367-609c-4404-8cbd-35279ea20fd0".to_string()),
            404,
            "ResourceNotFoundException",
            state::environment_not_found_by_domain_message(),
        ),
        (
            "a reference inside the form that no create minted",
            EnvironmentLookup::environmentArn("a0000009-0000-4000-8000-000000000009".to_string()),
            404,
            "ResourceNotFoundException",
            state::environment_not_found_message("a0000009-0000-4000-8000-000000000009"),
        ),
    ];

    for (case, lookup, status, shape, message) in rows {
        let answer = get_environment(&emulator, lookup).await;
        assert_failure(case, &answer, status, shape, &message);
        assert_raised_shape(case, &answer, shape);
    }

    // A value inside the form that DOES name an environment is still served: the check refuses
    // what the model does not admit and nothing besides.
    for (case, lookup) in [
        (
            "the environment's own ARN",
            EnvironmentLookup::environmentArn(created.clone()),
        ),
        (
            "the environment's bare id",
            EnvironmentLookup::environmentArn(environment_id.clone()),
        ),
        (
            "the environment's portal domain, which is its id",
            EnvironmentLookup::Domain(environment_id.clone()),
        ),
    ] {
        let served = get_environment(&emulator, lookup).await;
        assert_eq!(
            served.status,
            200,
            "case {case:?}: expected the environment to be served, got {} with body {}",
            served.status,
            served.render()
        );
    }
}

/// RULE: a failure this service RAISES names its error shape in the body by its fully
/// qualified shape id; a refusal the framework's own request validation states ahead of a
/// handler keeps the bare shape name.
///
/// The rows span what the rule generalises over: which error shape the failure carries, which
/// operation raised it, and which of the two paths answered — the handler's own error channel,
/// and the validator in front of it.
#[tokio::test]
async fn a_failure_this_service_raises_names_its_error_shape_in_the_wire_namespace() {
    let emulator = Assurance::new();
    let environment_arn = emulator.environment("error-shape-names").await;

    // (case, the answer, the error shape, whether this service raised it)
    let answers: Vec<(&str, Answer, &str, bool)> = vec![
        (
            "a lookup value outside the form its arm admits",
            get_environment(&emulator, EnvironmentLookup::Domain("Not_A_Domain".to_string())).await,
            "ValidationException",
            true,
        ),
        (
            "an environment no create minted",
            get_environment(
                &emulator,
                EnvironmentLookup::environmentArn(
                    "a0000009-0000-4000-8000-000000000009".to_string(),
                ),
            )
            .await,
            "ResourceNotFoundException",
            true,
        ),
        (
            "a framework name under the prefix AWS keeps for its managed frameworks",
            emulator
                .call(
                    "CreateFramework",
                    CREATE_FRAMEWORK_INPUT_SCHEMA,
                    &CreateFrameworkInput {
                        environment_arn: environment_arn.clone(),
                        framework: "AWS:FedRAMP-Moderate".to_string(),
                        framework_version: "1".to_string(),
                        title: None,
                        description: None,
                    },
                )
                .await,
            "ResourceNotFoundException",
            true,
        ),
        (
            "a name another environment already carries",
            emulator
                .call(
                    "CreateEnvironment",
                    CREATE_ENVIRONMENT_INPUT_SCHEMA,
                    &CreateEnvironmentInput {
                        environment_name: "error-shape-names".to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "ConflictException",
            true,
        ),
        (
            "a member whose value breaks a constraint the model declares on it",
            emulator
                .call(
                    "CreateEnvironment",
                    CREATE_ENVIRONMENT_INPUT_SCHEMA,
                    &CreateEnvironmentInput {
                        environment_name: "a name with spaces".to_string(),
                        ..Default::default()
                    },
                )
                .await,
            "ValidationException",
            false,
        ),
    ];

    for (case, answer, shape, raised) in answers {
        assert!(
            answer.mentions(shape),
            "case {case:?}: expected the error shape {shape}, got {}",
            answer.render()
        );
        if raised {
            assert_raised_shape(case, &answer, shape);
        } else {
            assert!(
                !answer.mentions(WIRE_NAMESPACE),
                "case {case:?}: a refusal stated ahead of the handler keeps the bare shape \
                 name, got {}",
                answer.render()
            );
        }
    }
}
