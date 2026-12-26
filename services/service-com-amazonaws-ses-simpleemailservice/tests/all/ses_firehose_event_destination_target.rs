// SPDX-License-Identifier: CC0-1.0

//! The Amazon Kinesis Firehose destination of an event destination, resolved against the
//! services that own what it names BEFORE the destination is stored — end to end over the
//! wire, with AWS Identity and Access Management, Amazon Data Firehose and Amazon S3 mounted
//! beside this service on ONE engine exactly as the assembled router mounts them.
//!
//! THE RULE: an event destination names "the Amazon Web Services service to which Amazon SES
//! publishes the email sending events associated with a configuration set", so what a
//! destination names belongs to another service and that service's own answer decides whether
//! the destination can be established at all. A `KinesisFirehoseDestination` names two such
//! things, and Amazon SES reaches them in ORDER: `IAMRoleARN` is "the ARN of the IAM role
//! under which Amazon SES publishes email sending events to the Amazon Kinesis Firehose
//! stream", so the role is taken on FIRST and only a call made under it resolves the stream.
//! Therefore
//!
//! * a role whose stored trust policy withholds the assume from this service's own service
//!   principal is refused — HTTP 400, `InvalidFirehoseDestination`, `"Could not assume IAM
//!   role <"` + the `IAMRoleARN` the request carried + `">."` — whatever the stream turns out
//!   to be, which is what makes that refusal OUTRANK the stream's;
//! * a stream Amazon Data Firehose holds nothing under is refused — HTTP 400,
//!   `InvalidFirehoseDestination`, `"Kinesis Firehose Stream <"` + the `DeliveryStreamARN` the
//!   request carried + `"> not found."`;
//! * and NOTHING is stored either way: `DescribeConfigurationSet` reports the set's event
//!   destinations exactly as they were.
//!
//! What the role may DO once taken on — the records the publish puts on the stream — is the
//! other half of reaching that stream, and is held to the same reading in
//! `ses_firehose_event_destination_role_access.rs`; every role here that is expected to carry
//! the destination therefore holds the put as well, so each row below is decided by the half
//! of the rule it is about.
//!
//! Every other answer establishes nothing and so refuses nothing — in particular a role this
//! emulator's IAM holds no record for at all, because an event-publishing role is routinely
//! provisioned out of band.
//!
//! The table spans what the rule generalises over: what the role's trust document says (this
//! service granted the assume, another service granted it instead, a deny beside the grant,
//! the assume granted among several principals, no stored role at all) crossed with whether
//! Amazon Data Firehose holds the stream, plus the stream NAME the ARN carries — the
//! characters a delivery stream name may be built from — so the refusal is shown to echo
//! whatever ARN the request named rather than one fixture's. The recorded case is one row of
//! it.
//!
//! Both writers of a v1 event destination carry the same `EventDestination` shape and so the
//! same rule, so the rows are driven through `CreateConfigurationSetEventDestination` and the
//! same reading is then shown on `UpdateConfigurationSetEventDestination`.
//!
//! Every role and every stream here is made through its OWN service's operations over the
//! in-process callback, so what the pre-flight reads is what those services really hold.

use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    account, allow_assume, allow_on, create_delivery_stream, create_event_destination, create_role,
    described_event_destinations, element, emulator_with_firehose, error_envelope,
    given_configuration_set, put_role_policy, stream_arn, stream_not_found_message, trust,
    unassumable_role_message, update_event_destination, Destination,
    INVALID_FIREHOSE_DESTINATION, SES_SERVICE_PRINCIPAL,
};

/// The event types every destination below matches.
const EVENT_TYPES: &[&str] = &["send"];

/// The grant a role holds over the stream a destination names, so each row here is decided by
/// the trust document or by the stream rather than by the role's permissions — the half
/// `ses_firehose_event_destination_role_access.rs` is about.
const PUT_RECORD_ACTIONS: &[&str] = &["firehose:PutRecord", "firehose:PutRecordBatch"];

/// Let the role `role_name` put records on `stream` through IAM's own `PutRolePolicy`.
async fn given_stream_access(
    router: &MultiServiceRouter,
    case: &str,
    role_name: &str,
    stream: &str,
) {
    put_role_policy(
        router,
        case,
        role_name,
        "publish-to-the-stream",
        &allow_on(PUT_RECORD_ACTIONS, &[stream]),
    )
    .await;
}

/// What this account's IAM holds for the role a row's destination names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoleSetup {
    /// A role whose trust policy admits this service's service principal.
    Trusting,
    /// A role whose trust policy names another service only.
    Untrusting,
    /// A role whose trust policy grants the assume and denies it in the same document.
    Denied,
    /// A role whose trust policy admits this service among several principals.
    TrustingAmongOthers,
    /// No role at all: IAM holds no record under the ARN the destination names.
    NeverCreated,
}

