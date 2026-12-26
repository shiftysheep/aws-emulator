// SPDX-License-Identifier: CC0-1.0

//! What an event destination's Firehose role has to be able to DO, read before the
//! destination is stored — end to end over the wire, with AWS Identity and Access Management,
//! Amazon Data Firehose and Amazon S3 mounted beside this service on ONE engine exactly as the
//! assembled router mounts them.
//!
//! THE RULE: `KinesisFirehoseDestination$IAMRoleARN` is "the ARN of the IAM role under which
//! Amazon SES publishes email sending events to the Amazon Kinesis Firehose stream", so the
//! publish an event destination owes is made AS that role, FOR the configuration set the
//! destination belongs to. Both halves of that are read before anything is stored:
//!
//! * the assume is an assume for ONE resource, the configuration set being written, and
//!   carries that set's ARN as `aws:SourceArn` and its account as `aws:SourceAccount` — so a
//!   trust statement's `Condition` is part of its grant, and a role whose trust names another
//!   configuration set is refused on this one: HTTP 400, `InvalidFirehoseDestination`,
//!   `"Could not assume IAM role <"` + the `IAMRoleARN` the request carried + `">."`;
//! * the record the publish then puts on the stream is authorized against the ROLE's own
//!   permissions, so a role whose documents allow it no record on the named stream is refused:
//!   HTTP 400, `InvalidFirehoseDestination`, `"Could not access Kinesis Firehose Stream <"` +
//!   the `DeliveryStreamARN` + `"> using IAM role <"` + the `IAMRoleARN` + `">"` — that
//!   sentence carrying no terminal period.
//!
//! Nothing is stored either way: `DescribeConfigurationSet` reports the set's event
//! destinations exactly as they were, and the IDENTICAL call is served once the role is
//! granted what it was short of.
//!
//! Every other answer establishes nothing and so refuses nothing — in particular a role this
//! emulator's IAM holds no record for, because an event-publishing role is routinely
//! provisioned out of band.
//!
//! The tables span what each half generalises over: the permissions table over the documents a
//! role may carry (none at all, each put action on its own, a wildcard action, a wildcard
//! resource, a grant on another stream, a grant of an unrelated action, an explicit deny
//! beside the grant), and the trust table over what a trust statement may be narrowed by (the
//! set being written, another set, every set of the account, the account itself, another
//! account, nothing at all), each asked on TWO configuration sets so the condition is shown to
//! decide the set rather than the request. The recorded cases are one row of each.
//!
//! Whether the role may be assumed AT ALL, and whether Amazon Data Firehose holds the stream,
//! are the halves `ses_firehose_event_destination_target.rs` is about.

use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    account, allow_assume, allow_assume_when, allow_on, configuration_set_arn,
    create_delivery_stream, create_event_destination, create_role, described_event_destinations,
    element, emulator_with_firehose, error_envelope, given_configuration_set,
    inaccessible_stream_message, put_role_policy, trust, unassumable_role_message,
    update_event_destination, Destination, ANOTHER_ACCOUNT, INVALID_FIREHOSE_DESTINATION, REGION,
    SES_SERVICE_PRINCIPAL,
};

/// The event types every destination below matches.
const EVENT_TYPES: &[&str] = &["send"];

/// The name every destination below is written under, which is its key within its set.
const DESTINATION_NAME: &str = "to-firehose";

/// The inline permissions policy a row embeds in its role.
const POLICY_NAME: &str = "publish-to-the-stream";

/// The delivery stream every row of this suite names, created once through Amazon Data
/// Firehose's own `CreateDeliveryStream`.
const STREAM: &str = "ses-events-access";

/// A role that may put records on the stream, so a trust-table row is decided by its trust
/// document alone.
fn put_record_grant(stream: &str) -> String {
    allow_on(&["firehose:PutRecord", "firehose:PutRecordBatch"], &[stream])
}

/// Create the delivery stream this suite publishes to, and answer its ARN.
async fn given_stream(router: &MultiServiceRouter, case: &str) -> String {
    let delivery_role = create_role(
        router,
        case,
        "stream-delivery",
        &trust(&allow_assume("firehose.amazonaws.com")),
    )
    .await;
    create_delivery_stream(router, case, STREAM, &delivery_role).await
}

/// One row of the permissions table: what the role's own documents say, and whether the write
/// that names it is stored.
struct Grant {
    case: &'static str,
    /// The slug the row names its role and its configuration set from.
    slug: &'static str,
    /// Whether the role carries an inline permissions policy at all, and what it says — built
    /// from the stream's ARN, which the row is handed.
    document: fn(&str) -> Option<String>,
    /// Whether the destination is stored, rather than refused for the stream it could not
    /// reach.
    stored: bool,
}

