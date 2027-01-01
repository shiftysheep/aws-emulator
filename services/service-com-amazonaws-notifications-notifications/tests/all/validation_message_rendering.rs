// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a `ValidationException` the boundary validator raised,
//! driven over HTTP through the same multi-service router the emulator boots in
//! production.
//!
//! The rules under test here, each in its own table:
//!
//! * EVERY constraint a PRESENT member broke — a numeric bound (`@range`), a length bound
//!   (`@length`), an enumerated type's value set and a regular expression (`@pattern`)
//!   alike — is stated against the member that failed and the requirement it broke, and
//!   NEVER renders the value that was submitted, so two different rejected values at one
//!   member produce the SAME message and a caller's own bytes never travel back out in an
//!   error body;
//! * a `@pattern` requirement quotes the expression without the `^`/`$` anchors the model
//!   wraps it in, and the expression it quotes is the one the front door decides by;
//! * an enumerated type's value SET is listed in the order this front door walks its own
//!   table of the admissible values, which belongs to the type and not to the member
//!   carrying it;
//! * a MAP member carrying more entries than its `@length` maximum is stated as the
//!   schema layer's property-count finding over the count submitted and the modelled
//!   maximum, not as a member-length clause.
//!
//! A member ABSENT from the request is the one clause that still states a value half: the
//! `Value null at '<member>'` the framework writes for it, which is a fact of the
//! request's shape rather than a rendering of anything a caller sent.
//!
//! The range table spans every operation of this service that binds a `maxResults` with a
//! modelled `@range`, so the rows differ in the bounds themselves (`3..3`, `1..100`,
//! `1..1000`), in whether the operation is implemented or still answers the scaffold's
//! 501, and in whether it carries required members beside the page size. Each row is
//! exercised at both bounds, one step outside each bound, and far outside each bound.
//! Catalog source: `smithy_query(query="operation",operation="ListNotificationHubs,
//! ListNotificationConfigurations,ListChannels,ListEventRules",
//! model_path="services/service-com-amazonaws-notifications-notifications/smithy-model/com-amazonaws-notifications-notifications.json")`,
//! whose `input.maxResults` carries `{"httpQuery":"maxResults","range":{...}}` for each.
//!
//! The pattern table spans the patterned members of this service that an implemented
//! operation can be refused on alone, so the rows differ in the expression (an ARN, a
//! name alphabet, a dotted source, a Region, a pagination token), in where the member
//! travels (a URI label, a query parameter, a request body) and in what makes the value
//! fail it. Catalog source: `smithy_query(query="shape",shape="NotificationConfigurationArn,
//! NotificationConfigurationName,Source,ChannelArn,NextToken,Region,EventRuleArn",
//! model_path="services/service-com-amazonaws-notifications-notifications/smithy-model/com-amazonaws-notifications-notifications.json")`.

use serde_json::Value;

// The HTTP harness this suite drives the service through, shared with every other
// suite in this crate.
use crate::harness::{encode_path_label, error_code, Emulator};

/// The member every row's page size is bound to, which is also the path the validating
/// walk reports a violation of it at.
const PAGE_SIZE_MEMBER: &str = "maxResults";

/// A `NotificationConfigurationArn` satisfying the pattern the model declares for it
/// (`^arn:[a-z-]{3,10}:notifications::[0-9]{12}:configuration/[a-z0-9]{27}$`), so a row
/// that requires one is refused for its page size alone and not for the ARN too.
const CONFIGURATION_ARN: &str =
    "arn:aws:notifications::123456789012:configuration/abcdefghij0123456789abcdefg";

/// One operation that binds a `maxResults` with a modelled `@range`.
struct RangedPage {
    case: &'static str,
    /// The `@http` URI the model binds the operation to.
    path: &'static str,
    /// Whether the operation also requires a `notificationConfigurationArn` query
    /// member, which the request then carries as [`CONFIGURATION_ARN`].
    requires_configuration_arn: bool,
    /// The `@range` the model declares on `maxResults`.
    min: i64,
    max: i64,
}

/// Catalog source: the `maxResults` member of each operation's input shape (see the
/// module header's `smithy_query` call).
const RANGED_PAGES: &[RangedPage] = &[
    RangedPage {
        case: "ListNotificationHubs — a range pinned to a single permitted value",
        path: "/notification-hubs",
        requires_configuration_arn: false,
        min: 3,
        max: 3,
    },
    RangedPage {
        case: "ListNotificationConfigurations — a hundred-wide range, implemented",
        path: "/notification-configurations",
        requires_configuration_arn: false,
        min: 1,
        max: 100,
    },
    RangedPage {
        case: "ListChannels — a hundred-wide range beside a required member",
        path: "/channels",
        requires_configuration_arn: true,
        min: 1,
        max: 100,
    },
    RangedPage {
        case: "ListEventRules — a thousand-wide range beside a required member",
        path: "/event-rules",
        requires_configuration_arn: true,
        min: 1,
        max: 1000,
    },
];

impl RangedPage {
    /// The listing request for one page size.
    fn uri(&self, requested: i64) -> String {
        if self.requires_configuration_arn {
            format!(
                "{}?notificationConfigurationArn={CONFIGURATION_ARN}&{PAGE_SIZE_MEMBER}={requested}",
                self.path
            )
        } else {
            format!("{}?{PAGE_SIZE_MEMBER}={requested}", self.path)
        }
    }

    /// Page sizes below the declared minimum: one step under it, two steps under it,
    /// and far under it (zero or negative, which no bound admits).
    fn below_minimum(&self) -> Vec<i64> {
        vec![self.min - 1, self.min - 2, self.min - 1_000]
    }

    /// Page sizes above the declared maximum: one step over it, two steps over it, and
    /// far over it.
    fn above_maximum(&self) -> Vec<i64> {
        vec![self.max + 1, self.max + 2, self.max + 10_000]
    }
}

/// The `message` member of an error body, or `None` for a body that carries none (a
/// successful response, or the scaffold's own 501 envelope).
fn stated_message(response: &Value) -> Option<&str> {
    response["message"].as_str()
}

