// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the CLASS of refusal each kind of bad request earns from
//! this service, over every operation that can earn it.
//!
//! Five rules are under test, each asserted over a table of inputs rather than one
//! recorded case:
//!
//! 1. A not-found refusal carries ONE constant message, whatever identifier was asked
//!    about and whichever operation answered: the model states no text for
//!    `ResourceNotFoundException`, so the message is a service-wide constant and never
//!    embeds the identifier.
//! 2. A sink is one per account and Region: once a Region holds one, EVERY further
//!    `CreateSink` is the quota refusal, whatever `Name` it asks for, and deleting the
//!    stored sink frees the slot again.
//! 3. A value the request carries in its BODY that breaks a rule the operation's input
//!    SCHEMA declares is refused by the layer that validates that body — HTTP 400
//!    `BadRequestException`, carrying that layer's own findings — and never by one of
//!    the parameter errors the operations model, which word what a HANDLER found wrong.
//!    Each class has its own finding: a regular expression names the expression and the
//!    value, a string outside its length quotes itself with its length and the bound, a
//!    number outside its range states the bound and the value, a list outside its length
//!    states the two counts, a repeated element states that rule, and a required property
//!    the body omits is stated about the object that lacks it.
//! 4. How many TAGS a request carries is not one of those rules: the number is judged
//!    against the set the RESOURCE would end up holding, so a request carrying more than a
//!    resource may hold is refused with the service's one sentence about that ceiling,
//!    wherever tags are written.
//! 5. An identifier that names the OTHER of this service's two resource kinds cannot
//!    be authorized for the action asked for, so it is refused by the authorization
//!    decision (HTTP 403 `AccessDeniedException`) before any lookup — identically
//!    whether or not anything is stored under it.
//! 6. Where an operation's authorization decision is taken on the resource its identifier
//!    NAMES, it is taken BEFORE the identifier's own syntax is judged: a value that names
//!    no ARN of this service leaves the decision no resource to be scoped to, so it is
//!    taken on the kind's own scope for the request's Region and refuses (HTTP 403), while
//!    an ARN of the kind the operation acts on is admitted by that decision and judged by
//!    the body validator (rule 3).
//!
//! Every case drives the real wire path (the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers), so what is asserted
//! is what a signed AWS SDK request observes.

use serde_json::{json, Value};
use service_com_amazonaws_oam_oamservice::state::{
    caller_principal, sink_quota_message, MAX_TAGS_PER_RESOURCE, RESOURCE_NOT_FOUND_MESSAGE,
};

use super::sinks_and_links::{
    call, call_as, create_link_ok, create_sink_ok, emulator, error_code, field, ACCOUNT, AKID,
    RESOURCE_TYPES,
};

/// The region most cases sign for.
const REGION: &str = "us-west-2";

/// A second region, so a case can ask about a resource that exists but not at the
/// endpoint the request is signed for.
const OTHER_REGION: &str = "eu-west-1";

/// `SinkName`'s modelled `@pattern`
/// (`smithy_query(query="shape",shape="SinkName")`), which `CreateSink.Name` targets.
const SINK_NAME_PATTERN: &str = r"^[a-zA-Z0-9_\.\-]{1,255}$";

/// `ResourceIdentifier`'s modelled `@pattern`
/// (`smithy_query(query="shape",shape="ResourceIdentifier")`), which every
/// `Identifier` / `SinkIdentifier` member of this service targets.
const RESOURCE_IDENTIFIER_PATTERN: &str = r"^[a-zA-Z0-9][a-zA-Z0-9_:\.\-\/]{0,2047}$";

/// A resource id carrying a character the pattern's inner class excludes, so an ARN built
/// around it still NAMES a resource of this service while not being a value the model
/// admits.
const BAD_ID: &str = "4cbd3bff-dfb2-406c-8bd1-f4a2b9c0d1e2";

/// A sink policy this service accepts, so a `PutSinkPolicy` case is refused for its
/// identifier rather than for its document.
fn accepted_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": "*",
            "Action": "oam:CreateLink",
        }],
    })
    .to_string()
}

/// The `message` member of a refusal, whichever casing the answering shape models it
/// with: the modelled error shapes of this service spell it `Message`, the framework's
/// own pre-handler envelope `message`.
fn refusal_message(body: &Value) -> String {
    for member in ["Message", "message"] {
        if let Some(text) = body.get(member).and_then(Value::as_str) {
            return text.to_string();
        }
    }
    panic!("expected a message member, got {body:?}")
}

/// Every call that can answer not-found for a sink, as `(operation, request)` with
/// `identifier` substituted into the member that operation names it by.
fn sink_calls(identifier: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("/GetSink", json!({ "Identifier": identifier })),
        ("/DeleteSink", json!({ "Identifier": identifier })),
        ("/GetSinkPolicy", json!({ "SinkIdentifier": identifier })),
        (
            "/PutSinkPolicy",
            json!({ "SinkIdentifier": identifier, "Policy": accepted_policy() }),
        ),
        (
            "/ListAttachedLinks",
            json!({ "SinkIdentifier": identifier }),
        ),
    ]
}