/// The rows of the permissions table.
const GRANTS: &[Grant] = &[
    Grant {
        case: "a role carrying no permissions policy at all",
        slug: "no-grant",
        document: |_stream| None,
        stored: false,
    },
    Grant {
        case: "a role allowed the single-record put on the stream",
        slug: "put-record",
        document: |stream| Some(allow_on(&["firehose:PutRecord"], &[stream])),
        stored: true,
    },
    Grant {
        case: "a role allowed the batch put on the stream",
        slug: "put-batch",
        document: |stream| Some(allow_on(&["firehose:PutRecordBatch"], &[stream])),
        stored: true,
    },
    Grant {
        case: "a role allowed every put spelling on the stream through a wildcard action",
        slug: "put-wildcard",
        document: |stream| Some(allow_on(&["firehose:PutRecord*"], &[stream])),
        stored: true,
    },
    Grant {
        case: "a role allowed the put on every delivery stream of the account",
        slug: "wildcard-resource",
        document: |_stream| {
            Some(allow_on(
                &["firehose:PutRecord"],
                &[&format!(
                    "arn:aws:firehose:{REGION}:{}:deliverystream/*",
                    ::engine::EMULATOR_ACCOUNT_ID
                )],
            ))
        },
        stored: true,
    },
    Grant {
        case: "a role allowed the put on ANOTHER stream only",
        slug: "another-stream",
        document: |_stream| {
            Some(allow_on(
                &["firehose:PutRecord"],
                &[&format!(
                    "arn:aws:firehose:{REGION}:{}:deliverystream/ses-events-elsewhere",
                    ::engine::EMULATOR_ACCOUNT_ID
                )],
            ))
        },
        stored: false,
    },
    Grant {
        case: "a role allowed an unrelated action on the stream",
        slug: "unrelated-action",
        document: |stream| Some(allow_on(&["firehose:DescribeDeliveryStream"], &[stream])),
        stored: false,
    },
    Grant {
        case: "a role whose policy denies the put beside the grant",
        slug: "denied-put",
        document: |stream| {
            Some(format!(
                "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
                 \"Action\":\"firehose:PutRecord\",\"Resource\":\"{stream}\"}},\
                 {{\"Effect\":\"Deny\",\"Action\":\"firehose:PutRecord*\",\
                 \"Resource\":\"{stream}\"}}]}}"
            ))
        },
        stored: false,
    },
];

#[tokio::test]
async fn a_firehose_destination_is_stored_only_for_a_role_that_may_put_records_on_its_stream() {
    let router = emulator_with_firehose();
    let stream = given_stream(&router, "the permissions fixtures").await;
    for row in GRANTS {
        let case = row.case;
        let set = format!("{}-set", row.slug);
        let role_name = format!("{}-publishing", row.slug);
        given_configuration_set(&router, case, &set).await;
        let role_arn = create_role(
            &router,
            case,
            &role_name,
            &trust(&allow_assume(SES_SERVICE_PRINCIPAL)),
        )
        .await;
        if let Some(document) = (row.document)(&stream) {
            put_role_policy(&router, case, &role_name, POLICY_NAME, &document).await;
        }

        let (status, body) = create_event_destination(
            &router,
            &set,
            DESTINATION_NAME,
            true,
            EVENT_TYPES,
            &Destination::Firehose(role_arn.clone(), stream.clone()),
        )
        .await;
        let reported = described_event_destinations(&router, &set).await;
        if row.stored {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the destination to be accepted, got {status} with {body}"
            );
            assert_eq!(
                element(&reported, "DeliveryStreamARN").as_deref(),
                Some(stream.as_str()),
                "case {case:?}: expected the stored destination to name {stream}, got {reported}"
            );
        } else {
            let message = inaccessible_stream_message(&stream, &role_arn);
            assert_eq!(
                (status, error_envelope(&body).0, error_envelope(&body).1),
                (
                    400,
                    Some(INVALID_FIREHOSE_DESTINATION.to_string()),
                    Some(message.clone())
                ),
                "case {case:?}: expected 400 {INVALID_FIREHOSE_DESTINATION} reading {message:?}, \
                 got {status} with {body}"
            );
            assert!(
                reported.trim().is_empty(),
                "case {case:?}: the refused destination must not be attached, got {reported}"
            );
        }
    }
}