/// The `message` member of an error body, which an error response must carry.
fn message(case: &str, response: &Value) -> String {
    stated_message(response)
        .unwrap_or_else(|| panic!("case {case:?}: an error body carries a message, got {response:?}"))
        .to_string()
}

/// The whole message a single-clause refusal of a page size BELOW its range states.
fn below_minimum_message(min: i64) -> String {
    format!(
        "1 validation error detected: Value at '{PAGE_SIZE_MEMBER}' failed to satisfy \
         constraint: Member must have value greater than or equal to {min}"
    )
}

/// The whole message a single-clause refusal of a page size ABOVE its range states.
fn above_maximum_message(max: i64) -> String {
    format!(
        "1 validation error detected: Value at '{PAGE_SIZE_MEMBER}' failed to satisfy \
         constraint: Member must have value less than or equal to {max}"
    )
}

/// RULE: a page size outside the `@range` the model declares is refused with the
/// modelled `ValidationException` (HTTP 400) whose message names the member and the
/// bound it broke — and nothing of the number submitted, so every rejected value past
/// one bound reads identically.
#[tokio::test]
async fn a_page_size_outside_its_range_is_refused_naming_the_bound_and_not_the_value() {
    let emulator = Emulator::new();

    for page in RANGED_PAGES {
        for (direction, requested, expected) in page
            .below_minimum()
            .into_iter()
            .map(|requested| ("below the minimum", requested, below_minimum_message(page.min)))
            .chain(
                page.above_maximum()
                    .into_iter()
                    .map(|requested| ("above the maximum", requested, above_maximum_message(page.max))),
            )
        {
            let case = format!("{} / {direction} / maxResults={requested}", page.case);
            let (status, refused) = emulator.send("GET", &page.uri(requested), None).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a page size outside its range is refused with the modelled 400, got {refused:?}"
            );
            assert!(
                error_code(&refused).contains("ValidationException"),
                "case {case:?}: that refusal is a ValidationException, got {refused:?}"
            );
            let stated = message(&case, &refused);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected message {expected:?}, got {stated:?}"
            );
            assert!(
                !stated.contains(&format!("'{requested}'")),
                "case {case:?}: the message must not render the submitted value, got {stated:?}"
            );
        }
    }
}

/// RULE: each published bound of the range is itself permitted, so the refusal above is
/// the bound being broken and not the member being present. A bound that the operation
/// implements answers 200; one whose operation is still a scaffold answers its own 501 —
/// either way the request is not refused as invalid.
#[tokio::test]
async fn each_published_bound_of_a_page_size_is_accepted() {
    let emulator = Emulator::new();

    for page in RANGED_PAGES {
        for requested in [page.min, page.max] {
            let case = format!("{} / at the bound / maxResults={requested}", page.case);
            let (status, response) = emulator.send("GET", &page.uri(requested), None).await;
            assert_ne!(
                status, 400,
                "case {case:?}: a page size AT a published bound is not a validation failure, got {response:?}"
            );
            assert!(
                stated_message(&response)
                    .is_none_or(|stated| !stated.contains(PAGE_SIZE_MEMBER)),
                "case {case:?}: nothing is stated about the page size, got {response:?}"
            );
        }
    }
}

/// RULE (the positive control of the listing the rule was found on): the one page size
/// `ListNotificationHubs` permits is served, and the required `notificationHubs` member
/// is reported.
#[tokio::test]
async fn the_one_permitted_page_size_of_the_hub_listing_is_served() {
    let emulator = Emulator::new();
    let page = &RANGED_PAGES[0];

    for requested in [page.min, page.max] {
        let case = format!("the hub listing at maxResults={requested}");
        let (status, listed) = emulator.send("GET", &page.uri(requested), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the permitted page size is served, got {listed:?}"
        );
        assert!(
            listed["notificationHubs"].is_array(),
            "case {case:?}: the listing reports the required notificationHubs member, got {listed:?}"
        );
    }
}

/// The clause this service states for one violated `@pattern`: the member and the
/// expression a value has to satisfy, with nothing of the submitted value.
fn pattern_clause(member: &str, expression: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {expression}"
    )
}

/// RULE: the one clause that still states a value half is the one for a member ABSENT from
/// the request — the `null` the request's shape states, which is no rendering of a
/// submitted value — and two violations in one request make ONE envelope whose clauses are
/// each worded by their own class.
#[tokio::test]
async fn an_absent_member_is_stated_as_null_and_two_violations_make_one_envelope() {
    let emulator = Emulator::new();

    // An absent required member: there is no submitted value to state. Asserted on
    // `RegisterNotificationHub`, whose `notificationHubRegion` the model marks
    // `@required` in the request body.
    let case = "an absent required member";
    let (status, refused) = emulator
        .send("POST", "/notification-hubs", Some(serde_json::json!({})))
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: an absent required member is refused with 400, got {refused:?}"
    );
    let stated = message(case, &refused);
    assert_eq!(
        stated,
        "1 validation error detected: Value null at 'notificationHubRegion' failed to \
         satisfy constraint: Member must not be null",
        "case {case:?}: the absent-member form is unchanged, got {stated:?}"
    );

    // Two classes in one request: one envelope, each clause worded by its own class,
    // neither quoting what was submitted. The asterisks are what the modelled
    // `^[\w+-/=]+$` refuses — its `+-/` is a range over `+,-.` and `/`, so `*` sits just
    // below it — and they survive the query string as sent.
    let case = "a page size out of range beside a token outside its pattern";
    let offending = "not*a*token";
    let (status, refused) = emulator
        .send(
            "GET",
            &format!("/notification-hubs?maxResults=7&nextToken={offending}"),
            None,
        )
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: both violations are refused with 400, got {refused:?}"
    );
    let stated = message(case, &refused);
    assert!(
        stated.starts_with("2 validation errors detected: "),
        "case {case:?}: two violations make one two-clause envelope, got {stated:?}"
    );
    assert!(
        stated.contains(
            "Value at 'maxResults' failed to satisfy constraint: Member must have value less \
             than or equal to 3"
        ),
        "case {case:?}: the range clause withholds the submitted value, got {stated:?}"
    );
    assert!(
        stated.contains(&pattern_clause("nextToken", r"[\w+-/=]+")),
        "case {case:?}: the pattern clause withholds the submitted value, got {stated:?}"
    );
    assert!(
        !stated.contains("'7'") && !stated.contains(offending),
        "case {case:?}: neither rejected value is anywhere in the message, got {stated:?}"
    );
}