/// Every call that can answer not-found for a link.
fn link_calls(identifier: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("/GetLink", json!({ "Identifier": identifier })),
        ("/DeleteLink", json!({ "Identifier": identifier })),
    ]
}

#[tokio::test]
async fn every_not_found_refusal_carries_the_one_constant_message() {
    let router = emulator();
    let sink_arn = create_sink_ok(&router, "demo-sink", REGION).await;
    let sink_id = sink_arn
        .rsplit('/')
        .next()
        .expect("a sink ARN ends in its id")
        .to_string();
    let link_arn = create_link_ok(&router, &sink_arn, AKID, REGION).await;
    let link_id = link_arn
        .rsplit('/')
        .next()
        .expect("a link ARN ends in its id")
        .to_string();
    let unknown = "11111111-2222-3333-4444-555555555555";

    // Rows differ along WHY the identifier resolves to nothing — its form (a bare id,
    // a name, a full ARN), and which ARN field misses (account, region, partition) —
    // and along which operation answers. None of that may change the message.
    let mut cases: Vec<(String, &'static str, Value, &'static str)> = Vec::new();
    for (why, identifier) in [
        (
            "a bare id nothing was stored under".to_string(),
            unknown.to_string(),
        ),
        (
            "a name nothing was stored under".to_string(),
            "other-sink".to_string(),
        ),
        (
            "the stored id in another account".to_string(),
            format!("arn:aws:oam:{REGION}:123456789012:sink/{sink_id}"),
        ),
        (
            "the stored id in another partition".to_string(),
            format!("arn:aws-cn:oam:{REGION}:{ACCOUNT}:sink/{sink_id}"),
        ),
        (
            "an ARN nothing was stored under".to_string(),
            format!("arn:aws:oam:{REGION}:{ACCOUNT}:sink/{unknown}"),
        ),
    ] {
        for (uri, body) in sink_calls(&identifier) {
            cases.push((format!("{uri} with {why}"), uri, body, REGION));
        }
    }
    for (why, identifier) in [
        (
            "a bare id nothing was stored under".to_string(),
            unknown.to_string(),
        ),
        (
            "the stored link id in another account".to_string(),
            format!("arn:aws:oam:{REGION}:123456789012:link/{link_id}"),
        ),
        (
            "a link ARN nothing was stored under".to_string(),
            format!("arn:aws:oam:{REGION}:{ACCOUNT}:link/{unknown}"),
        ),
    ] {
        for (uri, body) in link_calls(&identifier) {
            cases.push((format!("{uri} with {why}"), uri, body, REGION));
        }
    }
    // A sink and a link that DO exist, asked about at another Region's endpoint: a
    // regional endpoint sees only its own Region's resources.
    for (uri, body) in sink_calls(&sink_arn) {
        cases.push((
            format!("{uri} for a stored sink at another Region's endpoint"),
            uri,
            body,
            OTHER_REGION,
        ));
    }
    for (uri, body) in link_calls(&link_arn) {
        cases.push((
            format!("{uri} for a stored link at another Region's endpoint"),
            uri,
            body,
            OTHER_REGION,
        ));
    }

    for (case, uri, body, region) in &cases {
        let (status, refused) = call(&router, uri, body, region).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {refused:?}"
        );
        assert_eq!(
            refusal_message(&refused),
            RESOURCE_NOT_FOUND_MESSAGE,
            "case {case:?}: expected the one constant not-found message, got {refused:?}"
        );
    }

    // The policy of a sink that has none is the same refusal, with the same message,
    // as a sink that is not there at all: the policy is the resource being asked for.
    let (status, refused) = call(
        &router,
        "/GetSinkPolicy",
        &json!({ "SinkIdentifier": sink_arn.clone() }),
        REGION,
    )
    .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (404, "ResourceNotFoundException"),
        "a sink with no policy: expected 404, got {status} {refused:?}"
    );
    assert_eq!(
        refusal_message(&refused),
        RESOURCE_NOT_FOUND_MESSAGE,
        "a sink with no policy: expected the constant message, got {refused:?}"
    );

    // And a deleted resource: the message does not become identifier-bearing once
    // something WAS stored under it.
    for (uri, body) in [
        ("/DeleteLink", json!({ "Identifier": link_arn.clone() })),
        ("/DeleteSink", json!({ "Identifier": sink_arn.clone() })),
    ] {
        let (status, deleted) = call(&router, uri, &body, REGION).await;
        assert_eq!(status, 200, "{uri}: expected 200, got {status} {deleted:?}");
        let (status, refused) = call(&router, uri, &body, REGION).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (404, "ResourceNotFoundException"),
            "{uri} twice: expected 404 ResourceNotFoundException, got {status} {refused:?}"
        );
        assert_eq!(
            refusal_message(&refused),
            RESOURCE_NOT_FOUND_MESSAGE,
            "{uri} twice: expected the constant message, got {refused:?}"
        );
    }
}

