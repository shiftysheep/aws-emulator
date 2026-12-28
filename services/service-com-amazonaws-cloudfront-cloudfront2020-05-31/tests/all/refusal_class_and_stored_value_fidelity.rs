// SPDX-License-Identifier: CC0-1.0

//! The CLASS a refusal is answered under, and the VALUE a read publishes, end to end over
//! HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the request boundary, the handler, the persisted state and
//! serialization — the same path a client takes. Five rules, each about the same question
//! from a different side: what a caller is TOLD when its request is refused, and what it
//! READS back for a value it submitted.
//!
//! * a reference member documented to carry an Amazon Resource Name is read as an ARN before
//!   it is resolved: `CacheBehavior$RealtimeLogConfigArn` is "the Amazon Resource Name (ARN)
//!   of the real-time log configuration that is attached to this cache behavior", so a value
//!   that is no ARN at all names no configuration and never could — it is the parameter that
//!   is wrong (`InvalidArgument`, 400), while an ARN the API CAN read that resolves to nothing
//!   is the configuration that is absent (`NoSuchRealtimeLogConfig`, 404), and the
//!   configuration's own ARN attaches;
//! * `LoggingConfig$Enabled`: "If you specify `false` for `Enabled` but you specify values for
//!   `Bucket` and `prefix`, the values are automatically deleted" — so a configuration stored
//!   with logging switched off reads back with no destination at all, on the distribution and
//!   on the streaming distribution alike, whatever the request submitted for the two members;
//! * `PublicKeyConfig$EncodedKey` is PEM-enveloped key material, whose bytes are the value: a
//!   key reads back byte for byte as it was uploaded, the line terminator the PEM document ends
//!   with included;
//! * a conditional mutation of a connection function weighs the version its `If-Match` states
//!   against the version THAT resource stands at: publishing one that was DELETED stands at no
//!   version at all, so the refusal is about the version that is not valid for the resource
//!   (`InvalidIfMatchVersion`, 400) rather than a precondition it could compare;
//! * the request-validation sentence states the value a clause is about: a member that is
//!   ABSENT is reported as `Value null at '<member>' failed to satisfy constraint: Member must
//!   not be null`, except where the member's shape is `@sensitive` and its value is withheld,
//!   where the clause states no value at all.
//!
//! The rows of each table differ along what its rule generalises over: the FORM of the value a
//! reference member carries and which behaviour of the configuration carries it; which of the
//! two logging destination members a configuration states and which operation stored it; the
//! line terminator a PEM document ends with; and which required member of a request document
//! is the absent one.
//!
//! The harness is the distribution lifecycle suite's, the real-time log configuration create is
//! [`crate::realtime_log_config_lifecycle`]'s, the public key calls are
//! [`crate::public_key_lifecycle`]'s and the connection function calls are
//! [`crate::connection_function_lifecycle`]'s — each reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::connection_function_delete::delete_connection_function;
use crate::connection_function_lifecycle::{
    create_connection_function, create_table as connection_function_table, key_value_store_arn,
};
use crate::connection_function_publish::publish_connection_function;
use crate::distribution_lifecycle::{
    call, create_distribution, emulator, get_distribution, update_distribution, Answer, Node,
    ACCOUNT_ID, API_VERSION, HOST, LEGACY_CACHE_KEY,
};
use crate::function_lifecycle::{base64, create_function, create_table as function_table};
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};
use crate::realtime_log_config_lifecycle::{config_node, create_accepted, strings, Endpoint, Submitted};
use crate::response_headers_policy_lifecycle::escape;

/// The error codes this surface answers, spelled out here rather than read off the crate, so
/// a reworded or reclassified refusal fails these rows.
const INVALID_ARGUMENT: &str = "InvalidArgument";
const NO_SUCH_REALTIME_LOG_CONFIG: &str = "NoSuchRealtimeLogConfig";
const MALFORMED_XML: &str = "MalformedXML";

/// The sentence a parameter this API can neither read nor resolve is refused with, for the
/// member a cache behaviour attaches a real-time log configuration through.
const INVALID_REFERENCE_SENTENCE: &str =
    "The parameter RealtimeLogConfigArn is invalid or does not exist.";

/// The sentence `NoSuchRealtimeLogConfig` carries: a property of the store rather than of the
/// request, so it names no identifier.
const NO_SUCH_CONFIGURATION_SENTENCE: &str =
    "The specified real-time log configuration does not exist.";