/// RULE: a listing the service does hold state for keeps serving after a refusal — a
/// refused request changes nothing. Asserted on the one list operation whose page size
/// the configuration ARN does not gate.
#[tokio::test]
async fn a_refused_page_size_changes_nothing_the_listing_reports() {
    let emulator = Emulator::new();
    let page = &RANGED_PAGES[0];

    let (_, before) = emulator.send("GET", page.path, None).await;
    let (status, _) = emulator.send("GET", &page.uri(page.max + 1), None).await;
    assert_eq!(status, 400, "the refused page size is refused");
    let (status, after) = emulator.send("GET", page.path, None).await;
    assert_eq!(status, 200, "a listing after a refusal answers 200, got {after:?}");
    assert_eq!(
        before, after,
        "a refused request must not change what the next listing reports, got {after:?}"
    );
}

/// One request refused for ONE patterned member, and how that refusal must read.
struct PatternedMember {
    case: &'static str,
    method: &'static str,
    /// The request URI, with the offending value already in it where the member is a
    /// `@httpLabel` or an `@httpQuery`.
    uri: String,
    /// The request body, where the member travels in it.
    body: Option<Value>,
    /// The path the validating walk reports the violation at.
    member: &'static str,
    /// The `@pattern` the model declares, as written — anchors included.
    modelled: &'static str,
    /// The value the request carries at `member`, which the message must NOT contain.
    offending: &'static str,
}

/// The expression a clause for this member must quote: the model's pattern with the
/// leading `^` and trailing `$` dropped, and nothing else changed.
fn unanchored(modelled: &str) -> &str {
    modelled
        .strip_prefix('^')
        .and_then(|body| body.strip_suffix('$'))
        .unwrap_or(modelled)
}

/// The patterned-member table. Rows differ in the expression, in where the member
/// travels (URI label, query parameter, request body), and in what makes the value fail
/// it — a shape that is not an ARN at all, an ARN of the wrong service, an ARN of the
/// wrong resource depth, a character outside a name's alphabet, a source missing its
/// `aws.` prefix, an upper-cased Region, a token outside its word-character class.
/// Catalog source: the shapes named in this module's header.
fn patterned_members() -> Vec<PatternedMember> {
    const CONFIGURATION_ARN_PATTERN: &str =
        r"^arn:[a-z-]{3,10}:notifications::[0-9]{12}:configuration/[a-z0-9]{27}$";
    const EVENT_RULE_ARN_PATTERN: &str = r"^arn:[a-z-]{3,10}:notifications::[0-9]{12}:configuration/[a-z0-9]{27}/rule/[a-z0-9]{27}$";
    const CHANNEL_ARN_PATTERN: &str = r"^arn:[a-z-]{3,10}:(chatbot|consoleapp|notifications-contacts):[a-zA-Z0-9-]*:[0-9]{12}:[a-zA-Z0-9-_.@]+/[a-zA-Z0-9/_.@:-]+$";
    const NAME_PATTERN: &str = r"^[A-Za-z0-9_\-]+$";
    const SOURCE_PATTERN: &str = r"^aws.([a-z0-9\-])+$";
    const REGION_PATTERN: &str = r"^([a-z]{1,4})-([a-z]{1,15}-)+([0-9])$";
    const NEXT_TOKEN_PATTERN: &str = r"^[\w+-/=]+$";

    // A configuration ARN that satisfies its pattern, for the rows whose refusal must
    // come from another member.
    const VALID_CONFIGURATION_ARN: &str =
        "arn:aws:notifications::123456789012:configuration/abcdefghij0123456789abcdefg";

    let mut rows = Vec::new();

    for (case, offending) in [
        ("a configuration arn that is not an arn at all", "not-a-valid-arn"),
        (
            "a configuration arn naming another service",
            "arn:aws:sns::123456789012:configuration/abcdefghij0123456789abcdefg",
        ),
        (
            "a configuration arn whose id segment is too short",
            "arn:aws:notifications::123456789012:configuration/tooshort",
        ),
    ] {
        rows.push(PatternedMember {
            case,
            method: "GET",
            uri: format!("/notification-configurations/{}", encode_path_label(offending)),
            body: None,
            member: "arn",
            modelled: CONFIGURATION_ARN_PATTERN,
            offending,
        });
    }

    for (case, offending) in [
        ("a name carrying spaces and punctuation", "sim2real behav 1!"),
        ("a name carrying dots", "name.with.dots"),
    ] {
        rows.push(PatternedMember {
            case,
            method: "POST",
            uri: "/notification-configurations".to_string(),
            body: Some(serde_json::json!({ "name": offending, "description": "x" })),
            member: "name",
            modelled: NAME_PATTERN,
            offending,
        });
    }

    for (case, offending) in [
        ("a source missing the aws. prefix", "ec2"),
        ("a source whose prefix is upper-cased", "AWS.ec2"),
    ] {
        rows.push(PatternedMember {
            case,
            method: "POST",
            uri: "/event-rules".to_string(),
            body: Some(serde_json::json!({
                "notificationConfigurationArn": VALID_CONFIGURATION_ARN,
                "source": offending,
                "eventType": "Demo Event",
                "regions": ["us-east-1"],
            })),
            member: "source",
            modelled: SOURCE_PATTERN,
            offending,
        });
    }

    for (case, offending) in [
        (
            "a channel arn of a service that is no channel type",
            "arn:aws:sns:us-west-2:123456789012:not-a-supported-channel-type",
        ),
        (
            "a channel arn of a supported type with no resource path",
            "arn:aws:chatbot:us-west-2:123456789012:channel",
        ),
    ] {
        rows.push(PatternedMember {
            case,
            method: "POST",
            uri: format!("/channels/associate/{}", encode_path_label(offending)),
            body: Some(
                serde_json::json!({ "notificationConfigurationArn": VALID_CONFIGURATION_ARN }),
            ),
            member: "arn",
            modelled: CHANNEL_ARN_PATTERN,
            offending,
        });
    }

    rows.push(PatternedMember {
        case: "an event-rule arn that stops at its configuration",
        method: "GET",
        uri: format!(
            "/event-rules/{}",
            encode_path_label(VALID_CONFIGURATION_ARN)
        ),
        body: None,
        member: "arn",
        modelled: EVENT_RULE_ARN_PATTERN,
        offending: VALID_CONFIGURATION_ARN,
    });

    rows.push(PatternedMember {
        case: "an upper-cased Region",
        method: "POST",
        uri: "/notification-hubs".to_string(),
        body: Some(serde_json::json!({ "notificationHubRegion": "US-EAST-1" })),
        member: "notificationHubRegion",
        modelled: REGION_PATTERN,
        offending: "US-EAST-1",
    });

    rows.push(PatternedMember {
        case: "a pagination token outside its word-character class",
        method: "GET",
        uri: "/notification-hubs?nextToken=not*a*token".to_string(),
        body: None,
        member: "nextToken",
        modelled: NEXT_TOKEN_PATTERN,
        offending: "not*a*token",
    });

    rows
}

