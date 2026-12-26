// SPDX-License-Identifier: CC0-1.0

//! What Amazon EMR SAYS when a string member carries a character outside the `@pattern`
//! its model declares for that member, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the
//! same bytes an SDK client sends. A security configuration is only ever read back through
//! `DescribeSecurityConfiguration` and `ListSecurityConfigurations`.
//!
//! THE RULE every table below asserts: a value a member's modelled `@pattern` does not
//! admit is refused HTTP 400 before any state is read or written, with the counted
//! validation envelope naming that member, echoing the submitted value and quoting the
//! expression — so the check runs on the READ path exactly as on the write path, nothing
//! has to be stored under the value for it to run, and every character the expression DOES
//! admit still travels end to end. The error identity is the served operation's own: Amazon
//! EMR's modelled client-input error where that operation declares one, the generic
//! validator's where it declares none.
//!
//! One class of member is outside these tables: a member that names a resource by an id
//! whose whole SHAPE the surface resolving it reads itself — the cluster id and the job flow
//! id — is refused by that reading rather than by the expression its target declares, so the
//! sentence is Amazon EMR's own member-named one. `tests/all/identifier_class_characters.rs`
//! owns those rows.

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{assert_refused, at, kept_alive_request, Emr};
use crate::refusal_messages::message;

/// The expression every `XmlString`-family shape of this model declares, as the MODEL
/// writes it (`smithy_query(query="shape", shape="XmlString")`, the target of
/// `CreateSecurityConfiguration$Name`, `DescribeSecurityConfiguration$Name`,
/// `DescribeCluster$ClusterId` and the element of `XmlStringList`): the printable range of
/// XML 1.0, with the planes above the Basic Multilingual Plane written as the UTF-16
/// surrogate-PAIR range that encodes them.
///
/// Spelled out here rather than read from the service, so a drift in what the service
/// enforces or quotes fails these cases.
pub(crate) const XML_STRING_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// Amazon EMR's own modelled client-input error, which every operation whose model declares
/// it answers a refused argument under.
const INVALID_REQUEST_EXCEPTION: &str = "InvalidRequestException";

/// The generic request validator's identity, which an operation declaring no client error
/// of its own keeps.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A security configuration document every accepted name below is stored with — the
/// smallest one `CreateSecurityConfiguration` takes, so these cases are about the NAME.
const DOCUMENT: &str = r#"{"EncryptionConfiguration":{}}"#;

/// `expression` as a clause PRINTS it: the body inside the `^`/`$` pair a whole-value
/// expression wraps it in, and the expression itself when it carries no such pair.
///
/// Derived here from the model's own text rather than written out per row, so the rows
/// state which expression the member declares and this states the one rendering under test.
fn printed(expression: &str) -> String {
    match expression
        .strip_prefix('^')
        .and_then(|body| body.strip_suffix('$'))
    {
        Some(body) => body.to_string(),
        None => expression.to_string(),
    }
}

/// The whole message a refusal of ONE value outside its member's expression states: the
/// framework's counted envelope, the submitted value, the member path the validating walk
/// names it by, and the `@pattern` requirement over the printed expression.
///
/// `pub(crate)` so a sibling suite that asserts this envelope is NOT the one a member of
/// another class gets states it through the same one rendering.
pub(crate) fn one_pattern_error(submitted: &str, member_path: &str) -> String {
    format!(
        "1 validation error detected: Value '{submitted}' at '{member_path}' failed to \
         satisfy constraint: Member must satisfy regular expression pattern: {}",
        printed(XML_STRING_PATTERN)
    )
}

/// Characters the expression does NOT admit.
///
/// SOURCE: the character class in [`XML_STRING_PATTERN`] — its lowest range opens at
/// `\u0020`, closes its second range at `\uFFFD`, and names `\r`, `\n` and `\t` on their
/// own, so every character here sits outside every range and is none of those three. The
/// rows take the character one below each published bound that has one, plus control
/// characters the issue behind this suite did not cite.
const OUTSIDE_THE_RANGE: [(&str, char); 4] = [
    ("one character below the lowest range", '\u{1F}'),
    ("a C0 control character", '\u{7}'),
    ("the NUL character", '\u{0}'),
    ("one character past the second range", '\u{FFFE}'),
];

/// Characters the expression DOES admit, spanning each published bound of each of its
/// ranges, one inside the astral range the surrogate pair encodes, and the three
/// whitespace characters the class names on their own.
///
/// SOURCE: the same character class.
const INSIDE_THE_RANGE: [(&str, char); 10] = [
    ("the lowest character the class names", '\u{20}'),
    ("a no-break space", '\u{A0}'),
    ("the top of the first range", '\u{D7FF}'),
    ("the bottom of the second range", '\u{E000}'),
    ("the top of the second range", '\u{FFFD}'),
    ("the first character the pair range encodes", '\u{10000}'),
    ("a character inside the astral range", '\u{1F600}'),
    ("the last character the pair range encodes", '\u{10FFFF}'),
    ("the carriage return it names", '\r'),
    ("the tab it names", '\t'),
];