impl RoleSetup {
    /// The trust document a held role of this kind carries, and `None` for one nothing
    /// created.
    fn document(self) -> Option<String> {
        match self {
            Self::Trusting => Some(trust(&allow_assume(SES_SERVICE_PRINCIPAL))),
            Self::Untrusting => Some(trust(&allow_assume("firehose.amazonaws.com"))),
            Self::Denied => Some(trust(&format!(
                "{},{{\"Effect\":\"Deny\",\"Principal\":{{\"Service\":\"{SES_SERVICE_PRINCIPAL}\"}},\
                 \"Action\":\"sts:AssumeRole\"}}",
                allow_assume(SES_SERVICE_PRINCIPAL)
            ))),
            Self::TrustingAmongOthers => Some(trust(&format!(
                "{{\"Effect\":\"Allow\",\"Principal\":{{\"Service\":[\"events.amazonaws.com\",\
                 \"{SES_SERVICE_PRINCIPAL}\"]}},\"Action\":\"sts:AssumeRole\"}}"
            ))),
            Self::NeverCreated => None,
        }
    }
}

/// What a row expects of the write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The destination is stored.
    Stored,
    /// Refused for the role, whatever the stream is.
    RoleRefused,
    /// Refused for the stream.
    StreamRefused,
}

/// One row: the role the destination publishes under, whether Amazon Data Firehose holds the
/// stream it names, and what the write must answer.
struct Row {
    case: &'static str,
    /// The slug this row names its own resources from, so no row reads another's.
    slug: &'static str,
    /// The delivery stream name, spanning the characters such a name may be built from
    /// (`DeliveryStreamName` targets a `[a-zA-Z0-9_.-]+` value in the Amazon Data Firehose
    /// model: `smithy_query(query="shape",shape="DeliveryStreamName")`).
    stream: &'static str,
    role: RoleSetup,
    /// Whether the stream the destination names is created through Amazon Data Firehose.
    stream_held: bool,
    expected: Expected,
}

/// The rows the table spans.
const ROWS: &[Row] = &[
    Row {
        case: "a trusting role and a stream Amazon Data Firehose holds",
        slug: "held",
        stream: "ses-events-live",
        role: RoleSetup::Trusting,
        stream_held: true,
        expected: Expected::Stored,
    },
    Row {
        case: "a trusting role and a hyphenated stream nothing created",
        slug: "ghost",
        stream: "ses-events-ghost",
        role: RoleSetup::Trusting,
        stream_held: false,
        expected: Expected::StreamRefused,
    },
    Row {
        case: "a trusting role and an underscored, numbered stream nothing created",
        slug: "ghost-underscored",
        stream: "ses_events_2",
        role: RoleSetup::Trusting,
        stream_held: false,
        expected: Expected::StreamRefused,
    },
    Row {
        case: "a trusting role and a mixed-case, dotted stream nothing created",
        slug: "ghost-mixed",
        stream: "SesEvents.Ghost",
        role: RoleSetup::Trusting,
        stream_held: false,
        expected: Expected::StreamRefused,
    },
    Row {
        case: "a role trusting another service only, and a stream Amazon Data Firehose holds",
        slug: "untrusting",
        stream: "ses-events-untrusting",
        role: RoleSetup::Untrusting,
        stream_held: true,
        expected: Expected::RoleRefused,
    },
    Row {
        case: "a role trusting another service only, and a stream nothing created: the role \
               outranks the stream",
        slug: "untrusting-ghost",
        stream: "ses-events-untrusting-ghost",
        role: RoleSetup::Untrusting,
        stream_held: false,
        expected: Expected::RoleRefused,
    },
    Row {
        case: "a role denying the assume beside the grant, and a stream nothing created",
        slug: "denied-ghost",
        stream: "ses-events-denied-ghost",
        role: RoleSetup::Denied,
        stream_held: false,
        expected: Expected::RoleRefused,
    },
    Row {
        case: "a role trusting this service among several principals, and a stream Amazon Data \
               Firehose holds",
        slug: "among-others",
        stream: "ses-events-among-others",
        role: RoleSetup::TrustingAmongOthers,
        stream_held: true,
        expected: Expected::Stored,
    },
    Row {
        case: "a role nothing created here, and a stream Amazon Data Firehose holds",
        slug: "no-role",
        stream: "ses-events-no-role",
        role: RoleSetup::NeverCreated,
        stream_held: true,
        expected: Expected::Stored,
    },
    Row {
        case: "a role nothing created here, and a stream nothing created either",
        slug: "no-role-ghost",
        stream: "ses-events-no-role-ghost",
        role: RoleSetup::NeverCreated,
        stream_held: false,
        expected: Expected::StreamRefused,
    },
];