/// RULE: a value outside the `@pattern` its member declares is refused with the modelled
/// `ValidationException` (HTTP 400) whose message names the member and the expression the
/// value had to satisfy — the model's pattern WITHOUT the `^`/`$` anchors that make the
/// match total — and nothing of the value that was submitted.
#[tokio::test]
async fn a_value_outside_its_pattern_is_refused_naming_the_unanchored_expression_only() {
    let emulator = Emulator::new();

    for row in patterned_members() {
        let case = row.case;
        let (status, refused) = emulator.send(row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside its pattern is refused with the modelled 400, got {refused:?}"
        );
        assert!(
            error_code(&refused).contains("ValidationException"),
            "case {case:?}: that refusal is a ValidationException, got {refused:?}"
        );
        let stated = message(case, &refused);
        let expected = format!(
            "1 validation error detected: {}",
            pattern_clause(row.member, unanchored(row.modelled))
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains(row.offending),
            "case {case:?}: the message must not render the submitted value, got {stated:?}"
        );
        assert!(
            !stated.contains("pattern: ^") && !stated.ends_with('$'),
            "case {case:?}: the expression must carry neither anchor, got {stated:?}"
        );
    }
}

/// RULE: a member modelled as a MAP carrying more entries than its `@length` maximum is
/// refused as a schema finding about the object's property count — the count the request
/// submitted and the maximum the model declares — rather than as a member-length clause,
/// and nothing is written.
#[tokio::test]
async fn a_tag_map_past_its_maximum_is_refused_as_an_object_with_too_many_properties() {
    let emulator = Emulator::new();

    // Catalog source: `TagMap`, `@length(min 0, max 200)` — see the module header's
    // `smithy_query`. The rows differ in how far past the maximum the request goes.
    const MAX_ENTRIES: usize = 200;
    let arn = "arn:aws:notifications::123456789012:configuration/abcdefghij0123456789abcdefg";

    for submitted in [MAX_ENTRIES + 1, MAX_ENTRIES + 2, MAX_ENTRIES * 3] {
        let case = format!("{submitted} tag entries against a maximum of {MAX_ENTRIES}");
        let tags: serde_json::Map<String, Value> = (0..submitted)
            .map(|index| (format!("key-{index}"), Value::String(index.to_string())))
            .collect();
        let (status, refused) = emulator
            .send(
                "POST",
                &format!("/tags/{}", encode_path_label(arn)),
                Some(serde_json::json!({ "tags": tags })),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a map past its maximum is refused with the modelled 400, got {refused:?}"
        );
        assert!(
            error_code(&refused).contains("ValidationException"),
            "case {case:?}: that refusal is a ValidationException, got {refused:?}"
        );
        let stated = message(&case, &refused);
        let expected = format!(
            "[object has too many properties (found {submitted} but schema requires at most \
             {MAX_ENTRIES})]"
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains("validation error") && !stated.contains("entries'"),
            "case {case:?}: the member-length clause must not be stated, got {stated:?}"
        );
    }

    // A map AT the maximum is not a schema failure: the request gets as far as the
    // handler, which answers the modelled 404 for an arn no configuration is stored
    // under.
    let at_bound: serde_json::Map<String, Value> = (0..MAX_ENTRIES)
        .map(|index| (format!("key-{index}"), Value::String(index.to_string())))
        .collect();
    let (status, response) = emulator
        .send(
            "POST",
            &format!("/tags/{}", encode_path_label(arn)),
            Some(serde_json::json!({ "tags": at_bound })),
        )
        .await;
    assert_eq!(
        status, 404,
        "case at the maximum: a map AT the bound is no schema failure, got {status} {response:?}"
    );
}