#[tokio::test]
async fn a_role_iam_holds_no_record_for_is_not_held_back_by_its_permissions() {
    // A role record exists in this emulator's IAM only where a client created it HERE, while
    // an event-publishing role is routinely provisioned out of band: IAM reporting no such
    // role is evidence about this store, not about what that role may do, so it refuses
    // nothing.
    let router = emulator_with_firehose();
    let case = "a role nothing created here";
    let set = "out-of-band-set";
    let stream = given_stream(&router, case).await;
    given_configuration_set(&router, case, set).await;
    let role_arn = format!("arn:aws:iam::{}:role/provisioned-elsewhere", account());

    let (status, body) = create_event_destination(
        &router,
        set,
        DESTINATION_NAME,
        true,
        EVENT_TYPES,
        &Destination::Firehose(role_arn.clone(), stream.clone()),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the destination to be accepted, got {status} with {body}"
    );
    let reported = described_event_destinations(&router, set).await;
    assert_eq!(
        element(&reported, "IAMRoleARN").as_deref(),
        Some(role_arn.as_str()),
        "case {case:?}: expected the stored destination to publish under {role_arn}, got \
         {reported}"
    );
}

#[tokio::test]
async fn the_same_write_is_served_once_the_role_is_granted_the_put() {
    // The restore leg: the refusal is about what the role may do, not about the request, so
    // granting the put and re-issuing the IDENTICAL call is served — on both writers of this
    // shape.
    let router = emulator_with_firehose();
    let case = "a write re-issued once the role may put records";
    let set = "granted-set";
    let stream = given_stream(&router, case).await;
    given_configuration_set(&router, case, set).await;
    let role_name = "granted-publishing";
    let role_arn = create_role(
        &router,
        case,
        role_name,
        &trust(&allow_assume(SES_SERVICE_PRINCIPAL)),
    )
    .await;
    let destination = Destination::Firehose(role_arn.clone(), stream.clone());

    let (status, body) =
        create_event_destination(&router, set, DESTINATION_NAME, true, EVENT_TYPES, &destination)
            .await;
    let message = inaccessible_stream_message(&stream, &role_arn);
    assert_eq!(
        (status, error_envelope(&body).0, error_envelope(&body).1),
        (
            400,
            Some(INVALID_FIREHOSE_DESTINATION.to_string()),
            Some(message.clone())
        ),
        "case {case:?}: expected the first call to be refused, got {status} with {body}"
    );

    put_role_policy(
        &router,
        case,
        role_name,
        POLICY_NAME,
        &put_record_grant(&stream),
    )
    .await;

    let (status, body) =
        create_event_destination(&router, set, DESTINATION_NAME, true, EVENT_TYPES, &destination)
            .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the re-issued call to be served, got {status} with {body}"
    );
    let reported = described_event_destinations(&router, set).await;
    assert_eq!(
        element(&reported, "DeliveryStreamARN").as_deref(),
        Some(stream.as_str()),
        "case {case:?}: expected the stored destination to name {stream}, got {reported}"
    );

    // The other writer of this shape reads the same half: repointing the stored destination at
    // a role that may put no record there is refused, and the destination stays as it was.
    let shy_role = create_role(
        &router,
        case,
        "granted-shy",
        &trust(&allow_assume(SES_SERVICE_PRINCIPAL)),
    )
    .await;
    let (status, body) = update_event_destination(
        &router,
        set,
        DESTINATION_NAME,
        false,
        EVENT_TYPES,
        &Destination::Firehose(shy_role.clone(), stream.clone()),
    )
    .await;
    let message = inaccessible_stream_message(&stream, &shy_role);
    assert_eq!(
        (status, error_envelope(&body).0, error_envelope(&body).1),
        (
            400,
            Some(INVALID_FIREHOSE_DESTINATION.to_string()),
            Some(message.clone())
        ),
        "case {case:?}: expected the update onto a role short of the put to be refused, got \
         {status} with {body}"
    );
    let reported = described_event_destinations(&router, set).await;
    assert_eq!(
        element(&reported, "IAMRoleARN").as_deref(),
        Some(role_arn.as_str()),
        "case {case:?}: the refused update must leave the stored destination on {role_arn}, got \
         {reported}"
    );
}

/// One row of the trust table: what the role's trust statement is narrowed by, and whether the
/// destination is stored on each of the row's two configuration sets.
struct Trust {
    case: &'static str,
    /// The slug the row names its role and its two configuration sets from.
    slug: &'static str,
    /// The `Condition` element the row's trust statement carries, built from the ARNs of the
    /// row's own two sets, and `None` for a statement with no condition at all.
    condition: fn(&str, &str) -> Option<String>,
    /// Whether the destination is stored on the FIRST set.
    stored_on_the_first: bool,
    /// Whether it is stored on the SECOND.
    stored_on_the_second: bool,
}