/// Put `row`'s role and stream into the state the row describes, and answer the
/// `(IAMRoleARN, DeliveryStreamARN)` its destination names: the ARNs those services minted for
/// what they hold, and the published form of such an ARN for what they do not.
async fn given_target(router: &MultiServiceRouter, row: &Row) -> (String, String) {
    let delivery_role = create_role(
        router,
        row.case,
        &format!("{}-delivery", row.slug),
        &trust(&allow_assume("firehose.amazonaws.com")),
    )
    .await;
    let publishing_role = match row.role.document() {
        Some(document) => {
            let name = format!("{}-publishing", row.slug);
            let arn = create_role(router, row.case, &name, &document).await;
            // Every HELD role here may put records on the stream its destination names, so
            // what decides the row is its trust document and the stream, not its permissions.
            given_stream_access(router, row.case, &name, &stream_arn(row.stream)).await;
            arn
        }
        None => format!("arn:aws:iam::{}:role/{}-never-created", account(), row.slug),
    };
    let stream = if row.stream_held {
        create_delivery_stream(router, row.case, row.stream, &delivery_role).await
    } else {
        stream_arn(row.stream)
    };
    (publishing_role, stream)
}

/// The refusal `row` expects, as `(code, message)`, and `None` for a row that is stored.
fn expected_refusal(row: &Row, role_arn: &str, stream: &str) -> Option<(String, String)> {
    match row.expected {
        Expected::Stored => None,
        Expected::RoleRefused => Some((
            INVALID_FIREHOSE_DESTINATION.to_string(),
            unassumable_role_message(role_arn),
        )),
        Expected::StreamRefused => Some((
            INVALID_FIREHOSE_DESTINATION.to_string(),
            stream_not_found_message(stream),
        )),
    }
}