/// RULE: a constraint broken by an ELEMENT of a collection is stated at the COLLECTION
/// member — no position and no `member` step — with every requirement the element shape
/// declares nested inside the clause, not just the one that failed: the member the request
/// names is the collection, and what every element of it has to satisfy is the element
/// shape's whole set. Two offending elements of one collection are one validation error
/// about one member.
///
/// Catalog source: `smithy_query(query="shape",shape="Regions",
/// model_path="services/service-com-amazonaws-notifications-notifications/smithy-model/com-amazonaws-notifications-notifications.json")`,
/// whose member targets `Region` with `@length(2..25)` and
/// `@pattern("^([a-z]{1,4})-([a-z]{1,15}-)+([0-9])$")`.
#[tokio::test]
async fn an_offending_element_is_stated_at_its_collection_with_the_elements_whole_set() {
    let emulator = Emulator::new();

    // The rows differ in WHICH of the element shape's constraints the request breaks, in how
    // many elements break one, and in whether the collection also carries a value that
    // satisfies every constraint — none of which the clause may depend on.
    let rows: [(&str, Vec<&str>); 5] = [
        (
            "one element one character past the element maximum",
            vec!["us-abcdefghijklmno-abcde-1"],
        ),
        ("one element outside the element pattern", vec!["US-EAST-1"]),
        (
            "one element under the element minimum and outside its pattern",
            vec!["x"],
        ),
        (
            "two offending elements, each breaking a different constraint",
            vec!["US-EAST-1", "x"],
        ),
        (
            "an offending element beside one that satisfies every constraint",
            vec!["us-east-1", "US-EAST-1"],
        ),
    ];

    let expected = format!(
        "1 validation error detected: Value at 'regions' failed to satisfy constraint: Member \
         must satisfy constraint: [Member must have length less than or equal to 25, Member \
         must have length greater than or equal to 2, Member must satisfy regular expression \
         pattern: {}]",
        unanchored(r"^([a-z]{1,4})-([a-z]{1,15}-)+([0-9])$")
    );

    for (case, regions) in rows {
        let (status, refused) = emulator
            .send(
                "POST",
                "/event-rules",
                Some(serde_json::json!({
                    "notificationConfigurationArn": CONFIGURATION_ARN,
                    "source": "aws.ec2",
                    "eventType": "Demo Event",
                    "regions": regions,
                })),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: an offending element is refused with the modelled 400, got {refused:?}"
        );
        assert!(
            error_code(&refused).contains("ValidationException"),
            "case {case:?}: that refusal is a ValidationException, got {refused:?}"
        );
        let stated = message(case, &refused);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
        for offending in &regions {
            assert!(
                !stated.contains(&format!("'{offending}'")),
                "case {case:?}: the message must not render the submitted value, got {stated:?}"
            );
        }
    }
}

/// One request refused for ONE member outside its `@length` bound, and the requirement that
/// refusal must state.
struct BoundedMember {
    case: &'static str,
    method: &'static str,
    /// The request URI, with the offending value already in it where the member is a
    /// `@httpLabel` or an `@httpQuery`.
    uri: String,
    /// The request body, where the member travels in it.
    body: Option<Value>,
    /// The path the validating walk reports the violation at.
    member: &'static str,
    /// The requirement the clause states, as the framework words the bound that broke.
    requirement: String,
    /// The value the request carries at `member`, which the message must NOT contain —
    /// `None` for a member whose value is a collection with no text of its own.
    offending: Option<String>,
}

/// A `ManagedNotificationConfigurationOsArn` satisfying the pattern the model declares for
/// it, so a row that requires one is refused for the member under test alone.
const MANAGED_CONFIGURATION_ARN: &str = "arn:aws:notifications::123456789012:managed-notification-configuration/category/AWS-Health/sub-category/Billing";

/// A `ManagedNotificationChildEventArn` satisfying its pattern: the managed configuration
/// ARN with the `/event/<id>/child-event/<id>` segments the model appends.
const MANAGED_CHILD_EVENT_ARN: &str = "arn:aws:notifications::123456789012:managed-notification-configuration/category/AWS-Health/sub-category/Billing/event/abcdefghij0123456789abcdefg/child-event/zyxwvutsrq9876543210zyxwvut";

/// The length-bounded-member table. Rows differ in the bound itself (a list's floor of 1,
/// and ceilings of 25, 36, 64, 128, 256 and 4096), in the shape the bound is on (a string
/// and a LIST, which has no text of its own to quote), in which direction the bound was
/// broken, and in where the member travels (a request body, a URI label, a query
/// parameter). Catalog source:
/// `smithy_query(query="operation",operation="CreateEventRule,CreateNotificationConfiguration,
/// DeregisterNotificationHub,ListChannels,ListNotificationConfigurations",
/// model_path="services/service-com-amazonaws-notifications-notifications/smithy-model/com-amazonaws-notifications-notifications.json")`,
/// whose input members carry the `length` bounds each row names.
fn length_bounded_members() -> Vec<BoundedMember> {
    /// The ceiling clause for one bound.
    fn at_most(max: usize) -> String {
        format!("Member must have length less than or equal to {max}")
    }

    let over_long_event_type = "a".repeat(129);
    let over_long_source = format!("aws.{}", "a".repeat(33));
    let over_long_pattern = "a".repeat(4097);
    let over_long_name = "n".repeat(65);
    let over_long_description = "d".repeat(257);
    // 26 characters, one past `Region`'s maximum, and inside its `@pattern` so the length
    // is the only requirement the value breaks.
    let over_long_region = "us-abcdefghijklmno-abcde-1".to_string();
    let over_long_token = "A".repeat(4097);

    vec![
        BoundedMember {
            case: "an eventType one character past its maximum",
            method: "POST",
            uri: "/event-rules".to_string(),
            body: Some(serde_json::json!({
                "notificationConfigurationArn": CONFIGURATION_ARN,
                "source": "aws.ec2",
                "eventType": over_long_event_type,
                "regions": ["us-east-1"],
            })),
            member: "eventType",
            requirement: at_most(128),
            offending: Some(over_long_event_type.clone()),
        },
        BoundedMember {
            case: "a source one character past its maximum",
            method: "POST",
            uri: "/event-rules".to_string(),
            body: Some(serde_json::json!({
                "notificationConfigurationArn": CONFIGURATION_ARN,
                "source": over_long_source,
                "eventType": "Demo Event",
                "regions": ["us-east-1"],
            })),
            member: "source",
            requirement: at_most(36),
            offending: Some(over_long_source.clone()),
        },
        BoundedMember {
            case: "an eventPattern one character past its maximum",
            method: "POST",
            uri: "/event-rules".to_string(),
            body: Some(serde_json::json!({
                "notificationConfigurationArn": CONFIGURATION_ARN,
                "source": "aws.ec2",
                "eventType": "Demo Event",
                "eventPattern": over_long_pattern,
                "regions": ["us-east-1"],
            })),
            member: "eventPattern",
            requirement: at_most(4096),
            offending: Some(over_long_pattern.clone()),
        },
        BoundedMember {
            case: "an empty regions list, under the floor its list declares",
            method: "POST",
            uri: "/event-rules".to_string(),
            body: Some(serde_json::json!({
                "notificationConfigurationArn": CONFIGURATION_ARN,
                "source": "aws.ec2",
                "eventType": "Demo Event",
                "regions": [],
            })),
            member: "regions",
            requirement: "Member must have length greater than or equal to 1".to_string(),
            offending: None,
        },
        BoundedMember {
            case: "a configuration name one character past its maximum",
            method: "POST",
            uri: "/notification-configurations".to_string(),
            body: Some(serde_json::json!({ "name": over_long_name, "description": "x" })),
            member: "name",
            requirement: at_most(64),
            offending: Some(over_long_name.clone()),
        },
        BoundedMember {
            case: "a description one character past its maximum",
            method: "POST",
            uri: "/notification-configurations".to_string(),
            body: Some(
                serde_json::json!({ "name": "lengthy", "description": over_long_description }),
            ),
            member: "description",
            requirement: at_most(256),
            offending: Some(over_long_description.clone()),
        },
        BoundedMember {
            case: "a Region label one character past its maximum",
            method: "DELETE",
            uri: format!(
                "/notification-hubs/{}",
                encode_path_label(&over_long_region)
            ),
            body: None,
            member: "notificationHubRegion",
            requirement: at_most(25),
            offending: Some(over_long_region.clone()),
        },
        BoundedMember {
            case: "a pagination token one character past its maximum",
            method: "GET",
            uri: format!(
                "/channels?notificationConfigurationArn={CONFIGURATION_ARN}&nextToken={over_long_token}"
            ),
            body: None,
            member: "nextToken",
            requirement: at_most(4096),
            offending: Some(over_long_token.clone()),
        },
        BoundedMember {
            case: "a listing filter's source one character past its maximum",
            method: "GET",
            uri: format!("/notification-configurations?eventRuleSource={over_long_source}"),
            body: None,
            member: "eventRuleSource",
            requirement: at_most(36),
            offending: Some(over_long_source),
        },
    ]
}