/// Where in the text the character sits — the rule is about the character, not its
/// position, so each row is tried in every one of them.
fn placements(character: char) -> Vec<(&'static str, String)> {
    vec![
        ("alone", character.to_string()),
        ("leading", format!("{character}trailing-text")),
        ("inside", format!("no{character}go")),
        ("trailing", format!("leading-text{character}")),
    ]
}

/// The `ErrorCode` discriminator a refusal carries beside its sentence, if any.
fn error_code(payload: &Value) -> Option<&str> {
    payload.get("ErrorCode").and_then(Value::as_str)
}

/// Every security-configuration name this account holds, read back through the service's
/// own listing.
async fn stored_names(emr: &Emr) -> Vec<String> {
    let payload = emr.ok("ListSecurityConfigurations", json!({})).await;
    at(&payload, &["SecurityConfigurations"])
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.get("Name").and_then(Value::as_str).map(String::from))
        .collect()
}

/// THE RULE on the security-configuration plane: a `Name` outside the member's expression
/// is refused on the WRITE path and on the READ path alike, with one sentence, and nothing
/// is stored under it.
///
/// The rows span what the rule generalises over: five characters the class leaves out, each
/// at four positions in the text, across the three operations that address a configuration
/// by name.
#[tokio::test]
async fn a_name_outside_the_declared_range_is_refused_on_every_path_that_names_one() {
    let emr = Emr::new();
    // A configuration the account DOES hold throughout, so every refusal below is a
    // rejected value rather than a blanket refusal of the operation.
    emr.ok(
        "CreateSecurityConfiguration",
        json!({ "Name": "held-configuration", "SecurityConfiguration": DOCUMENT }),
    )
    .await;

    for (character, offender) in OUTSIDE_THE_RANGE {
        for (placement, name) in placements(offender) {
            let rows = [
                (
                    "CreateSecurityConfiguration",
                    json!({ "Name": &name, "SecurityConfiguration": DOCUMENT }),
                ),
                ("DescribeSecurityConfiguration", json!({ "Name": &name })),
                ("DeleteSecurityConfiguration", json!({ "Name": &name })),
            ];
            for (operation, body) in rows {
                let case = format!("{character} {placement} in a Name, on {operation}");
                let (status, payload) = emr.call(operation, body).await;
                assert_refused(&case, status, &payload, INVALID_REQUEST_EXCEPTION);
                assert_eq!(
                    message(&case, &payload),
                    one_pattern_error(&name, "name"),
                    "case {case:?}: unexpected message in {payload}"
                );
                assert_eq!(
                    error_code(&payload),
                    None,
                    "case {case:?}: a refused argument carries no ErrorCode, got {payload}"
                );
            }
        }
    }

    // Every create above stored nothing, and the configuration the account did hold is
    // still the only one it holds.
    assert_eq!(
        stored_names(&emr).await,
        vec!["held-configuration".to_string()],
        "case \"after the refusals\": no refused name may reach the store"
    );
}

/// THE OTHER HALF of the rule: every character the expression admits is accepted, stored
/// and read back unchanged, so the class the refusal teaches is the class that is enforced.
///
/// The rows span each published bound of each range the class names, a character inside the
/// astral range its surrogate pair encodes, and the three whitespace characters it names on
/// their own — each at every position in the name.
#[tokio::test]
async fn every_character_the_declared_range_admits_is_stored_and_reads_back() {
    let emr = Emr::new();
    let mut created: Vec<String> = Vec::new();

    for (character, admitted) in INSIDE_THE_RANGE {
        for (placement, name) in placements(admitted) {
            let case = format!("{character} {placement} in a Name");
            let reported = emr
                .ok(
                    "CreateSecurityConfiguration",
                    json!({ "Name": &name, "SecurityConfiguration": DOCUMENT }),
                )
                .await;
            assert_eq!(
                at(&reported, &["Name"]).as_str(),
                Some(name.as_str()),
                "case {case:?}: the create must report the submitted name, got {reported}"
            );
            let read = emr
                .ok("DescribeSecurityConfiguration", json!({ "Name": &name }))
                .await;
            assert_eq!(
                at(&read, &["Name"]).as_str(),
                Some(name.as_str()),
                "case {case:?}: the read must answer the stored name, got {read}"
            );
            assert_eq!(
                at(&read, &["SecurityConfiguration"]).as_str(),
                Some(DOCUMENT),
                "case {case:?}: the read must answer the stored document, got {read}"
            );
            created.push(name);
        }
    }

    let mut stored = stored_names(&emr).await;
    stored.sort();
    created.sort();
    assert_eq!(
        stored, created,
        "case \"the listing\": every admitted name must be the one the listing reports"
    );
}