/// The `Message` an answer carries.
fn message(answer: &Answer) -> String {
    answer
        .root()
        .find_text("Message")
        .unwrap_or_default()
        .to_string()
}

// ---------------------------------------------------------------------------
// A reference member that carries an ARN
// ---------------------------------------------------------------------------

/// A `DistributionConfig` whose cache behaviour attaches `arn` through
/// `RealtimeLogConfigArn` — the DEFAULT behaviour, or an ordered one beside a default that
/// attaches nothing.
fn config_attaching(reference: &str, arn: &str, ordered: bool) -> String {
    let attachment = format!(
        "<RealtimeLogConfigArn>{}</RealtimeLogConfigArn>",
        escape(arn)
    );
    let (on_default, behaviors) = match ordered {
        false => (attachment.as_str(), String::new()),
        true => (
            "",
            format!(
                "<CacheBehaviors><Quantity>1</Quantity><Items><CacheBehavior>\
                 <PathPattern>/images/*</PathPattern><TargetOriginId>primary</TargetOriginId>\
                 <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>{attachment}\
                 {LEGACY_CACHE_KEY}</CacheBehavior></Items></CacheBehaviors>"
            ),
        ),
    };
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>{HOST}</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>{on_default}\
         {LEGACY_CACHE_KEY}</DefaultCacheBehavior>{behaviors}\
         <Comment>{reference}</Comment><Enabled>true</Enabled></DistributionConfig>"
    )
}

/// Create the one real-time log configuration these rows attach, answering its ARN.
async fn stored_configuration(router: &MultiServiceRouter, name: &str) -> String {
    let row = Submitted {
        case: "the configuration the rows attach",
        name: name.to_string(),
        sampling_rate: 100,
        end_points: vec![Endpoint::kinesis(name)],
        fields: strings(&["timestamp", "c-ip"]),
    };
    let answer = create_accepted(router, &row).await;
    let arn = config_node(&answer, row.case, "the create's answer")
        .text_at("ARN")
        .unwrap_or_default()
        .to_string();
    assert!(
        !arn.is_empty(),
        "case {}: expected a minted ARN, got {}",
        row.case,
        answer.raw
    );
    arn
}

/// One value a cache behaviour's `RealtimeLogConfigArn` carries, and the answer it earns.
struct Reference {
    case: &'static str,
    /// The value the member carries, as the request writes it.
    value: String,
    status: u16,
    code: &'static str,
    sentence: &'static str,
}