#[tokio::test]
async fn an_account_region_holds_one_sink_whatever_name_a_create_asks_for() {
    let router = emulator();
    let first = create_sink_ok(&router, "sink-a", REGION).await;

    // Rows differ along the `Name` the second create asks for — the member the
    // defective rule keyed on — including the name already in use, names nothing
    // holds, and both ends of the pattern's length (one character, and the 255 the
    // modelled pattern admits).
    let longest = "s".repeat(255);
    let names: &[(&str, &str)] = &[
        ("the name already in use", "sink-a"),
        ("a name nothing holds", "sink-b"),
        ("a single-character name", "s"),
        ("the longest name the pattern admits", longest.as_str()),
        ("a name of digits only", "20260101"),
        ("dots, dashes and underscores", "Team.Sink_01-prod"),
    ];

    for (case, name) in names {
        let (status, refused) = call(&router, "/CreateSink", &json!({ "Name": name }), REGION).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (429, "ServiceQuotaExceededException"),
            "case {case:?}: expected 429 ServiceQuotaExceededException, got {status} {refused:?}"
        );
        assert_eq!(
            refusal_message(&refused),
            sink_quota_message(),
            "case {case:?}: expected the account-scoped quota message, got {refused:?}"
        );
        // And nothing was stored for the refused name.
        let (status, got) = call(&router, "/GetSink", &json!({ "Identifier": name }), REGION).await;
        let expected = if *name == "sink-a" { 200 } else { 404 };
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected} from GetSink after the refusal, got {status} \
             {got:?}"
        );
    }

    // The stored sink is untouched, another Region holds its own, and deleting the
    // stored one frees the slot for a differently named create.
    let (status, got) = call(
        &router,
        "/GetSink",
        &json!({ "Identifier": "sink-a" }),
        REGION,
    )
    .await;
    assert_eq!(
        (status, field("the first sink", &got, "Arn")),
        (200, first.clone()),
        "the first sink must still be there, got {status} {got:?}"
    );
    let other = create_sink_ok(&router, "sink-b", OTHER_REGION).await;
    assert_ne!(
        other, first,
        "another Region's sink must be its own resource"
    );

    let (status, deleted) = call(
        &router,
        "/DeleteSink",
        &json!({ "Identifier": first.clone() }),
        REGION,
    )
    .await;
    assert_eq!(status, 200, "DeleteSink: got {status} {deleted:?}");
    let replacement = create_sink_ok(&router, "sink-c", REGION).await;
    assert_ne!(
        replacement, first,
        "the replacement sink must be its own resource"
    );
}