/// RULE: a value outside the `@length` bound its member declares is refused with the
/// modelled `ValidationException` (HTTP 400) whose message names the member and the bound it
/// broke — and nothing of the value that was submitted, however long that value was.
#[tokio::test]
async fn a_value_outside_its_length_bound_is_refused_naming_the_bound_and_not_the_value() {
    let emulator = Emulator::new();

    for row in length_bounded_members() {
        let case = row.case;
        let (status, refused) = emulator.send(row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside its length bound is refused with the modelled 400, got {refused:?}"
        );
        assert!(
            error_code(&refused).contains("ValidationException"),
            "case {case:?}: that refusal is a ValidationException, got {refused:?}"
        );
        let stated = message(case, &refused);
        let expected = format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: {}",
            row.member, row.requirement
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
        if let Some(offending) = &row.offending {
            // A prefix as well as the whole value: the framework elides a long echo, so a
            // message that still quoted one would carry its opening characters.
            let prefix: String = offending.chars().take(16).collect();
            assert!(
                !stated.contains(offending.as_str()) && !stated.contains(&prefix),
                "case {case:?}: the message must not render the submitted value, got {stated:?}"
            );
        }
    }
}

/// One request refused for ONE member outside the value set of the enumerated type it
/// targets.
struct EnumeratedMember {
    case: &'static str,
    method: &'static str,
    uri: String,
    body: Option<Value>,
    /// The path the validating walk reports the violation at.
    member: &'static str,
    /// The values the enumerated type admits, as the model declares them.
    declared: &'static [&'static str],
    /// The value the request carries at `member`, which the message must NOT contain.
    offending: &'static str,
}

/// The enumerated-member table. Rows differ in the type (a two-value set, a three-value set,
/// a four-value set and the fifteen-value locale set), in where the member travels (a URI
/// label, a query parameter, a request body), and in whether the value submitted is a
/// plausible member of the family or nothing like one. Catalog source:
/// `smithy_query(query="shape",shape="AggregationDuration,AccountContactType,LocaleCode,
/// NotificationConfigurationSubtype,NotificationConfigurationStatus",
/// model_path="services/service-com-amazonaws-notifications-notifications/smithy-model/com-amazonaws-notifications-notifications.json")`.
fn enumerated_members() -> Vec<EnumeratedMember> {
    const AGGREGATION_DURATION: &[&str] = &["LONG", "SHORT", "NONE"];
    const ACCOUNT_CONTACT_TYPE: &[&str] = &[
        "ACCOUNT_PRIMARY",
        "ACCOUNT_ALTERNATE_BILLING",
        "ACCOUNT_ALTERNATE_OPERATIONS",
        "ACCOUNT_ALTERNATE_SECURITY",
    ];
    const LOCALE_CODE: &[&str] = &[
        "de_DE", "en_CA", "en_US", "en_UK", "es_ES", "fr_CA", "fr_FR", "id_ID", "it_IT", "ja_JP",
        "ko_KR", "pt_BR", "tr_TR", "zh_CN", "zh_TW",
    ];
    const CONFIGURATION_SUBTYPE: &[&str] = &["ACCOUNT", "ADMIN_MANAGED"];
    const CONFIGURATION_STATUS: &[&str] =
        &["ACTIVE", "PARTIALLY_ACTIVE", "INACTIVE", "DELETING"];

    vec![
        EnumeratedMember {
            case: "an aggregation duration outside its set, in the request body",
            method: "POST",
            uri: "/notification-configurations".to_string(),
            body: Some(serde_json::json!({
                "name": "aggregated",
                "description": "x",
                "aggregationDuration": "MEDIUM",
            })),
            member: "aggregationDuration",
            declared: AGGREGATION_DURATION,
            offending: "MEDIUM",
        },
        EnumeratedMember {
            case: "an account contact outside its set, in a URI label",
            method: "PUT",
            uri: format!(
                "/contacts/associate-managed-notification/{}",
                encode_path_label("ACCOUNT_ALTERNATE_LEGAL")
            ),
            body: Some(serde_json::json!({
                "managedNotificationConfigurationArn": MANAGED_CONFIGURATION_ARN,
            })),
            member: "contactIdentifier",
            declared: ACCOUNT_CONTACT_TYPE,
            offending: "ACCOUNT_ALTERNATE_LEGAL",
        },
        EnumeratedMember {
            case: "a locale outside its set, in a query parameter",
            method: "GET",
            uri: format!(
                "/managed-notification-child-events/{}?locale=en_GB",
                encode_path_label(MANAGED_CHILD_EVENT_ARN)
            ),
            body: None,
            member: "locale",
            declared: LOCALE_CODE,
            offending: "en_GB",
        },
        EnumeratedMember {
            case: "a listing subtype outside its set, in a query parameter",
            method: "GET",
            uri: "/notification-configurations?subtype=PARTNER_MANAGED".to_string(),
            body: None,
            member: "subtype",
            declared: CONFIGURATION_SUBTYPE,
            offending: "PARTNER_MANAGED",
        },
        EnumeratedMember {
            case: "a listing status outside its set, in a query parameter",
            method: "GET",
            uri: "/notification-configurations?status=PENDING".to_string(),
            body: None,
            member: "status",
            declared: CONFIGURATION_STATUS,
            offending: "PENDING",
        },
    ]
}