/// THE RULE across the surface: the refusal is the served operation's own identity — Amazon
/// EMR's modelled client-input error where the operation declares one, the generic
/// validator's where it declares none — and the clause names the position the validating
/// walk reports, a collection's element included.
///
/// The rows span what the rule generalises over: both identities, a member of the
/// operation's own input shape and the elements of a collection member at two positions in
/// it, three string shapes of the model (`XmlString`, `XmlStringMaxLen256` and the element
/// of `XmlStringList`), and operations on the configuration, cluster and job-flow planes.
#[tokio::test]
async fn the_refusal_identity_and_the_member_path_follow_the_served_operation() {
    let emr = Emr::new();
    // A cluster the account holds, so the cancellation row below is answered for the step
    // id it names rather than for a cluster the service resolves none of.
    let cluster_id = emr.run_job_flow(kept_alive_request("declared-range")).await;
    let offender = '\u{1F}';
    let bad = format!("no{offender}go");
    // (case, operation, request, the member path the clause names, the error identity)
    let rows: [(&str, &str, Value, String, &str); 6] = [
        (
            "a configuration name on the write path",
            "CreateSecurityConfiguration",
            json!({ "Name": &bad, "SecurityConfiguration": DOCUMENT }),
            "name".to_string(),
            INVALID_REQUEST_EXCEPTION,
        ),
        (
            "a configuration name on the read path",
            "DescribeSecurityConfiguration",
            json!({ "Name": &bad }),
            "name".to_string(),
            INVALID_REQUEST_EXCEPTION,
        ),
        (
            "a step id a cancellation names, on an operation that declares a client error",
            "CancelSteps",
            json!({ "ClusterId": &cluster_id, "StepIds": [&bad] }),
            "stepIds.1.member".to_string(),
            INVALID_REQUEST_EXCEPTION,
        ),
        (
            "a cluster name, on an operation that declares no client error",
            "RunJobFlow",
            json!({
                "Name": &bad,
                "Instances": { "InstanceCount": 1, "MasterInstanceType": "m5.xlarge" },
            }),
            "name".to_string(),
            VALIDATION_EXCEPTION,
        ),
        (
            "the first element of a collection member",
            "TerminateJobFlows",
            json!({ "JobFlowIds": [&bad] }),
            "jobFlowIds.1.member".to_string(),
            VALIDATION_EXCEPTION,
        ),
        (
            "the second element of a collection member",
            "SetVisibleToAllUsers",
            json!({ "JobFlowIds": ["j-2AKJHE8T6QQQQ", &bad], "VisibleToAllUsers": true }),
            "jobFlowIds.2.member".to_string(),
            VALIDATION_EXCEPTION,
        ),
    ];

    for (case, operation, body, member_path, identity) in rows {
        let (status, payload) = emr.call(operation, body).await;
        assert_refused(case, status, &payload, identity);
        assert_eq!(
            message(case, &payload),
            one_pattern_error(&bad, &member_path),
            "case {case:?}: unexpected message in {payload}"
        );
    }
}

/// A value the expression admits goes through even when an EARLIER call was refused, and a
/// refused read tells a caller nothing about what is stored: the refusal of one request
/// leaves the surface able to take the next.
#[tokio::test]
async fn a_refused_value_does_not_stop_the_next_request() {
    let emr = Emr::new();
    let refused = "before\u{1F}after";

    let (status, payload) = emr
        .call(
            "CreateSecurityConfiguration",
            json!({ "Name": refused, "SecurityConfiguration": DOCUMENT }),
        )
        .await;
    assert_refused(
        "the refused name",
        status,
        &payload,
        INVALID_REQUEST_EXCEPTION,
    );

    let accepted = "before after";
    emr.ok(
        "CreateSecurityConfiguration",
        json!({ "Name": accepted, "SecurityConfiguration": DOCUMENT }),
    )
    .await;
    assert_eq!(
        stored_names(&emr).await,
        vec![accepted.to_string()],
        "case \"after the refusal\": only the admitted name is stored"
    );

    // The read path still refuses the rejected value rather than reporting it absent, so
    // the member check holds whether or not anything matching is stored.
    let (status, payload) = emr
        .call("DescribeSecurityConfiguration", json!({ "Name": refused }))
        .await;
    assert_refused(
        "the refused read",
        status,
        &payload,
        INVALID_REQUEST_EXCEPTION,
    );
    assert_eq!(
        message("the refused read", &payload),
        one_pattern_error(refused, "name"),
        "case \"the refused read\": unexpected message in {payload}"
    );
}