#[tokio::test]
async fn a_value_outside_a_modelled_pattern_is_refused_by_the_body_validator() {
    let router = emulator();
    let sink_arn = create_sink_ok(&router, "demo-sink", REGION).await;

    // Rows differ along the member carrying the pattern, the operation that binds it,
    // and WHICH part of the pattern the value misses (a character the class excludes,
    // a leading character the first class excludes, an empty value, a value one
    // character past the length the pattern itself bounds).
    let too_long_name = "s".repeat(256);
    let cases: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "CreateSink Name with a space and a bang",
            "/CreateSink",
            json!({ "Name": "bad name!" }),
            SINK_NAME_PATTERN,
            "bad name!".to_string(),
        ),
        (
            "CreateSink Name one character past the pattern's length",
            "/CreateSink",
            json!({ "Name": too_long_name.clone() }),
            SINK_NAME_PATTERN,
            too_long_name.clone(),
        ),
        (
            "CreateSink Name with a slash",
            "/CreateSink",
            json!({ "Name": "team/sink" }),
            SINK_NAME_PATTERN,
            "team/sink".to_string(),
        ),
        (
            "CreateSink Name that is empty",
            "/CreateSink",
            json!({ "Name": "" }),
            SINK_NAME_PATTERN,
            String::new(),
        ),
        (
            "GetSink Identifier starting with an excluded character",
            "/GetSink",
            json!({ "Identifier": "_leading-underscore" }),
            RESOURCE_IDENTIFIER_PATTERN,
            "_leading-underscore".to_string(),
        ),
        (
            "DeleteSink Identifier with a space",
            "/DeleteSink",
            json!({ "Identifier": "sink name" }),
            RESOURCE_IDENTIFIER_PATTERN,
            "sink name".to_string(),
        ),
        (
            "GetLink Identifier that is empty",
            "/GetLink",
            json!({ "Identifier": "" }),
            RESOURCE_IDENTIFIER_PATTERN,
            String::new(),
        ),
        (
            "GetSinkPolicy SinkIdentifier with a space",
            "/GetSinkPolicy",
            json!({ "SinkIdentifier": "sink name" }),
            RESOURCE_IDENTIFIER_PATTERN,
            "sink name".to_string(),
        ),
        (
            "PutSinkPolicy SinkIdentifier with a space",
            "/PutSinkPolicy",
            json!({ "SinkIdentifier": "sink name", "Policy": accepted_policy() }),
            RESOURCE_IDENTIFIER_PATTERN,
            "sink name".to_string(),
        ),
        (
            "CreateLink SinkIdentifier with a space",
            "/CreateLink",
            json!({
                "LabelTemplate": "$AccountName",
                "ResourceTypes": [RESOURCE_TYPES[0]],
                "SinkIdentifier": "sink name",
            }),
            RESOURCE_IDENTIFIER_PATTERN,
            "sink name".to_string(),
        ),
        // An operation whose authorization decision is taken on the resource the value
        // NAMES admits an ARN of the kind it acts on — the decision was taken on that
        // resource — so what answers is this same finding about the value's syntax.
        (
            "DeleteLink given a link ARN with an excluded character in its id",
            "/DeleteLink",
            json!({ "Identifier": format!("arn:aws:oam:{REGION}:{ACCOUNT}:link/!{BAD_ID}") }),
            RESOURCE_IDENTIFIER_PATTERN,
            format!("arn:aws:oam:{REGION}:{ACCOUNT}:link/!{BAD_ID}"),
        ),
        (
            "ListAttachedLinks given a sink ARN with an excluded character in its id",
            "/ListAttachedLinks",
            json!({ "SinkIdentifier": format!("arn:aws:oam:{REGION}:{ACCOUNT}:sink/!{BAD_ID}") }),
            RESOURCE_IDENTIFIER_PATTERN,
            format!("arn:aws:oam:{REGION}:{ACCOUNT}:sink/!{BAD_ID}"),
        ),
    ];

    for (case, uri, body, pattern, value) in &cases {
        let (status, refused) = call(&router, uri, body, REGION).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {refused:?}"
        );
        assert_eq!(
            refusal_message(&refused),
            format!(
                "Invalid request body: [ECMA 262 regex \"{pattern}\" does not match input \
                 string \"{value}\"]"
            ),
            "case {case:?}: expected the body validator's regex clause, got {refused:?}"
        );
    }

    // A value past the length the pattern itself bounds is refused by the same rule, and
    // the finding quotes the value the caller submitted: that echo is how a caller tells
    // which of its own requests was refused.
    let far_too_long = "x".repeat(4_096);
    let (status, refused) = call(
        &router,
        "/GetSink",
        &json!({ "Identifier": format!("{far_too_long}!") }),
        REGION,
    )
    .await;
    let message = refusal_message(&refused);
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "BadRequestException"),
        "an over-long identifier: expected 400 BadRequestException, got {status} {refused:?}"
    );
    assert_eq!(
        message,
        format!(
            "Invalid request body: [ECMA 262 regex \"{RESOURCE_IDENTIFIER_PATTERN}\" does not \
             match input string \"{far_too_long}!\"]"
        ),
        "an over-long identifier: expected the regex finding quoting what was sent, got \
         {message:?}"
    );

    // The boundary of the rule: a request whose values satisfy every rule the schema
    // declares and which this service cannot serve is a HANDLER refusal, worded with the
    // parameter error the operation models. (A value the request carries OUTSIDE its body
    // is no property of the body's schema either, so the `@pattern` on the tagging
    // operations' `@httpLabel` ARN is that path's own refusal — pinned, with the request
    // method those routes take, in `tests/all/front_end_refusals.rs`.)
    let contrasts: &[(&str, &str, Value, u16, &str)] = &[
        (
            "CreateLink naming a sink nothing was stored under",
            "/CreateLink",
            json!({
                "LabelTemplate": "$AccountName",
                "ResourceTypes": [RESOURCE_TYPES[0]],
                "SinkIdentifier": "11111111-2222-4333-8444-555555555555",
            }),
            400,
            "InvalidParameterException",
        ),
        (
            "CreateSink with no Name at all",
            "/CreateSink",
            json!({}),
            400,
            "BadRequestException",
        ),
        (
            "DeleteSink with no Identifier at all",
            "/DeleteSink",
            json!({}),
            400,
            "BadRequestException",
        ),
    ];
    for (case, uri, body, expected_status, expected_code) in contrasts {
        let (status, refused) = call(&router, uri, body, REGION).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (*expected_status, *expected_code),
            "case {case:?}: expected {expected_status} {expected_code}, got {status} {refused:?}"
        );
    }

    // The stored sink is untouched by any of it.
    let (status, got) = call(
        &router,
        "/GetSink",
        &json!({ "Identifier": sink_arn.clone() }),
        REGION,
    )
    .await;
    assert_eq!(
        status, 200,
        "the stored sink must still answer, got {status} {got:?}"
    );
}

/// The whole message the body validator answers for the findings it listed.
///
/// The envelope is that layer's own — the fixed `Invalid request body:` prefix over its
/// bracketed, comma-separated list — and the findings are what it found wrong with the
/// body, one per rule the request broke.
fn expected_body_findings(findings: &[String]) -> String {
    format!("Invalid request body: [{}]", findings.join(", "))
}