/// The set a clause states for one enumerated type: its admissible values in the order this
/// front door walks its own table of them, which is derived from the values themselves
/// (`service_common::validation_message::hashed_enum_order`, the tree's one home for that
/// order) rather than listed here per type.
fn stated_value_set(declared: &[&str]) -> String {
    format!(
        "[{}]",
        service_common::validation_message::hashed_enum_order(declared).join(", ")
    )
}

/// RULE: a value outside the set of the enumerated type its member targets is refused with
/// the modelled `ValidationException` (HTTP 400) whose message names the member and the
/// values that type admits — and nothing of the value that was submitted.
#[tokio::test]
async fn a_value_outside_its_enum_set_is_refused_naming_the_set_and_not_the_value() {
    let emulator = Emulator::new();

    for row in enumerated_members() {
        let case = row.case;
        let (status, refused) = emulator.send(row.method, &row.uri, row.body.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a value outside its enum set is refused with the modelled 400, got {refused:?}"
        );
        assert!(
            error_code(&refused).contains("ValidationException"),
            "case {case:?}: that refusal is a ValidationException, got {refused:?}"
        );
        let stated = message(case, &refused);
        let expected = format!(
            "1 validation error detected: Value at '{}' failed to satisfy constraint: Member \
             must satisfy enum value set: {}",
            row.member,
            stated_value_set(row.declared)
        );
        assert_eq!(
            stated, expected,
            "case {case:?}: expected message {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains(&format!("'{}'", row.offending)),
            "case {case:?}: the message must not render the submitted value, got {stated:?}"
        );
        // Whatever the order, the SET is every value the type admits and nothing else.
        for admitted in row.declared {
            assert!(
                stated.contains(admitted),
                "case {case:?}: the set names {admitted:?}, got {stated:?}"
            );
        }
    }
}

/// RULE (the orders this service's refusals are observed stating): the table walk above is
/// not the order the model declares a type in, and two of this service's types pin which
/// order it is.
#[test]
fn an_enum_value_set_is_stated_in_the_order_this_service_lists_it_in() {
    for (case, declared, expected) in [
        (
            "AggregationDuration",
            &["LONG", "SHORT", "NONE"][..],
            "[NONE, SHORT, LONG]",
        ),
        (
            "AccountContactType",
            &[
                "ACCOUNT_PRIMARY",
                "ACCOUNT_ALTERNATE_BILLING",
                "ACCOUNT_ALTERNATE_OPERATIONS",
                "ACCOUNT_ALTERNATE_SECURITY",
            ][..],
            "[ACCOUNT_ALTERNATE_OPERATIONS, ACCOUNT_ALTERNATE_BILLING, ACCOUNT_PRIMARY, \
             ACCOUNT_ALTERNATE_SECURITY]",
        ),
    ] {
        let stated = stated_value_set(declared);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the set stated as {expected:?}, got {stated:?}"
        );
    }
}

/// The expression a managed-notification channel identifier has to satisfy, as a refusal
/// quotes it: the alternation the front door decides by, with the whole-value anchors
/// dropped. It carries the additional-billing-contacts keyword beside the four
/// single-contact ones — see `smithy-model/LOCAL-ADDITIONS.md` for where that alternation is
/// declared and why.
const MANAGED_CHANNEL_IDENTIFIER_EXPRESSION: &str = "(ACCOUNT_PRIMARY|ACCOUNT_ALTERNATE_BILLING|ACCOUNT_ALTERNATE_OPERATIONS|ACCOUNT_ALTERNATE_SECURITY|ACCOUNT_ADDITIONAL_BILLING_CONTACTS|arn:[a-z-]{3,10}:(chatbot|consoleapp|notifications-contacts):[a-zA-Z0-9-]*:[0-9]{12}:[a-zA-Z0-9-_.@]+/[a-zA-Z0-9/_.@:-]+)";

/// The request `UpdateManagedNotificationChannelAssociation` is made with for one
/// `channelIdentifier`.
fn channel_association_update(identifier: &str) -> (&'static str, &'static str, Value) {
    (
        "PUT",
        "/channels/update-managed-notification-channel-association",
        serde_json::json!({
            "managedNotificationConfigurationArn": MANAGED_CONFIGURATION_ARN,
            "channelIdentifier": identifier,
            "isSensitiveEventsSubscribed": true,
        }),
    )
}

