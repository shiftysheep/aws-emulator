// SPDX-License-Identifier: CC0-1.0

//! The expression a `@pattern` violation of this service's input quotes: the one this
//! service PUBLISHES for the member's shape.
//!
//! RULE: a constraint clause quotes the expression the service advertises for the shape the
//! member targets. For most of this model's shapes that is the modelled expression without
//! the whole-value `^`/`$` pair the model writes around it; for the shapes listed below it is
//! the model's own text, that pair included; and for the shape that pins a value with a
//! look-ahead of its own it is that text less the anchor that CLOSES it. Which of them a
//! shape is published with cannot be read off the text, because they are all spelled `^…$`
//! in the model, so it is reference data about the SHAPE, keyed by the expression — what is
//! published belongs to the shape, so it holds for every member targeting it, in any
//! operation and at any depth.
//!
//! Nothing about the renderings lives here: the rule and each form are the shared home's
//! (`service_common::validation`'s `unanchored_unless_published_as_declared` and
//! `unanchored_at_the_close`), and this module supplies only which of this model's
//! expressions take which. The CHECK is unchanged either way — a value is always matched
//! against the model's pattern as written; only the quoting is decided here.

/// `KmsKeyIdentifier`'s own expression, as the model declares it
/// (`smithy_query(query="shape", shape="KmsKeyIdentifier")`): the shape the
/// `KmsKeyIdentifier` member of a connection, an event bus and an archive all target.
/// Named here because this service publishes it exactly as declared
/// ([`PUBLISHED_AS_DECLARED`]).
const KMS_KEY_IDENTIFIER_PATTERN: &str = r"^[a-zA-Z0-9_\-/:]*$";

/// `HttpsEndpoint`'s own expression, as the model declares it
/// (`smithy_query(query="shape", shape="HttpsEndpoint")`): the shape the
/// `InvocationEndpoint` member of an api-destination create and update both target.
/// Named here because this service publishes it exactly as declared
/// ([`PUBLISHED_AS_DECLARED`]) — a caller that lifts the expression out of the message
/// and compiles it has to get one that accepts exactly what the service accepts, and the
/// same expression without the whole-value pair admits every value carrying an admissible
/// run anywhere inside it.
const HTTPS_ENDPOINT_PATTERN: &str =
    r"^((%[0-9A-Fa-f]{2}|[-()_.!~*';/?:@\x26=+$,A-Za-z0-9])+)([).!';/?:,])?$";

/// `HeaderKey`'s own expression, as the model declares it
/// (`smithy_query(query="shape", shape="HeaderParametersMap,HeaderKey")`): the shape the keys
/// of a target's `HttpParameters$HeaderParameters` target. Named here because this service
/// publishes it exactly as declared ([`PUBLISHED_AS_DECLARED`]) — unlike the other two key
/// shapes of that structure's maps, whose refusals quote the expression without the pair.
const HEADER_KEY_PATTERN: &str = r"^[!#$%&'*+-.^_`|~0-9a-zA-Z]+$";

/// `RunCommandTargetKey`'s own expression, as the model declares it
/// (`smithy_query(query="shape", shape="RunCommandTarget")`): the shape the `Key` of a Run
/// Command target's criteria targets. Named here because this service publishes it exactly as
/// declared ([`PUBLISHED_AS_DECLARED`]).
const RUN_COMMAND_TARGET_KEY_PATTERN: &str = r"^[\p{L}\p{Z}\p{N}_.:/=+\-@]*$";

/// `EndpointId`'s own expression, as the model declares it
/// (`smithy_query(query="operation", operation="PutEvents")`: `EndpointId` is `@length 1..50`
/// with this `@pattern`): the shape the `EndpointId` of a publication targets, the id of the
/// global endpoint a publication is addressed through. Named here because this service
/// publishes it exactly as declared ([`PUBLISHED_AS_DECLARED`]) — the expression states a
/// value made of exactly two label parts with one dot between them, which is a whole-value
/// shape rather than a run to be found somewhere inside the id.
const ENDPOINT_ID_PATTERN: &str = r"^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$";