/// The rows of the trust table.
const TRUSTS: &[Trust] = &[
    Trust {
        case: "trust scoped to the first configuration set",
        slug: "scoped-first",
        condition: |first, _second| {
            Some(format!(
                "{{\"StringEquals\":{{\"aws:SourceArn\":\"{first}\"}}}}"
            ))
        },
        stored_on_the_first: true,
        stored_on_the_second: false,
    },
    Trust {
        case: "trust scoped to the second configuration set",
        slug: "scoped-second",
        condition: |_first, second| {
            Some(format!(
                "{{\"StringEquals\":{{\"aws:SourceArn\":\"{second}\"}}}}"
            ))
        },
        stored_on_the_first: false,
        stored_on_the_second: true,
    },
    Trust {
        case: "trust scoped to every configuration set of the account",
        slug: "scoped-every-set",
        condition: |_first, _second| {
            Some(format!(
                "{{\"ArnLike\":{{\"aws:SourceArn\":\"arn:aws:ses:{REGION}:{}:configuration-set/*\"\
                 }}}}",
                ::engine::EMULATOR_ACCOUNT_ID
            ))
        },
        stored_on_the_first: true,
        stored_on_the_second: true,
    },
    Trust {
        case: "trust scoped to this account",
        slug: "scoped-this-account",
        condition: |_first, _second| {
            Some(format!(
                "{{\"StringEquals\":{{\"aws:SourceAccount\":\"{}\"}}}}",
                ::engine::EMULATOR_ACCOUNT_ID
            ))
        },
        stored_on_the_first: true,
        stored_on_the_second: true,
    },
    Trust {
        case: "trust scoped to another account",
        slug: "scoped-another-account",
        condition: |_first, _second| {
            Some(format!(
                "{{\"StringEquals\":{{\"aws:SourceAccount\":\"{ANOTHER_ACCOUNT}\"}}}}"
            ))
        },
        stored_on_the_first: false,
        stored_on_the_second: false,
    },
    Trust {
        case: "trust narrowed by nothing at all",
        slug: "unscoped",
        condition: |_first, _second| None,
        stored_on_the_first: true,
        stored_on_the_second: true,
    },
];

#[tokio::test]
async fn a_trust_scoped_to_one_configuration_set_does_not_carry_a_destination_on_another() {
    let router = emulator_with_firehose();
    let stream = given_stream(&router, "the trust fixtures").await;
    for row in TRUSTS {
        let case = row.case;
        let first = format!("{}-first", row.slug);
        let second = format!("{}-second", row.slug);
        given_configuration_set(&router, case, &first).await;
        given_configuration_set(&router, case, &second).await;
        let role_name = format!("{}-publishing", row.slug);
        let statement = match (row.condition)(
            &configuration_set_arn(&first),
            &configuration_set_arn(&second),
        ) {
            Some(condition) => allow_assume_when(SES_SERVICE_PRINCIPAL, &condition),
            None => allow_assume(SES_SERVICE_PRINCIPAL),
        };
        let role_arn = create_role(&router, case, &role_name, &trust(&statement)).await;
        put_role_policy(
            &router,
            case,
            &role_name,
            POLICY_NAME,
            &put_record_grant(&stream),
        )
        .await;

        for (set, stored) in [
            (&first, row.stored_on_the_first),
            (&second, row.stored_on_the_second),
        ] {
            let case = format!("{case} on {set}");
            let (status, body) = create_event_destination(
                &router,
                set,
                DESTINATION_NAME,
                true,
                EVENT_TYPES,
                &Destination::Firehose(role_arn.clone(), stream.clone()),
            )
            .await;
            let reported = described_event_destinations(&router, set).await;
            if stored {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the destination to be accepted, got {status} with \
                     {body}"
                );
                assert_eq!(
                    element(&reported, "Name").as_deref(),
                    Some(DESTINATION_NAME),
                    "case {case:?}: expected {DESTINATION_NAME} on the set, got {reported}"
                );
            } else {
                let message = unassumable_role_message(&role_arn);
                assert_eq!(
                    (status, error_envelope(&body).0, error_envelope(&body).1),
                    (
                        400,
                        Some(INVALID_FIREHOSE_DESTINATION.to_string()),
                        Some(message.clone())
                    ),
                    "case {case:?}: expected 400 {INVALID_FIREHOSE_DESTINATION} reading \
                     {message:?}, got {status} with {body}"
                );
                assert!(
                    reported.trim().is_empty(),
                    "case {case:?}: the refused destination must not be attached, got {reported}"
                );
            }
        }
    }
}