/// RULE: the expression a refusal names is the one the front door decides by — a value the
/// quoted alternation admits is NOT refused as shape-invalid, and one it does not admit is.
/// The identifiers the alternation admits are the account-contact keywords and a channel
/// ARN, and they reach the handler: `UpdateManagedNotificationChannelAssociation` is still a
/// scaffold, so an admitted identifier answers that scaffold's own 501 rather than a 400,
/// which is what "not refused as invalid" means here.
#[tokio::test]
async fn the_identifier_of_a_channel_association_is_decided_by_the_expression_its_refusal_names()
{
    let emulator = Emulator::new();

    // Admitted: every account-contact keyword the expression lists, and a channel ARN.
    for identifier in [
        "ACCOUNT_PRIMARY",
        "ACCOUNT_ALTERNATE_BILLING",
        "ACCOUNT_ALTERNATE_OPERATIONS",
        "ACCOUNT_ALTERNATE_SECURITY",
        "ACCOUNT_ADDITIONAL_BILLING_CONTACTS",
        "arn:aws:chatbot:us-east-1:123456789012:chat-configuration/slack/ops",
    ] {
        let (method, uri, body) = channel_association_update(identifier);
        let (status, answered) = emulator.send(method, uri, Some(body)).await;
        assert_ne!(
            status, 400,
            "case {identifier:?}: an identifier the expression admits is no validation failure, got {answered:?}"
        );
        assert!(
            stated_message(&answered).is_none_or(|stated| !stated.contains("channelIdentifier")),
            "case {identifier:?}: nothing is stated about the identifier, got {answered:?}"
        );
    }

    // Refused: a keyword outside the alternation, the same keyword in the wrong case, and an
    // ARN of a service that is no channel type.
    for identifier in [
        "ACCOUNT_ALTERNATE_LEGAL",
        "account_additional_billing_contacts",
        "arn:aws:sns:us-east-1:123456789012:a-topic",
    ] {
        let (method, uri, body) = channel_association_update(identifier);
        let (status, refused) = emulator.send(method, uri, Some(body)).await;
        assert_eq!(
            status, 400,
            "case {identifier:?}: an identifier outside the expression is refused with the modelled 400, got {refused:?}"
        );
        assert!(
            error_code(&refused).contains("ValidationException"),
            "case {identifier:?}: that refusal is a ValidationException, got {refused:?}"
        );
        let stated = message(identifier, &refused);
        let expected = format!(
            "1 validation error detected: {}",
            pattern_clause("channelIdentifier", MANAGED_CHANNEL_IDENTIFIER_EXPRESSION)
        );
        assert_eq!(
            stated, expected,
            "case {identifier:?}: expected message {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains(&format!("'{identifier}'")),
            "case {identifier:?}: the message must not render the submitted value, got {stated:?}"
        );
    }
}

/// The route whose label addresses ONE managed notification event, and the shape that label
/// has to have to address one:
/// `^arn:[a-z-]{3,10}:notifications::[0-9]{12}:managed-notification-configuration/category/[a-zA-Z0-9\-]{3,64}/sub-category/[a-zA-Z0-9\-]{3,64}/event/[a-z0-9]{27}$`
/// (`smithy_query(query="operation",operation="GetManagedNotificationEvent")`).
const MANAGED_EVENT_ROUTE: &str = "/managed-notification-events";

/// A label that satisfies that pattern: a managed configuration ARN with the `/event/<id>`
/// segment the model appends.
const MANAGED_EVENT_ARN: &str = "arn:aws:notifications::123456789012:managed-notification-configuration/category/AWS-Health/sub-category/Billing/event/abcdefghij0123456789abcdefg";

/// RULE: a REST front door resolves the route a request names and authorizes the resource
/// its path LABELS address before any member-level constraint of the operation is
/// evaluated, so a managed-notification-event read whose label is no identifier of such an
/// event addresses no resource to authorize and is answered by that layer — HTTP 401 with
/// the bare `{"message":"Unauthorized"}` body and no modelled error shape — rather than with
/// the 400 the label's `@pattern` would state. A label that IS one reaches the service.
#[tokio::test]
async fn a_managed_event_read_whose_label_addresses_nothing_is_answered_by_the_front_door() {
    let emulator = Emulator::new();

    // Rows differ in HOW the label fails to identify an event: not an ARN at all, an ARN of
    // another service, the managed configuration ARN the event's own ARN extends (so the
    // `/event/<id>` segments are missing), an id outside the segment's alphabet, and an id
    // of the wrong width.
    let labels = [
        ("a label that is no ARN at all", "not-an-arn".to_string()),
        (
            "an ARN naming another service",
            "arn:aws:sns::123456789012:managed-notification-configuration/category/AWS-Health/sub-category/Billing/event/abcdefghij0123456789abcdefg".to_string(),
        ),
        (
            "the managed configuration ARN the event ARN extends",
            MANAGED_CONFIGURATION_ARN.to_string(),
        ),
        (
            "an event id outside the segment's alphabet",
            MANAGED_EVENT_ARN.replace("abcdefghij0123456789abcdefg", "ABCDEFGHIJ0123456789ABCDEFG"),
        ),
        (
            "an event id one character short",
            MANAGED_EVENT_ARN.replace("abcdefghij0123456789abcdefg", "abcdefghij0123456789abcdef"),
        ),
    ];

    for (case, label) in &labels {
        let uri = format!("{MANAGED_EVENT_ROUTE}/{}", encode_path_label(label));
        let (status, answered) = emulator.send("GET", &uri, None).await;
        assert_eq!(
            status, 401,
            "case {case:?}: a label addressing nothing is answered 401, got {status} {answered:?}"
        );
        assert_eq!(
            answered,
            serde_json::json!({ "message": "Unauthorized" }),
            "case {case:?}: that answer carries the bare sentence alone, got {answered:?}"
        );
        assert!(
            !error_code(&answered).contains("ValidationException"),
            "case {case:?}: the front door's answer is no modelled refusal, got {answered:?}"
        );
    }

    // A label that addresses an event reaches the service, which answers for the operation
    // rather than for the route: `GetManagedNotificationEvent` is still a scaffold, so what
    // comes back is its own answer and never this 401.
    let uri = format!(
        "{MANAGED_EVENT_ROUTE}/{}",
        encode_path_label(MANAGED_EVENT_ARN)
    );
    let (status, answered) = emulator.send("GET", &uri, None).await;
    assert_ne!(
        status, 401,
        "a label that addresses an event is not refused by the front door, got {answered:?}"
    );
}