/// The expression an event bus's and an archive's own ARN are declared with, as the model
/// writes it (`smithy_query(query="shape", shape="EventBusArn,ArchiveArn")`: both shapes are
/// `@length 1..1600` with this one `@pattern`): the shape the `EventSourceArn` of an archive
/// create, an archive listing, a replay listing and a replay start all target, and the one an
/// archive's own ARN is reported under. Named here because this service publishes it exactly
/// as declared ([`PUBLISHED_AS_DECLARED`]) — a caller that lifts the expression out of the
/// message to pre-validate an ARN of its own has to get the one the service enforces, and the
/// same expression without the whole-value pair admits any text carrying an ARN-shaped run
/// anywhere inside it.
///
/// Every ARN of a resource of this service is published this way, the connection-scoped one
/// ([`CONNECTION_ARN_PATTERN`]) included: an ARN is a whole-value grammar, so the expression a
/// caller lifts out of the message is the one that accepts exactly what the service accepts.
const EVENT_BUS_ARN_PATTERN: &str = r"^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:.+\/.+$";

/// The expression a CONNECTION's own ARN is declared with, as the model writes it
/// (`smithy_query(query="shape", shape="ConnectionArn")`: `@length 1..1600` with this
/// `@pattern`): the shape the `ConnectionArn` of an api-destination create, an
/// api-destination update and an api-destination listing all target, and the one a
/// connection's own ARN is reported under. Named here because this service publishes it
/// exactly as declared ([`PUBLISHED_AS_DECLARED`]) — the same reading as the bus-and-archive
/// ARN beside it ([`EVENT_BUS_ARN_PATTERN`]), spelled around the connection resource part:
/// the expression pins a whole ARN, and without the pair it would admit any text carrying a
/// connection-ARN-shaped run anywhere inside it.
const CONNECTION_ARN_PATTERN: &str =
    r"^arn:aws([a-z]|\-)*:events:([a-z]|\d|\-)*:([0-9]{12})?:connection\/[\.\-_A-Za-z0-9]+\/[\-A-Za-z0-9]+$";

/// The expressions this service publishes as the model writes them, the whole-value
/// anchoring pair included, keyed by the EXPRESSION.
///
/// Reference data about those shapes rather than something readable off their text: this
/// API's refusals are recorded quoting some of its expressions as declared and the rest
/// without that pair (an event source's name, say, is quoted without it).
const PUBLISHED_AS_DECLARED: [&str; 7] = [
    KMS_KEY_IDENTIFIER_PATTERN,
    HTTPS_ENDPOINT_PATTERN,
    HEADER_KEY_PATTERN,
    RUN_COMMAND_TARGET_KEY_PATTERN,
    ENDPOINT_ID_PATTERN,
    EVENT_BUS_ARN_PATTERN,
    CONNECTION_ARN_PATTERN,
];

/// The expressions this service publishes with their OPENING anchor kept and only the `$`
/// that closes them dropped, keyed by the EXPRESSION.
///
/// The third form beside the two above, and reference data about the shape for the same
/// reason. `PathParameter` is that shape: the expression it declares pins a value with a
/// look-ahead of its own, and what this API advertises is the model's text less the closing
/// anchor — the rendering
/// ([`::service_common::validation::unanchored_at_the_close`]) other AWS APIs are recorded
/// publishing the very same non-blank expression with.
const PUBLISHED_WITHOUT_THE_CLOSING_ANCHOR: [&str; 1] =
    [super::target_path_parameters::PATH_PARAMETER_PATTERN];

/// The requirement clause for a `@pattern` violation: the expression the value had to
/// satisfy, as this service publishes it for the member's shape.
pub fn pattern_requirement(pattern: &str) -> String {
    use ::service_common::validation::{
        unanchored_at_the_close, unanchored_unless_published_as_declared,
    };

    let published = if PUBLISHED_WITHOUT_THE_CLOSING_ANCHOR.contains(&pattern) {
        unanchored_at_the_close(pattern)
    } else {
        unanchored_unless_published_as_declared(pattern, &PUBLISHED_AS_DECLARED)
    };
    format!("Member must satisfy regular expression pattern: {published}")
}