/// RULE: `RealtimeLogConfigArn` carries an ARN, so a value that is no ARN at all is the
/// parameter that is wrong (`InvalidArgument`, 400, naming that parameter), an ARN this API
/// can read that no configuration answers to is the configuration that is absent
/// (`NoSuchRealtimeLogConfig`, 404), and the configuration's own ARN attaches.
///
/// The rows span the FORMS a value takes on either side of that line — the configuration's
/// bare NAME, a word of no form at all, an ARN cut short of its segments, one whose resource
/// part is empty, an ARN of this service naming a configuration that was never created, and an
/// ARN of ANOTHER account's — and each is driven through the default cache behaviour and
/// through an ordered one, which is the walk the rule holds over.
#[tokio::test]
async fn a_reference_member_that_carries_an_arn_is_read_as_one_before_it_is_resolved() {
    let router = emulator();
    let name = "reference-class-log-configuration";
    let arn = stored_configuration(&router, name).await;

    let rows: Vec<Reference> = vec![
        Reference {
            case: "the configuration's own name, which is no ARN",
            value: name.to_string(),
            status: 400,
            code: INVALID_ARGUMENT,
            sentence: INVALID_REFERENCE_SENTENCE,
        },
        Reference {
            case: "a bare word of no form at all",
            value: "not-an-arn".to_string(),
            status: 400,
            code: INVALID_ARGUMENT,
            sentence: INVALID_REFERENCE_SENTENCE,
        },
        Reference {
            case: "an ARN cut short of its segments",
            value: format!("arn:aws:cloudfront::{ACCOUNT_ID}"),
            status: 400,
            code: INVALID_ARGUMENT,
            sentence: INVALID_REFERENCE_SENTENCE,
        },
        Reference {
            case: "an ARN whose resource part names nothing",
            value: format!("arn:aws:cloudfront::{ACCOUNT_ID}:"),
            status: 400,
            code: INVALID_ARGUMENT,
            sentence: INVALID_REFERENCE_SENTENCE,
        },
        Reference {
            case: "an ARN of this service naming a configuration that was never created",
            value: format!("arn:aws:cloudfront::{ACCOUNT_ID}:realtime-log-config/never-created"),
            status: 404,
            code: NO_SUCH_REALTIME_LOG_CONFIG,
            sentence: NO_SUCH_CONFIGURATION_SENTENCE,
        },
        Reference {
            case: "an ARN naming another account's configuration",
            value: format!("arn:aws:cloudfront::000000000001:realtime-log-config/{name}"),
            status: 404,
            code: NO_SUCH_REALTIME_LOG_CONFIG,
            sentence: NO_SUCH_CONFIGURATION_SENTENCE,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let Reference {
            case,
            value,
            status,
            code,
            sentence,
        } = row;
        for ordered in [false, true] {
            let where_ = match ordered {
                false => "the default cache behaviour",
                true => "an ordered cache behaviour",
            };
            let case = format!("{case} on {where_}");
            let reference = format!("ref-reference-class-{index}-{ordered}");
            let answer =
                create_distribution(&router, &config_attaching(&reference, value, ordered)).await;
            assert_eq!(
                answer.status, *status,
                "case {case}: expected HTTP {status}, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                *code,
                "case {case}: expected {code}, got {:?} in {}",
                answer.error_code(),
                answer.raw
            );
            let actual = message(&answer);
            assert_eq!(
                actual, *sentence,
                "case {case}: expected the sentence {sentence:?}, got {actual:?}"
            );
        }
    }

    // The control, on both behaviours: the configuration's own ARN is accepted and ATTACHES,
    // which is what makes the refusals above about the value rather than about the member.
    for (ordered, reference) in [
        (false, "ref-reference-class-attached-default"),
        (true, "ref-reference-class-attached-ordered"),
    ] {
        let created = create_distribution(&router, &config_attaching(reference, &arn, ordered)).await;
        assert_eq!(
            created.status, 201,
            "case the configuration's own ARN (ordered={ordered}): expected HTTP 201, got {} with \
             {}",
            created.status, created.raw
        );
        let attached = created
            .root()
            .find_text("RealtimeLogConfigArn")
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            attached, arn,
            "case the configuration's own ARN (ordered={ordered}): expected the behaviour to \
             attach {arn:?}, got {attached:?}"
        );
    }

    // The rule belongs to the configuration, not to the create: the UPDATE that replaces a
    // whole configuration reads the same member the same way.
    let seeded = create_distribution(
        &router,
        &config_attaching("ref-reference-class-updated", &arn, false),
    )
    .await;
    let id = seeded.root().find_text("Id").unwrap_or_default().to_string();
    let etag = seeded.header("etag").to_string();
    let updated = update_distribution(
        &router,
        &id,
        &config_attaching("ref-reference-class-updated", name, false),
        Some(&etag),
    )
    .await;
    assert_eq!(
        updated.status, 400,
        "case the update naming the configuration by name: expected HTTP 400, got {} with {}",
        updated.status, updated.raw
    );
    assert_eq!(
        message(&updated),
        INVALID_REFERENCE_SENTENCE,
        "case the update naming the configuration by name: expected the sentence this parameter \
         is refused with, got {}",
        updated.raw
    );
}

// ---------------------------------------------------------------------------
// A logging block that enables nothing
// ---------------------------------------------------------------------------

/// A `DistributionConfig` whose `Logging` states `enabled`, `bucket` and `prefix`.
fn config_logging(reference: &str, enabled: bool, bucket: &str, prefix: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>{HOST}</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>{LEGACY_CACHE_KEY}\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment>\
         <Logging><Enabled>{enabled}</Enabled><IncludeCookies>false</IncludeCookies>\
         <Bucket>{}</Bucket><Prefix>{}</Prefix></Logging>\
         <PriceClass>PriceClass_All</PriceClass>\
         <Enabled>true</Enabled></DistributionConfig>",
        escape(bucket),
        escape(prefix)
    )
}