#[tokio::test]
async fn a_created_firehose_destination_is_one_this_service_could_publish_through() {
    let router = emulator_with_firehose();
    for row in ROWS {
        let case = format!("create with {}", row.case);
        let set = format!("{}-set", row.slug);
        given_configuration_set(&router, &case, &set).await;
        let (role_arn, stream) = given_target(&router, row).await;

        let (status, body) = create_event_destination(
            &router,
            &set,
            "firehose-destination",
            true,
            EVENT_TYPES,
            &Destination::Firehose(role_arn.clone(), stream.clone()),
        )
        .await;
        let reported = described_event_destinations(&router, &set).await;

        match expected_refusal(row, &role_arn, &stream) {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the destination to be accepted, got {status} with \
                     {body}"
                );
                assert_eq!(
                    element(&reported, "DeliveryStreamARN").as_deref(),
                    Some(stream.as_str()),
                    "case {case:?}: expected the stored destination to name {stream}, got \
                     {reported}"
                );
                assert_eq!(
                    element(&reported, "IAMRoleARN").as_deref(),
                    Some(role_arn.as_str()),
                    "case {case:?}: expected the stored destination to publish under \
                     {role_arn}, got {reported}"
                );
            }
            Some((code, message)) => {
                assert_eq!(
                    (status, error_envelope(&body).0, error_envelope(&body).1),
                    (400, Some(code.clone()), Some(message.clone())),
                    "case {case:?}: expected 400 {code} reading {message:?}, got {status} with \
                     {body}"
                );
                assert!(
                    reported.trim().is_empty(),
                    "case {case:?}: the refused destination must not be attached, got {reported}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_updated_firehose_destination_is_held_to_the_same_reading() {
    // The same rule on the other writer of this shape: a destination the set already carries
    // is not repointed at a role this service cannot act as, nor at a stream Amazon Data
    // Firehose holds nothing under, and a refused update leaves the stored destination
    // exactly as it was.
    let router = emulator_with_firehose();
    let set = "update-set";
    let destination_name = "firehose-destination";
    given_configuration_set(&router, "the update fixtures", set).await;
    let delivery_role = create_role(
        &router,
        "the update fixtures",
        "update-delivery",
        &trust(&allow_assume("firehose.amazonaws.com")),
    )
    .await;
    let trusting = create_role(
        &router,
        "the update fixtures",
        "update-trusting",
        &trust(&allow_assume(SES_SERVICE_PRINCIPAL)),
    )
    .await;
    let untrusting = create_role(
        &router,
        "the update fixtures",
        "update-untrusting",
        &trust(&allow_assume("firehose.amazonaws.com")),
    )
    .await;
    let live = create_delivery_stream(
        &router,
        "the update fixtures",
        "ses-events-update-live",
        &delivery_role,
    )
    .await;
    let ghost = stream_arn("ses-events-update-ghost");
    given_stream_access(&router, "the update fixtures", "update-trusting", &live).await;

    let (status, body) = create_event_destination(
        &router,
        set,
        destination_name,
        true,
        EVENT_TYPES,
        &Destination::Firehose(trusting.clone(), live.clone()),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the update fixtures: the set's first destination: expected 200, got {status} with \
         {body}"
    );

    // (what the row is, the replacement's role, its stream, the message expected)
    let rows = [
        (
            "an update onto a stream Amazon Data Firehose holds nothing under",
            trusting.clone(),
            ghost.clone(),
            stream_not_found_message(&ghost),
        ),
        (
            "an update onto a role this service cannot act as",
            untrusting.clone(),
            live.clone(),
            unassumable_role_message(&untrusting),
        ),
        (
            "an update onto both, where the role outranks the stream",
            untrusting.clone(),
            ghost.clone(),
            unassumable_role_message(&untrusting),
        ),
    ];
    for (case, role_arn, stream, message) in rows {
        let (status, body) = update_event_destination(
            &router,
            set,
            destination_name,
            false,
            EVENT_TYPES,
            &Destination::Firehose(role_arn.clone(), stream.clone()),
        )
        .await;
        assert_eq!(
            (status, error_envelope(&body).0, error_envelope(&body).1),
            (
                400,
                Some(INVALID_FIREHOSE_DESTINATION.to_string()),
                Some(message.clone())
            ),
            "case {case:?}: expected 400 {INVALID_FIREHOSE_DESTINATION} reading {message:?}, got \
             {status} with {body}"
        );
        let reported = described_event_destinations(&router, set).await;
        assert_eq!(
            element(&reported, "DeliveryStreamARN").as_deref(),
            Some(live.as_str()),
            "case {case:?}: the refused update must leave the stored destination on {live}, got \
             {reported}"
        );
        assert_eq!(
            element(&reported, "Enabled").as_deref(),
            Some("true"),
            "case {case:?}: the refused update must change nothing about the stored destination, \
             got {reported}"
        );
    }
}

#[tokio::test]
async fn the_same_write_is_served_once_amazon_data_firehose_holds_the_stream() {
    // The restore leg: the refusal is about the stream, not about the request, so creating the
    // stream the ARN names and re-issuing the IDENTICAL call is served and the destination is
    // reported with that same ARN.
    let router = emulator_with_firehose();
    let case = "a write re-issued once the stream exists";
    let set = "restore-set";
    let destination_name = "firehose-destination";
    given_configuration_set(&router, case, set).await;
    let delivery_role = create_role(
        &router,
        case,
        "restore-delivery",
        &trust(&allow_assume("firehose.amazonaws.com")),
    )
    .await;
    let publishing_role = create_role(
        &router,
        case,
        "restore-publishing",
        &trust(&allow_assume(SES_SERVICE_PRINCIPAL)),
    )
    .await;
    let arn = stream_arn("ses-events-restored");
    given_stream_access(&router, case, "restore-publishing", &arn).await;

    let (status, body) = create_event_destination(
        &router,
        set,
        destination_name,
        true,
        EVENT_TYPES,
        &Destination::Firehose(publishing_role.clone(), arn.clone()),
    )
    .await;
    assert_eq!(
        (status, error_envelope(&body).0, error_envelope(&body).1),
        (
            400,
            Some(INVALID_FIREHOSE_DESTINATION.to_string()),
            Some(stream_not_found_message(&arn))
        ),
        "case {case:?}: expected the first call to be refused, got {status} with {body}"
    );

    let minted = create_delivery_stream(&router, case, "ses-events-restored", &delivery_role).await;
    assert_eq!(
        minted, arn,
        "case {case:?}: Amazon Data Firehose must mint the ARN the refused call named"
    );

    let (status, body) = create_event_destination(
        &router,
        set,
        destination_name,
        true,
        EVENT_TYPES,
        &Destination::Firehose(publishing_role.clone(), arn.clone()),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the re-issued call to be served, got {status} with {body}"
    );
    let reported = described_event_destinations(&router, set).await;
    assert_eq!(
        element(&reported, "DeliveryStreamARN").as_deref(),
        Some(arn.as_str()),
        "case {case:?}: expected the stored destination to name {arn}, got {reported}"
    );
}