/// A `CreateLink` body naming `sink_identifier`, with `extra`'s members merged in.
fn create_link_with(sink_identifier: &str, extra: Value) -> Value {
    let mut body = json!({
        "LabelTemplate": "$AccountName",
        "ResourceTypes": [RESOURCE_TYPES[0]],
        "SinkIdentifier": sink_identifier,
    });
    let members = body.as_object_mut().expect("the body is an object");
    for (member, value) in extra.as_object().expect("the extra members are an object") {
        members.insert(member.clone(), value.clone());
    }
    body
}

#[tokio::test]
async fn a_body_value_outside_a_modelled_bound_is_reported_as_the_schema_layers_finding() {
    let router = emulator();
    let sink_arn = create_sink_ok(&router, "demo-sink", REGION).await;

    // The modelled maxima the rows one-past, read off the members' own shapes
    // (`smithy_query(query="operation",operation="CreateLink,ListLinks,ListSinks,
    // ListAttachedLinks")`): the two link filters 1..2000, `LabelTemplate` 1..64, `Tags`
    // 0..50 entries, `ResourceTypes` 1..50 with `@uniqueItems`, and each list operation's
    // own `MaxResults` range.
    let filter_max = 2_000;
    let at_the_filter_maximum = format!("LogGroupName LIKE 'app/{}'", "a".repeat(filter_max - 24));
    let past_the_filter_maximum = format!("{at_the_filter_maximum}a");
    assert_eq!(
        (
            at_the_filter_maximum.chars().count(),
            past_the_filter_maximum.chars().count()
        ),
        (filter_max, filter_max + 1),
        "the filter rows must sit exactly at and one past the modelled maximum"
    );
    let label_max = 64;
    let past_the_label_maximum = "l".repeat(label_max + 1);

    // Rows differ along the CLASS of rule the body broke — a string's length either way,
    // an object's property count, a list's length, a repeated element, a number's range
    // either way, a required property left out — along the member and the operation that
    // binds it, and along the shape the value has (a top-level member, one nested inside
    // a structure, a map, a list, a number).
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "a log-group filter one character past the modelled maximum",
            "/CreateLink",
            create_link_with(
                &sink_arn,
                json!({
                    "LinkConfiguration": {
                        "LogGroupConfiguration": { "Filter": past_the_filter_maximum.clone() },
                    },
                }),
            ),
            vec![format!(
                "string \"{past_the_filter_maximum}\" is too long (length: {}, maximum \
                 allowed: {filter_max})",
                filter_max + 1
            )],
        ),
        (
            "a metric filter one character past the modelled maximum",
            "/CreateLink",
            create_link_with(
                &sink_arn,
                json!({
                    "LinkConfiguration": {
                        "MetricConfiguration": { "Filter": past_the_filter_maximum.clone() },
                    },
                }),
            ),
            vec![format!(
                "string \"{past_the_filter_maximum}\" is too long (length: {}, maximum \
                 allowed: {filter_max})",
                filter_max + 1
            )],
        ),
        (
            "a LabelTemplate one character past the modelled maximum",
            "/CreateLink",
            json!({
                "LabelTemplate": past_the_label_maximum.clone(),
                "ResourceTypes": [RESOURCE_TYPES[0]],
                "SinkIdentifier": sink_arn.clone(),
            }),
            vec![format!(
                "string \"{past_the_label_maximum}\" is too long (length: {}, maximum \
                 allowed: {label_max})",
                label_max + 1
            )],
        ),
        (
            "an empty LabelTemplate, one character below the modelled minimum",
            "/CreateLink",
            json!({
                "LabelTemplate": "",
                "ResourceTypes": [RESOURCE_TYPES[0]],
                "SinkIdentifier": sink_arn.clone(),
            }),
            vec!["string \"\" is too short (length: 0, required minimum: 1)".to_string()],
        ),
        (
            "an empty ResourceTypes, one short of the modelled minimum",
            "/CreateLink",
            json!({
                "LabelTemplate": "$AccountName",
                "ResourceTypes": [],
                "SinkIdentifier": sink_arn.clone(),
            }),
            vec![
                "array is too short: must have at least 1 elements but instance has 0 elements"
                    .to_string(),
            ],
        ),
        (
            "one resource type named twice",
            "/CreateLink",
            json!({
                "LabelTemplate": "$AccountName",
                "ResourceTypes": [RESOURCE_TYPES[0], RESOURCE_TYPES[0]],
                "SinkIdentifier": sink_arn.clone(),
            }),
            vec!["array must not contain duplicate elements".to_string()],
        ),
        (
            "a ListLinks page size one past the modelled maximum",
            "/ListLinks",
            json!({ "MaxResults": 6 }),
            vec![
                "numeric instance is greater than the required maximum (maximum: 5, found: 6)"
                    .to_string(),
                "format attribute \"int32\" not supported".to_string(),
            ],
        ),
        (
            "a ListLinks page size one below the modelled minimum",
            "/ListLinks",
            json!({ "MaxResults": 0 }),
            vec![
                "numeric instance is lower than the required minimum (minimum: 1, found: 0)"
                    .to_string(),
                "format attribute \"int32\" not supported".to_string(),
            ],
        ),
        (
            "a ListSinks page size one past its own modelled maximum",
            "/ListSinks",
            json!({ "MaxResults": 101 }),
            vec![
                "numeric instance is greater than the required maximum (maximum: 100, found: \
                 101)"
                    .to_string(),
                "format attribute \"int32\" not supported".to_string(),
            ],
        ),
        (
            "a ListAttachedLinks page size one past its own modelled maximum",
            "/ListAttachedLinks",
            json!({ "SinkIdentifier": sink_arn.clone(), "MaxResults": 1001 }),
            vec![
                "numeric instance is greater than the required maximum (maximum: 1000, found: \
                 1001)"
                    .to_string(),
                "format attribute \"int32\" not supported".to_string(),
            ],
        ),
        (
            "a required property the body does not carry",
            "/CreateSink",
            json!({}),
            vec!["object has missing required properties ([\"Name\"])".to_string()],
        ),
    ];

    for (case, uri, body, findings) in &rows {
        let (status, refused) = call(&router, uri, body, REGION).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {refused:?}"
        );
        assert_eq!(
            refusal_message(&refused),
            expected_body_findings(findings),
            "case {case:?}: expected the schema layer's findings, got {refused:?}"
        );
    }

    // The published bound itself is admitted: a filter of exactly the modelled maximum is
    // stored, which is what makes the rows above a statement about the bound.
    let (status, created) = call_as(
        &router,
        "/CreateLink",
        &create_link_with(
            &sink_arn,
            json!({
                "LinkConfiguration": {
                    "LogGroupConfiguration": { "Filter": at_the_filter_maximum.clone() },
                },
            }),
        ),
        "AKIDOAMFILTERBOUND",
        REGION,
    )
    .await;
    assert_eq!(
        status, 200,
        "a filter at the modelled maximum must be stored, got {status} {created:?}"
    );
}