/// The `Logging` block of `answer`, as `(Enabled, Bucket, Prefix)`.
fn logging_of(answer: &Answer, case: &str) -> (String, String, String) {
    let logging: &Node = answer
        .root()
        .descendant("Logging")
        .unwrap_or_else(|| panic!("case {case}: the answer carries no Logging element: {}", answer.raw));
    let member = |name: &str| logging.text_at(name).unwrap_or_default().to_string();
    (member("Enabled"), member("Bucket"), member("Prefix"))
}

/// One logging block a row submits, and what every later read of it must report.
struct Logging {
    case: &'static str,
    enabled: bool,
    bucket: &'static str,
    prefix: &'static str,
}

impl Logging {
    /// The destination the stored configuration carries: the one submitted while logging is
    /// ON, and no destination at all while it is off.
    fn stored(&self) -> (String, String) {
        match self.enabled {
            true => (self.bucket.to_string(), self.prefix.to_string()),
            false => (String::new(), String::new()),
        }
    }
}

/// The logging blocks the rule is asserted over: logging off against each combination of the
/// two destination members, and — as the control — logging ON against the same values.
const LOGGING_ROWS: &[Logging] = &[
    Logging {
        case: "logging off against a bucket and a prefix",
        enabled: false,
        bucket: "cf-logs-discarded.s3.amazonaws.com",
        prefix: "cdn/",
    },
    Logging {
        case: "logging off against a bucket and no prefix",
        enabled: false,
        bucket: "cf-logs-discarded-two.s3.us-west-2.amazonaws.com",
        prefix: "",
    },
    Logging {
        case: "logging off against a prefix and no bucket",
        enabled: false,
        bucket: "",
        prefix: "orphaned/",
    },
    Logging {
        case: "logging off against neither",
        enabled: false,
        bucket: "",
        prefix: "",
    },
    Logging {
        case: "logging on against a bucket and a prefix",
        enabled: true,
        bucket: "cf-logs-kept.s3.amazonaws.com",
        prefix: "kept/",
    },
];

/// RULE: a `Logging` block that enables no logging names no destination — "if you specify
/// `false` for `Enabled` but you specify values for `Bucket` and `prefix`, the values are
/// automatically deleted" — so every read of the stored configuration reports both members
/// empty, while a block that enables logging keeps what it named.
///
/// Asserted on the record each of the two writers of a whole `DistributionConfig` stored (the
/// create and the update), through both readers of it (`GetDistribution` and
/// `GetDistributionConfig`), so what is read back is the stored configuration rather than the
/// answer to one call.
#[tokio::test]
async fn a_logging_block_that_enables_nothing_reads_back_with_no_destination() {
    let router = emulator();

    for (index, row) in LOGGING_ROWS.iter().enumerate() {
        let case = row.case;
        let reference = format!("ref-logging-discarded-{index}");
        let created = create_distribution(
            &router,
            &config_logging(&reference, row.enabled, row.bucket, row.prefix),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected HTTP 201, got {} with {}",
            created.status, created.raw
        );
        let id = created.root().find_text("Id").unwrap_or_default().to_string();
        let (bucket, prefix) = row.stored();

        // The create's own answer, the distribution read back, and the configuration read
        // back: one stored record, so all three report it.
        let config_read = call(
            &router,
            "GET",
            &format!("/{API_VERSION}/distribution/{id}/config"),
            None,
            None,
        )
        .await;
        for (surface, answer) in [
            ("the create's answer", &created),
            ("GetDistribution", &get_distribution(&router, &id).await),
            ("GetDistributionConfig", &config_read),
        ] {
            let (enabled, read_bucket, read_prefix) = logging_of(answer, case);
            assert_eq!(
                enabled,
                row.enabled.to_string(),
                "case {case}: expected {surface} to report Enabled {}, got {enabled:?}",
                row.enabled
            );
            assert_eq!(
                read_bucket, bucket,
                "case {case}: expected {surface} to report Bucket {bucket:?}, got {read_bucket:?}"
            );
            assert_eq!(
                read_prefix, prefix,
                "case {case}: expected {surface} to report Prefix {prefix:?}, got {read_prefix:?}"
            );
        }

        // The same rule on the UPDATE path: the configuration a full-replace update stores is
        // read the same way, so a read-modify-write cannot smuggle a discarded destination
        // back in.
        let switched = Logging {
            case,
            enabled: !row.enabled,
            bucket: "cf-logs-switched.s3.amazonaws.com",
            prefix: "switched/",
        };
        let updated = update_distribution(
            &router,
            &id,
            &config_logging(&reference, switched.enabled, switched.bucket, switched.prefix),
            Some(created.header("etag")),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case}: expected the update to land, got {} with {}",
            updated.status, updated.raw
        );
        let (bucket, prefix) = switched.stored();
        let (enabled, read_bucket, read_prefix) =
            logging_of(&get_distribution(&router, &id).await, case);
        assert_eq!(
            enabled,
            switched.enabled.to_string(),
            "case {case}: expected the updated record to report Enabled {}, got {enabled:?}",
            switched.enabled
        );
        assert_eq!(
            read_bucket, bucket,
            "case {case}: expected the updated record to report Bucket {bucket:?}, got \
             {read_bucket:?}"
        );
        assert_eq!(
            read_prefix, prefix,
            "case {case}: expected the updated record to report Prefix {prefix:?}, got \
             {read_prefix:?}"
        );
    }
}