/// `count` tags, as the wire form a create carries them in.
fn tags_json_of(count: usize) -> Value {
    (0..count)
        .map(|index| (format!("key-{index}"), json!("value")))
        .collect::<serde_json::Map<String, Value>>()
        .into()
}

#[tokio::test]
async fn more_tags_than_a_resource_may_hold_is_refused_by_the_tag_set_rule() {
    let router = emulator();
    let monitoring_sink = create_sink_ok(&router, "tagged-sink", REGION).await;

    // How many tags a request carries is judged against the set the RESOURCE would end up
    // holding, not as a property count of the body, so the refusal is the service's one
    // sentence about that ceiling. Rows differ along the operation that writes the tags —
    // `TagResource`'s own rows, which start from a resource that already holds some, are
    // in `tests/all/resource_tags.rs`.
    let over_the_ceiling = tags_json_of(MAX_TAGS_PER_RESOURCE + 1);
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "CreateSink carrying one tag past the ceiling",
            "/CreateSink",
            json!({ "Name": "over-tagged-sink", "Tags": over_the_ceiling.clone() }),
        ),
        (
            "CreateLink carrying one tag past the ceiling",
            "/CreateLink",
            create_link_with(&monitoring_sink, json!({ "Tags": over_the_ceiling.clone() })),
        ),
    ];
    for (case, uri, body) in &rows {
        let (status, refused) = call(&router, uri, body, REGION).await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {refused:?}"
        );
        assert_eq!(
            refusal_message(&refused),
            format!(
                "The resultant tag set must not have more than {MAX_TAGS_PER_RESOURCE} user \
                 tags."
            ),
            "case {case:?}: expected the tag-set ceiling sentence, got {refused:?}"
        );
    }

    // The ceiling itself is admitted: a create carrying exactly as many tags as a resource
    // may hold is stored with all of them.
    let (status, created) = call_as(
        &router,
        "/CreateLink",
        &create_link_with(
            &monitoring_sink,
            json!({ "Tags": tags_json_of(MAX_TAGS_PER_RESOURCE) }),
        ),
        "AKIDOAMTAGCEILING",
        REGION,
    )
    .await;
    assert_eq!(
        (
            status,
            created
                .get("Tags")
                .and_then(Value::as_object)
                .map(serde_json::Map::len)
        ),
        (200, Some(MAX_TAGS_PER_RESOURCE)),
        "a create at the tag ceiling must be stored with every tag, got {status} {created:?}"
    );
}

/// The explicit-deny refusal `operation` answers for `identifier`.
fn expected_deny(operation: &str, identifier: &str) -> String {
    format!(
        "User: {} is not authorized to perform: oam:{operation} on resource: {identifier} with \
         an explicit deny in a resource-based policy",
        caller_principal()
    )
}

/// The ARN naming a resource KIND of this service rather than one resource of it: the
/// scope a decision taken on the whole kind is reported on.
fn kind_wildcard(region: &str, kind: &str) -> String {
    format!("arn:aws:oam:{region}:{ACCOUNT}:{kind}/*")
}

/// One operation whose authorization decision is taken on the resource its identifier
/// names: the operation, its route, the resource kind it is granted on, and a body builder
/// taking the identifier under test.
type KindScoped = (
    &'static str,
    &'static str,
    &'static str,
    Box<dyn Fn(&str) -> Value>,
);

#[tokio::test]
async fn a_kind_scoped_decision_is_taken_before_the_identifier_is_judged() {
    let router = emulator();
    let sink_arn = create_sink_ok(&router, "demo-sink", REGION).await;
    let link_arn = create_link_ok(&router, &sink_arn, AKID, REGION).await;
    let unknown = "11111111-2222-4333-8444-555555555555";

    // Rows differ along WHICH part of the modelled `ResourceIdentifier` pattern
    // `^[a-zA-Z0-9][a-zA-Z0-9_:\.\-\/]{0,2047}$`
    // (`smithy_query(query="shape",shape="ResourceIdentifier")`) the value misses: a
    // leading character the first class excludes (including an ARN of this service's own
    // resource prefixed with one), characters no class admits, the empty value, and one
    // character past the length the pattern bounds.
    let past_the_length = "s".repeat(2049);
    let unnameable: Vec<(&str, String)> = vec![
        (
            "an ARN of this service with a leading colon",
            format!(":arn:aws:oam:{REGION}:{ACCOUNT}:link/{unknown}"),
        ),
        (
            "characters no class admits",
            "not!a!valid!identifier".to_string(),
        ),
        ("a comma", "link,one".to_string()),
        ("a space", "link one".to_string()),
        ("a leading underscore", "_leading-underscore".to_string()),
        ("the empty value", String::new()),
        ("one past the pattern's length", past_the_length),
    ];

    // And rows along the operation whose decision is taken on the resource its identifier
    // names, with the kind each is granted on.
    let kind_scoped: Vec<KindScoped> = vec![
        (
            "DeleteLink",
            "/DeleteLink",
            "link",
            Box::new(|identifier: &str| json!({ "Identifier": identifier })),
        ),
        (
            "UpdateLink",
            "/UpdateLink",
            "link",
            Box::new(|identifier: &str| {
                json!({ "Identifier": identifier, "ResourceTypes": [RESOURCE_TYPES[0]] })
            }),
        ),
        (
            "ListAttachedLinks",
            "/ListAttachedLinks",
            "sink",
            Box::new(|identifier: &str| json!({ "SinkIdentifier": identifier })),
        ),
    ];

    for (operation, uri, kind, build) in &kind_scoped {
        for (why, identifier) in &unnameable {
            let case = format!("{operation} given {why}");
            let (status, refused) = call(&router, uri, &build(identifier), REGION).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected 403 AccessDeniedException, got {status} {refused:?}"
            );
            assert_eq!(
                refusal_message(&refused),
                expected_deny(operation, &kind_wildcard(REGION, kind)),
                "case {case:?}: expected the decision reported on the kind's scope, got \
                 {refused:?}"
            );
        }
    }

    // The decision discloses nothing about the store, and changed nothing: the stored
    // link still answers, and an identifier the pattern DOES admit is judged by the store
    // instead — the modelled not-found for the operations that resolve one.
    let (status, got) = call(
        &router,
        "/GetLink",
        &json!({ "Identifier": link_arn.clone() }),
        REGION,
    )
    .await;
    assert_eq!(
        status, 200,
        "the stored link must still answer, got {status} {got:?}"
    );
    let (status, refused) = call(
        &router,
        "/DeleteLink",
        &json!({ "Identifier": unknown }),
        REGION,
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&refused).as_str(),
            refusal_message(&refused)
        ),
        (
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND_MESSAGE.to_string()
        ),
        "a well-formed identifier naming no link: got {status} {refused:?}"
    );
}