/// The same rule, on the other configuration that carries a logging block:
/// `StreamingLoggingConfig$Enabled` documents it word for word, so a streaming distribution
/// stored with logging off reads back with no destination either.
#[tokio::test]
async fn a_streaming_distribution_discards_the_destination_of_a_disabled_logging_block() {
    let router = emulator();
    let reference = "ref-streaming-logging-discarded";
    let body = format!(
        "<StreamingDistributionConfig \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <S3Origin><DomainName>media-discarded.s3.amazonaws.com</DomainName>\
         <OriginAccessIdentity></OriginAccessIdentity></S3Origin>\
         <Comment>{reference}</Comment>\
         <Logging><Enabled>false</Enabled>\
         <Bucket>rtmp-logs-discarded.s3.amazonaws.com</Bucket><Prefix>rtmp/</Prefix></Logging>\
         <TrustedSigners><Enabled>false</Enabled><Quantity>0</Quantity></TrustedSigners>\
         <Enabled>true</Enabled></StreamingDistributionConfig>"
    );
    let created = call(
        &router,
        "POST",
        &format!("/{API_VERSION}/streaming-distribution"),
        Some(&body),
        None,
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case the streaming create: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().find_text("Id").unwrap_or_default().to_string();
    let read = call(
        &router,
        "GET",
        &format!("/{API_VERSION}/streaming-distribution/{id}"),
        None,
        None,
    )
    .await;
    for (surface, answer) in [("the create's answer", &created), ("the read back", &read)] {
        let (enabled, bucket, prefix) = logging_of(answer, "the streaming distribution");
        assert_eq!(
            enabled, "false",
            "case the streaming distribution: expected {surface} to report logging off, got \
             {enabled:?}"
        );
        assert_eq!(
            bucket, "",
            "case the streaming distribution: expected {surface} to report no Bucket, got \
             {bucket:?}"
        );
        assert_eq!(
            prefix, "",
            "case the streaming distribution: expected {surface} to report no Prefix, got \
             {prefix:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Key material read back byte for byte
// ---------------------------------------------------------------------------

/// RULE: `EncodedKey` carries PEM key material, whose bytes ARE the value — a PEM document is
/// terminated by a line ending after its `-----END …-----` line — so every read of a stored
/// public key answers the material byte for byte as it was uploaded.
///
/// The rows differ along the terminator a client's own PEM file carries: none at all, one line
/// feed, a carriage-return pair, and a blank line after the envelope.
#[tokio::test]
async fn a_public_key_reads_back_its_material_byte_for_byte() {
    let router = emulator();
    // (case, what the row appends to the envelope)
    let terminators = [
        ("no terminator at all", ""),
        ("the line feed a PEM file ends with", "\n"),
        ("a carriage return and a line feed", "\r\n"),
        ("a blank line after the envelope", "\n\n"),
    ];

    for (index, (case, terminator)) in terminators.iter().enumerate() {
        let row = Key {
            case: (*case).to_string(),
            caller_reference: format!("public-key-verbatim-{index}"),
            name: format!("public-key-verbatim-{index}"),
            encoded_key: format!("{}{terminator}", pem(index % 4, 'V')),
            comment: Some("read back byte for byte".to_string()),
        };
        let created = create_key(&router, &row.xml()).await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected HTTP 201, got {} with {}",
            created.status, created.raw
        );
        let id = created.root().find_text("Id").unwrap_or_default().to_string();

        for (surface, answer) in [
            ("the create's answer", &created),
            ("GetPublicKey", &get_key(&router, &id).await),
            (
                "GetPublicKeyConfig",
                &call(
                    &router,
                    "GET",
                    &format!("/{API_VERSION}/public-key/{id}/config"),
                    None,
                    None,
                )
                .await,
            ),
        ] {
            let read = answer
                .root()
                .find_text("EncodedKey")
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                read, row.encoded_key,
                "case {case}: expected {surface} to report the material as sent ({:?}), got {:?}",
                row.encoded_key, read
            );
        }
    }
}

// ---------------------------------------------------------------------------
// A publish weighs its version against the one the resource stands at
// ---------------------------------------------------------------------------

/// RULE: a publish's `If-Match` names the version of the stage it READS, and it is weighed
/// before the resource is reported — so publishing a connection function that was DELETED is a
/// verdict on the header, the deleted function standing at no version at all, at the version
/// the caller really read as much as at one no function ever stood at.
#[tokio::test]
async fn publishing_a_deleted_connection_function_reports_the_version_as_not_valid() {
    let router = emulator();
    let kvs_arn = key_value_store_arn(&router, "refusal_class_store").await;
    let table = connection_function_table(&kvs_arn);
    let create = table
        .first()
        .cloned()
        .expect("the create table carries at least one row");

    let created = create_connection_function(&router, &create.xml()).await;
    assert_eq!(
        created.status, 201,
        "case the seed create: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .find_text("Id")
        .unwrap_or_default()
        .to_string();
    let etag = created.header("etag").to_string();

    let deleted = delete_connection_function(&router, &id, &etag).await;
    assert_eq!(
        deleted.status, 204,
        "case the delete: expected HTTP 204, got {} with {}",
        deleted.status, deleted.raw
    );

    // The version the caller really read, and one that is well formed and was never this
    // function's: the function is not there either way, which is what the refusal has
    // to say.
    for (case, if_match) in [
        ("the version the create handed back", etag.as_str()),
        ("a version token no function ever stood at", "E1ABCDEFGHIJKL"),
    ] {
        let republish = publish_connection_function(&router, &id, if_match).await;
        assert_eq!(
            republish.status, 400,
            "case {case}: expected HTTP 400 publishing the deleted function, got {} with {}",
            republish.status, republish.raw
        );
        assert_eq!(
            republish.error_code(),
            "InvalidIfMatchVersion",
            "case {case}: expected InvalidIfMatchVersion, got {:?} in {}",
            republish.error_code(),
            republish.raw
        );
        assert_eq!(
            message(&republish),
            "The If-Match version is missing or not valid for the resource.",
            "case {case}: expected the sentence this refusal carries, got {}",
            republish.raw
        );
    }
}

// ---------------------------------------------------------------------------
// An absent member states no value
// ---------------------------------------------------------------------------

/// A `DistributionConfig` carrying TWO Amazon S3 origins, the second of which states an
/// `S3OriginConfig` element with no `OriginAccessIdentity` child at all — the one member that
/// element declares `@required`
/// (`smithy_query(query="shape",shape="S3OriginConfig")`). Every other member a complete
/// configuration needs is stated, so the absent one is the only violation the boundary reports.
fn two_origin_distribution_config(reference: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>2</Quantity><Items>\
         <Origin><Id>origin-0</Id><DomainName>origin-0.example.com</DomainName>\
         <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig></Origin>\
         <Origin><Id>origin-1</Id><DomainName>origin-1.example.com</DomainName>\
         <S3OriginConfig></S3OriginConfig></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>origin-0</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <ForwardedValues><QueryString>false</QueryString>\
         <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
         <MinTTL>0</MinTTL></DefaultCacheBehavior>\
         <Comment>for {reference}</Comment>\
         <PriceClass>PriceClass_All</PriceClass><Enabled>true</Enabled>\
         </DistributionConfig>"
    )
}

/// One request that leaves a required member out: what it is a case of, where it is sent, the
/// document it carries, and the member the refusal must name.
struct AbsentMember {
    case: &'static str,
    method: &'static str,
    path: String,
    body: String,
    /// The `If-Match` header the route requires, left out of the request when `None`.
    if_match: Option<String>,
    /// The member path the validation sentence states, as the boundary spells it.
    member: &'static str,
    /// Whether the sentence states the `null` standing for the value the request never sent —
    /// false for a member whose value this API withholds whatever the request carried.
    states_null: bool,
}

/// RULE: the request-validation sentence states the value a clause is about before the member
/// it is about, and the value of an ABSENT member is `null` — so it is reported as
/// `Value null at '<member>' failed to satisfy constraint: Member must not be null`, whatever
/// the member and whichever document it belongs to; the one exception is a member whose shape
/// the model marks `@sensitive`, whose value no answer of this API states, so the clause about
/// it states none at all.
///
/// The rows differ along which required member the request leaves out and how deep it sits:
/// `UpdateFunction`'s own `FunctionCode` (the whole point of the call, and the one sensitive
/// member of this request), a member of a nested element, a member of the payload itself, and a
/// member nested under an INDEX of a list the payload carries.
#[tokio::test]
async fn an_absent_member_states_the_null_it_carried() {
    let router = emulator();
    let kvs_arn = key_value_store_arn(&router, "absent_member_store").await;
    let table = function_table(&kvs_arn);
    let create = table
        .first()
        .cloned()
        .expect("the create table carries at least one row");
    let created = create_function(&router, &create.xml()).await;
    assert_eq!(
        created.status, 201,
        "case the seed create: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let etag = created.header("etag").to_string();

    let rows: Vec<AbsentMember> = vec![
        AbsentMember {
            case: "UpdateFunction carrying no FunctionCode",
            method: "PUT",
            path: format!("/{API_VERSION}/function/{}", create.name),
            body: format!(
                "<UpdateFunctionRequest \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">{}\
                 </UpdateFunctionRequest>",
                create.config_xml()
            ),
            if_match: Some(etag.clone()),
            member: "functionCode",
            states_null: false,
        },
        AbsentMember {
            case: "UpdateFunction whose configuration states no comment",
            method: "PUT",
            path: format!("/{API_VERSION}/function/{}", create.name),
            body: format!(
                "<UpdateFunctionRequest \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
                 <FunctionConfig><Runtime>{}</Runtime></FunctionConfig>\
                 <FunctionCode>{}</FunctionCode></UpdateFunctionRequest>",
                create.runtime,
                base64(&create.code)
            ),
            if_match: Some(etag.clone()),
            member: "functionConfig.comment",
            states_null: true,
        },
        AbsentMember {
            case: "UpdateFunction carrying no FunctionConfig element at all",
            method: "PUT",
            path: format!("/{API_VERSION}/function/{}", create.name),
            body: format!(
                "<UpdateFunctionRequest \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
                 <FunctionCode>{}</FunctionCode></UpdateFunctionRequest>",
                base64(&create.code)
            ),
            if_match: Some(etag.clone()),
            member: "functionConfig",
            states_null: true,
        },
        AbsentMember {
            case: "CreateDistribution whose second origin states no OriginAccessIdentity",
            method: "POST",
            path: format!("/{API_VERSION}/distribution"),
            body: two_origin_distribution_config("absent-member-origins"),
            if_match: None,
            // The INDEX comes from the submitted document and is spelled by the boundary,
            // which numbers the items of a list from one.
            member: "distributionConfig.origins.items.2.member.s3OriginConfig.\
                     originAccessIdentity",
            states_null: true,
        },
    ];

    for row in rows {
        let AbsentMember {
            case,
            method,
            path,
            body,
            if_match,
            member,
            states_null,
        } = row;
        let answer = call(&router, method, &path, Some(&body), if_match.as_deref()).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            MALFORMED_XML,
            "case {case}: expected {MALFORMED_XML}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
        let expected = format!(
            "1 validation error detected: Value {}at '{member}' failed to satisfy constraint: \
             Member must not be null",
            if states_null { "null " } else { "" }
        );
        let actual = message(&answer);
        assert_eq!(
            actual, expected,
            "case {case}: expected the sentence {expected:?}, got {actual:?}"
        );
    }

    // Nothing was stored by any of them: the function still stands at the version its create
    // handed back, so a refused update versioned nothing.
    let described = call(
        &router,
        "GET",
        &format!("/{API_VERSION}/function/{}/describe", create.name),
        None,
        None,
    )
    .await;
    assert_eq!(
        described.header("etag"),
        etag,
        "expected the refused updates to leave the stored version alone, got {}",
        described.raw
    );
}