#[tokio::test]
async fn an_identifier_of_the_other_resource_kind_is_refused_before_any_lookup() {
    let router = emulator();
    let sink_arn = create_sink_ok(&router, "demo-sink", REGION).await;
    let link_arn = create_link_ok(&router, &sink_arn, AKID, REGION).await;
    let unknown = "11111111-2222-3333-4444-555555555555";

    // Rows differ along the operation (and the member it names its identifier by),
    // along the resource kind that operation acts on, and along whether the wrongly
    // typed ARN names something STORED or nothing at all — which the refusal may not
    // disclose.
    let link_shaped: Vec<(&str, String)> = vec![
        ("a stored link's ARN", link_arn.clone()),
        (
            "a link ARN nothing was stored under",
            format!("arn:aws:oam:{REGION}:{ACCOUNT}:link/{unknown}"),
        ),
        (
            "a link ARN of another account",
            format!("arn:aws:oam:{REGION}:123456789012:link/{unknown}"),
        ),
    ];
    let sink_shaped: Vec<(&str, String)> = vec![
        ("a stored sink's ARN", sink_arn.clone()),
        (
            "a sink ARN nothing was stored under",
            format!("arn:aws:oam:{REGION}:{ACCOUNT}:sink/{unknown}"),
        ),
    ];

    for (why, identifier) in &link_shaped {
        let calls: Vec<(&str, &str, Value)> = vec![
            ("GetSink", "/GetSink", json!({ "Identifier": identifier })),
            (
                "DeleteSink",
                "/DeleteSink",
                json!({ "Identifier": identifier }),
            ),
            (
                "GetSinkPolicy",
                "/GetSinkPolicy",
                json!({ "SinkIdentifier": identifier }),
            ),
            (
                "PutSinkPolicy",
                "/PutSinkPolicy",
                json!({ "SinkIdentifier": identifier, "Policy": accepted_policy() }),
            ),
            (
                "ListAttachedLinks",
                "/ListAttachedLinks",
                json!({ "SinkIdentifier": identifier }),
            ),
            (
                "CreateLink",
                "/CreateLink",
                json!({
                    "LabelTemplate": "$AccountName",
                    "ResourceTypes": [RESOURCE_TYPES[1]],
                    "SinkIdentifier": identifier,
                }),
            ),
        ];
        for (operation, uri, body) in calls {
            let case = format!("{operation} given {why}");
            let (status, refused) = call(&router, uri, &body, REGION).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected 403 AccessDeniedException, got {status} {refused:?}"
            );
            assert_eq!(
                refusal_message(&refused),
                expected_deny(operation, identifier),
                "case {case:?}: expected the explicit-deny message, got {refused:?}"
            );
        }
    }

    for (why, identifier) in &sink_shaped {
        // `UpdateLink` is the one operation whose decision is NOT taken on the
        // identifier (see `update_link.rs`), so it is asserted there.
        let calls: Vec<(&str, &str, Value)> = vec![
            ("GetLink", "/GetLink", json!({ "Identifier": identifier })),
            (
                "DeleteLink",
                "/DeleteLink",
                json!({ "Identifier": identifier }),
            ),
        ];
        for (operation, uri, body) in calls {
            let case = format!("{operation} given {why}");
            let (status, refused) = call(&router, uri, &body, REGION).await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (403, "AccessDeniedException"),
                "case {case:?}: expected 403 AccessDeniedException, got {status} {refused:?}"
            );
            assert_eq!(
                refusal_message(&refused),
                expected_deny(operation, identifier),
                "case {case:?}: expected the explicit-deny message, got {refused:?}"
            );
        }
    }

    // The refusal discloses nothing: the stored link's ARN and an ARN nothing was
    // stored under earn messages that differ only in the identifier they were asked
    // about.
    let (_, stored) = call(
        &router,
        "/DeleteSink",
        &json!({ "Identifier": link_arn.clone() }),
        REGION,
    )
    .await;
    let absent_link = format!("arn:aws:oam:{REGION}:{ACCOUNT}:link/{unknown}");
    let (_, absent) = call(
        &router,
        "/DeleteSink",
        &json!({ "Identifier": absent_link.clone() }),
        REGION,
    )
    .await;
    assert_eq!(
        (
            refusal_message(&stored).replace(&link_arn, "<identifier>"),
            refusal_message(&absent).replace(&absent_link, "<identifier>")
        ),
        (
            expected_deny("DeleteSink", "<identifier>"),
            expected_deny("DeleteSink", "<identifier>")
        ),
        "a stored and an absent link must earn the same refusal: {stored:?} / {absent:?}"
    );

    // And nothing it refused was done: both resources are still there, and every
    // identifier form of the RIGHT kind still resolves as it did.
    for (case, uri, body, expected) in [
        (
            "the sink by its own ARN",
            "/GetSink",
            json!({ "Identifier": sink_arn.clone() }),
            200,
        ),
        (
            "the link by its own ARN",
            "/GetLink",
            json!({ "Identifier": link_arn.clone() }),
            200,
        ),
        (
            "the sink by its name",
            "/GetSink",
            json!({ "Identifier": "demo-sink" }),
            200,
        ),
        (
            "a sink id nothing was stored under",
            "/GetSink",
            json!({ "Identifier": unknown }),
            404,
        ),
        (
            "a link id nothing was stored under",
            "/GetLink",
            json!({ "Identifier": unknown }),
            404,
        ),
    ] {
        let (status, got) = call(&router, uri, &body, REGION).await;
        assert_eq!(
            status, expected,
            "case {case:?}: expected {expected}, got {status} {got:?}"
        );
    }

    // The tagging operations take an `Arn` that names EITHER kind, so neither kind is
    // the wrong one for them and neither is denied; `resource_tags.rs` asserts what
    // they answer for each.
}
