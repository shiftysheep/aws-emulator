// SPDX-License-Identifier: CC0-1.0

//! WHEN the ARGUMENTS an S3 Metadata table call states are judged, relative to the
//! configuration the call addresses and to the state that configuration is in.
//!
//! The rule: what a request's own ARGUMENTS decide — an ARN outside the form its member
//! publishes, a member the algorithm it names requires — can be judged with nothing but the
//! request and is wrong on every configuration, so S3 answers it before it resolves the bucket's
//! metadata configuration; a rule about the STATE a configuration is asked to take — an
//! encryption container beside a state that leaves no table behind — and a rule that needs the
//! CONFIGURATION itself — the status its journal table is in, the role it already carries — are
//! judged afterwards, against the configuration the call acts on, so a bucket carrying none is
//! answered about the configuration. A caller told "there is no configuration here"
//! where the real fault is the ARN in the request it just sent goes on to create state it did not
//! need, and one told to wait for a table where its KMS key ARN is malformed waits forever.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour — status, `<Code>`, `<Message>`, `<BucketName>` — and what a later read of the
//! configuration reports.
//!
//! The rows differ along what the rule generalises over: WHICH call states the argument (the
//! create of a whole configuration, and the annotation and inventory table updates), WHICH
//! member carries it (the IAM role, the encryption container's algorithm and its KMS key ARN),
//! the FORM a value outside the published one takes (a bare name, an ARN of another service, an
//! ARN of another IAM resource, one carrying a Region, one written blank, one of whitespace, a
//! bare KMS key id, a KMS alias ARN), and WHICH RULE the document breaks (a value wrong in
//! itself, the member an algorithm requires, an encryption configuration beside a disable, and
//! none at all).

use super::bucket_lifecycle::{create_bucket, router, send, Answer};
use super::bucket_metadata_configuration::{
    create_metadata_configuration, get_metadata_configuration, wait_for_the_tables, ANNOTATION_ROLE,
    KMS_KEY_ARN, XMLNS,
};
use super::object_and_tagging_roundtrip::text;

/// The code every semantic refusal of this family carries, and the status it is rendered at.
/// Spelled out here rather than read from the service's own constants, so this suite pins the
/// wire contract a client branches on and not the implementation's spelling of it — as every
/// code and sentence below is.
const INVALID_REQUEST_CODE: &str = "InvalidRequest";
/// See [`INVALID_REQUEST_CODE`].
const INVALID_REQUEST_STATUS: u16 = 400;

/// The sentence S3 refuses a `Role` that is not written as the ARN of an IAM role with: fixed
/// text whose angle-bracket tokens are S3's own wording of the form, not placeholders anything
/// fills, so nothing of the request appears in it.
const INVALID_ROLE_ARN_MESSAGE: &str = "The specified Role ARN isn't valid. Role ARNs must be in \
     this format: \"arn:<partition>:iam::<account-id>:role/<role-name>\".";

/// The sentence S3 refuses an encryption container naming the S3-managed algorithm with a KMS
/// key beside it with: fixed text naming the combination refused and both ways out of it.
const KMS_KEY_FORBIDDEN_MESSAGE: &str =
    "When sseAlgorithm is set to \"AES256\", you can't specify a value for KmsKeyArn. Either set \
     sseAlgorithm to \"aws:kms\", or remove the KmsKeyArn value, and then try again.";

/// The sentence S3 refuses a KMS key named by something that is not a KMS key ARN with: fixed
/// text asking for the FORMAT to be checked, so the value sent is not echoed back.
const KMS_KEY_MALFORMED_MESSAGE: &str =
    "The specified KMS key ARN isn't valid. Double-check the format of your KMS key ARN, and \
     then try again.";

/// The sentence it carries for an encryption container naming the KMS algorithm with no key beside
/// it — a rule the document alone decides, so it too is answered ahead of the configuration.
const KMS_KEY_REQUIRED_MESSAGE: &str =
    "When sseAlgorithm is set to \"aws:kms\", you must specify a value for KmsKeyArn. Either set \
     sseAlgorithm to \"AES256\", or specify the KmsKeyArn value, and then try again.";

/// The code, sentence and status a call addressing the metadata configuration of a bucket that
/// carries none earns.
const NOT_FOUND_CODE: &str = "MetadataConfigurationNotFound";
/// See [`NOT_FOUND_CODE`].
const NOT_FOUND_MESSAGE: &str = "The metadata configuration was not found";
/// See [`NOT_FOUND_CODE`] — a resource that is not there, not a request that is malformed.
const NOT_FOUND_STATUS: u16 = 404;

/// The code, sentence and status an AUTHORIZATION failure earns, both fixed text (Amazon S3
/// *Error responses*).
const ACCESS_DENIED_CODE: &str = "AccessDenied";
/// See [`ACCESS_DENIED_CODE`].
const ACCESS_DENIED_MESSAGE: &str = "Access Denied";
/// See [`ACCESS_DENIED_CODE`] — "403 Forbidden (access denied)".
const ACCESS_DENIED_STATUS: u16 = 403;

/// Account ids that are NOT the one account this emulator serves, so a role ARN carrying one
/// names a role of another account — one its caller has no `iam:PassRole` permission for, since
/// only the account owning a role can grant that.
const OTHER_ACCOUNTS: [&str; 2] = ["123456789012", "111122223333"];

/// An `EncryptionConfiguration` naming `algorithm`, with a KMS key ARN beside it only where the
/// row states one.
fn encryption_of(algorithm: &str, key: Option<&str>) -> String {
    let key = key
        .map(|key| format!("<KmsKeyArn>{key}</KmsKeyArn>"))
        .unwrap_or_default();
    format!(
        "<EncryptionConfiguration><SseAlgorithm>{algorithm}</SseAlgorithm>{key}\
         </EncryptionConfiguration>"
    )
}

/// An `AnnotationTableConfigurationUpdates` document naming `state`, with the `Role` and the
/// encryption container the row states.
fn annotation_updates(state: &str, role: Option<&str>, encryption: Option<String>) -> String {
    let role = role
        .map(|role| format!("<Role>{role}</Role>"))
        .unwrap_or_default();
    let encryption = encryption.unwrap_or_default();
    format!(
        "<AnnotationTableConfiguration xmlns=\"{XMLNS}\">\
         <ConfigurationState>{state}</ConfigurationState>{encryption}{role}\
         </AnnotationTableConfiguration>"
    )
}

/// An `InventoryTableConfigurationUpdates` document naming `state`, with the encryption container
/// the row states.
fn inventory_updates(state: &str, encryption: Option<String>) -> String {
    let encryption = encryption.unwrap_or_default();
    format!(
        "<InventoryTableConfiguration xmlns=\"{XMLNS}\">\
         <ConfigurationState>{state}</ConfigurationState>{encryption}\
         </InventoryTableConfiguration>"
    )
}

/// A `MetadataConfiguration` whose journal table expires no record, with the annotation table
/// the row states — the whole of what a configuration must state is its journal table
/// (`MetadataConfiguration$JournalTableConfiguration` is its only required member).
fn configuration_with(annotation: Option<String>) -> String {
    let annotation = annotation.unwrap_or_default();
    format!(
        "<MetadataConfiguration xmlns=\"{XMLNS}\"><JournalTableConfiguration>\
         <RecordExpiration><Expiration>DISABLED</Expiration></RecordExpiration>\
         </JournalTableConfiguration>{annotation}</MetadataConfiguration>"
    )
}

/// An `AnnotationTableConfiguration` container for a CREATE, naming `state` and `role`.
fn annotation_container(state: &str, role: Option<&str>) -> String {
    let role = role
        .map(|role| format!("<Role>{role}</Role>"))
        .unwrap_or_default();
    format!(
        "<AnnotationTableConfiguration><ConfigurationState>{state}</ConfigurationState>{role}\
         </AnnotationTableConfiguration>"
    )
}

/// One row of the argument table: the subresource the update addresses, the document it carries,
/// and the refusal that document earns WHEREVER the configuration stands.
struct Argument {
    case: &'static str,
    subresource: &'static str,
    payload: String,
    message: &'static str,
}

/// The rows whose value is wrong in itself, so each is answered about the VALUE and never about
/// the configuration: the role ARN forms, and the encryption container's two value faults, over
/// both tables whose updates carry one.
fn argument_rows() -> Vec<Argument> {
    let role_forms: Vec<(&'static str, Option<&'static str>)> = vec![
        ("a bare role name", Some("s3-metadata-annotations")),
        (
            "an ARN of another service",
            Some("arn:aws:s3:::s3-metadata-annotations"),
        ),
        (
            "an ARN of another IAM resource",
            Some("arn:aws:iam::000000000000:user/s3-metadata-annotations"),
        ),
        (
            "a role ARN carrying a Region",
            Some("arn:aws:iam:us-east-1:000000000000:role/s3-metadata-annotations"),
        ),
        (
            "a role ARN naming no role at all",
            Some("arn:aws:iam::000000000000:role/"),
        ),
        ("a Role written blank", Some("")),
        ("a Role of whitespace", Some("   ")),
    ];
    let mut rows: Vec<Argument> = role_forms
        .into_iter()
        .map(|(case, role)| Argument {
            case,
            subresource: "metadataAnnotationTable",
            payload: annotation_updates("ENABLED", role, None),
            message: INVALID_ROLE_ARN_MESSAGE,
        })
        .collect();
    rows.extend([
        Argument {
            case: "the annotation table, the S3-managed algorithm with a KMS key beside it",
            subresource: "metadataAnnotationTable",
            payload: annotation_updates(
                "ENABLED",
                Some(ANNOTATION_ROLE),
                Some(encryption_of("AES256", Some(KMS_KEY_ARN))),
            ),
            message: KMS_KEY_FORBIDDEN_MESSAGE,
        },
        Argument {
            case: "the inventory table, the S3-managed algorithm with a KMS key beside it",
            subresource: "metadataInventoryTable",
            payload: inventory_updates("ENABLED", Some(encryption_of("AES256", Some(KMS_KEY_ARN)))),
            message: KMS_KEY_FORBIDDEN_MESSAGE,
        },
        Argument {
            case: "the annotation table, a bare KMS key id where the ARN belongs",
            subresource: "metadataAnnotationTable",
            payload: annotation_updates(
                "ENABLED",
                Some(ANNOTATION_ROLE),
                Some(encryption_of(
                    "aws:kms",
                    Some("aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
                )),
            ),
            message: KMS_KEY_MALFORMED_MESSAGE,
        },
        Argument {
            case: "the inventory table, a KMS ALIAS ARN where a key ARN belongs",
            subresource: "metadataInventoryTable",
            payload: inventory_updates(
                "ENABLED",
                Some(encryption_of(
                    "aws:kms",
                    Some("arn:aws:kms:us-east-1:000000000000:alias/metadata"),
                )),
            ),
            message: KMS_KEY_MALFORMED_MESSAGE,
        },
        Argument {
            case: "the inventory table, an ARN of another service where a key ARN belongs",
            subresource: "metadataInventoryTable",
            payload: inventory_updates(
                "ENABLED",
                Some(encryption_of("aws:kms", Some("arn:aws:s3:::metadata-key"))),
            ),
            message: KMS_KEY_MALFORMED_MESSAGE,
        },
    ]);
    rows
}

/// The rows whose document breaks a rule of its own that is not about a value being wrong in
/// itself: the member the KMS algorithm requires. Each needs nothing but the request to judge, so
/// each is answered about the DOCUMENT wherever the configuration stands.
fn state_rows() -> Vec<Argument> {
    vec![
        Argument {
            case: "the annotation table, the KMS algorithm with no key beside it",
            subresource: "metadataAnnotationTable",
            payload: annotation_updates(
                "ENABLED",
                Some(ANNOTATION_ROLE),
                Some(encryption_of("aws:kms", None)),
            ),
            message: KMS_KEY_REQUIRED_MESSAGE,
        },
        Argument {
            case: "the inventory table, the KMS algorithm with no key beside it",
            subresource: "metadataInventoryTable",
            payload: inventory_updates("ENABLED", Some(encryption_of("aws:kms", None))),
            message: KMS_KEY_REQUIRED_MESSAGE,
        },
    ]
}

/// The rows whose document breaks a rule about the STATE the configuration is asked to take: an
/// encryption container beside a state that leaves no table to encrypt. Such a rule is about a
/// table of a configuration, so it is judged on the FAR SIDE of that configuration — a bucket
/// carrying none is answered about the configuration instead.
fn configuration_state_rows() -> Vec<Argument> {
    vec![
        Argument {
            case: "the annotation table, an encryption configuration beside a disable",
            subresource: "metadataAnnotationTable",
            payload: annotation_updates("DISABLED", None, Some(encryption_of("AES256", None))),
            message: "When you're disabling an annotation table, you can't change its encryption \
                      configuration. To disable the annotation table, remove the encryption \
                      configuration from the request, and then try again.",
        },
        Argument {
            case: "the inventory table, an encryption configuration beside a disable",
            subresource: "metadataInventoryTable",
            payload: inventory_updates("DISABLED", Some(encryption_of("AES256", None))),
            message: "When you're disabling an inventory table, you can't change its encryption \
                      configuration. To disable the inventory table, remove the encryption \
                      configuration from the request, and then try again.",
        },
    ]
}

/// Create `bucket`, failing the case loudly when the create did not take.
async fn given_a_bucket(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    bucket: &str,
) {
    let created = create_bucket(router, bucket, None, None).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the bucket {bucket:?} must be created first, got {} with body {:?}",
        created.status,
        text(&created)
    );
}

/// Assert `answer` is the refusal `message` names, at this family's own code and status.
fn assert_refused(answer: &Answer, case: &str, message: &str) {
    assert_eq!(
        answer.status, INVALID_REQUEST_STATUS,
        "case {case:?}: expected HTTP {INVALID_REQUEST_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        INVALID_REQUEST_CODE,
        "case {case:?}: expected the code {INVALID_REQUEST_CODE:?}, got {:?} in {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.error_message()
    );
}

/// Assert `answer` is the refusal a call on a configuration that is not there earns, naming the
/// bucket it is about.
fn assert_not_found(answer: &Answer, case: &str, bucket: &str) {
    assert_eq!(
        answer.status, NOT_FOUND_STATUS,
        "case {case:?}: expected HTTP {NOT_FOUND_STATUS}, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        NOT_FOUND_CODE,
        "case {case:?}: expected the code {NOT_FOUND_CODE:?}, got {:?} in {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        NOT_FOUND_MESSAGE,
        "case {case:?}: expected the sentence {NOT_FOUND_MESSAGE:?}, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("BucketName").as_deref(),
        Some(bucket),
        "case {case:?}: the error document must name the bucket the request addressed, got {:?} \
         in {:?}",
        answer.element("BucketName"),
        text(answer)
    );
}

/// RULE: an argument that is wrong in itself is answered about THAT, on a bucket that carries no
/// metadata configuration at all — and the refusal records nothing.
#[tokio::test]
async fn an_argument_wrong_in_itself_is_answered_before_the_configuration() {
    let router = router();
    for (index, row) in argument_rows().iter().enumerate() {
        let bucket = format!("metadata-argument-{index}");
        given_a_bucket(&router, row.case, &bucket).await;

        let refused = send(
            &router,
            "PUT",
            &format!("/{bucket}?{}", row.subresource),
            &[],
            &row.payload,
        )
        .await;
        assert_refused(&refused, row.case, row.message);

        // Nothing was written: the bucket still carries no configuration.
        let read = get_metadata_configuration(&router, &bucket, &[]).await;
        assert_eq!(
            read.error_code(),
            NOT_FOUND_CODE,
            "case {:?}: the refused update must have recorded no configuration, got {} with \
             body {:?}",
            row.case,
            read.status,
            text(&read)
        );
    }
}

/// RULE (the other side of it): every rule the request's own ARGUMENTS decide is answered about
/// the document, on a bucket that carries no metadata configuration at all — and the refusal
/// records nothing.
#[tokio::test]
async fn a_rule_the_document_alone_decides_is_answered_before_the_configuration() {
    let router = router();
    for (index, row) in state_rows().iter().enumerate() {
        let bucket = format!("metadata-state-rule-{index}");
        given_a_bucket(&router, row.case, &bucket).await;

        let answered = send(
            &router,
            "PUT",
            &format!("/{bucket}?{}", row.subresource),
            &[],
            &row.payload,
        )
        .await;
        assert_refused(&answered, row.case, row.message);

        // Nothing was written: the bucket still carries no configuration.
        let read = get_metadata_configuration(&router, &bucket, &[]).await;
        assert_eq!(
            read.error_code(),
            NOT_FOUND_CODE,
            "case {:?}: the refused update must have recorded no configuration, got {} with \
             body {:?}",
            row.case,
            read.status,
            text(&read)
        );
    }
}

/// RULE: a document that breaks no rule of its ARGUMENTS is the one answered about the
/// CONFIGURATION: on a bucket carrying none, such an update is refused about that, naming the
/// bucket it addressed. The rows span the two tables whose updates carry an encryption container,
/// both states a document may ask for, and a rule about the state the configuration is asked to
/// take.
#[tokio::test]
async fn a_document_breaking_no_rule_is_answered_about_the_configuration() {
    let router = router();
    let mut clean: Vec<(String, &str, String)> = vec![
        (
            "the annotation table, a disable that breaks no rule".to_string(),
            "metadataAnnotationTable",
            annotation_updates("DISABLED", None, None),
        ),
        (
            "the inventory table, a disable that breaks no rule".to_string(),
            "metadataInventoryTable",
            inventory_updates("DISABLED", None),
        ),
        (
            "the annotation table, an enable whose role is an IAM role ARN".to_string(),
            "metadataAnnotationTable",
            annotation_updates("ENABLED", Some(ANNOTATION_ROLE), None),
        ),
    ];
    // A document breaking a rule about the STATE the configuration is asked to take is answered
    // about the configuration too: that rule is about a table of a configuration, and a bucket
    // carrying none has no such table.
    clean.extend(
        configuration_state_rows()
            .into_iter()
            .map(|row| (row.case.to_string(), row.subresource, row.payload)),
    );
    for (index, (case, subresource, payload)) in clean.iter().enumerate() {
        let bucket = format!("metadata-no-rule-broken-{index}");
        given_a_bucket(&router, case, &bucket).await;

        let answered = send(
            &router,
            "PUT",
            &format!("/{bucket}?{subresource}"),
            &[],
            payload,
        )
        .await;
        assert_not_found(&answered, case, &bucket);
    }
}

/// RULE: a `Role` naming a role of ANOTHER account is a call its caller may not make — "if you
/// are specifying or changing the IAM role, you must also have iam:PassRole permission for the
/// role" (each of these operations' own documentation), which only the account owning the role
/// can grant — so it is answered as the authorization failure it is, ahead of the configuration
/// the call addresses, and records nothing.
#[tokio::test]
async fn a_role_of_another_account_is_refused_as_an_authorization_failure() {
    let router = router();
    for (index, account) in OTHER_ACCOUNTS.iter().enumerate() {
        for (shape, role) in [
            ("a role of another account", format!("arn:aws:iam::{account}:role/s3-metadata")),
            (
                "a role of another account under a path",
                format!("arn:aws:iam::{account}:role/service-role/s3-metadata"),
            ),
        ] {
            let case = format!("{shape} ({account})");
            let bucket = format!("metadata-pass-role-{index}-{}", shape.len());
            given_a_bucket(&router, &case, &bucket).await;

            let refused = send(
                &router,
                "PUT",
                &format!("/{bucket}?metadataAnnotationTable"),
                &[],
                &annotation_updates("ENABLED", Some(&role), None),
            )
            .await;
            assert_eq!(
                refused.status, ACCESS_DENIED_STATUS,
                "case {case:?}: expected HTTP {ACCESS_DENIED_STATUS}, got {} with body {:?}",
                refused.status,
                text(&refused)
            );
            assert_eq!(
                refused.error_code(),
                ACCESS_DENIED_CODE,
                "case {case:?}: expected the code {ACCESS_DENIED_CODE:?}, got {:?} in {:?}",
                refused.error_code(),
                text(&refused)
            );
            assert_eq!(
                refused.error_message(),
                ACCESS_DENIED_MESSAGE,
                "case {case:?}: expected the sentence {ACCESS_DENIED_MESSAGE:?}, got {:?}",
                refused.error_message()
            );

            // The create that would record the same role is judged by the same rule, and
            // neither call wrote anything.
            let created = create_metadata_configuration(
                &router,
                &bucket,
                &[],
                &configuration_with(Some(annotation_container("ENABLED", Some(&role)))),
            )
            .await;
            assert_eq!(
                created.status, ACCESS_DENIED_STATUS,
                "case {case:?}: the create naming the same role must be refused the same way, \
                 got {} with body {:?}",
                created.status,
                text(&created)
            );
            let read = get_metadata_configuration(&router, &bucket, &[]).await;
            assert_eq!(
                read.error_code(),
                NOT_FOUND_CODE,
                "case {case:?}: neither refusal may record a configuration, got {} with body {:?}",
                read.status,
                text(&read)
            );
        }
    }
}

/// RULE: the same arguments earn the same refusal once the bucket DOES carry a configuration —
/// the ordering moved what is answered first, not what each fault is — and a refused update
/// leaves the stored configuration exactly as it was, while the well-formed update of the same
/// member is served and reads back.
#[tokio::test]
async fn the_same_arguments_are_refused_on_a_configured_bucket_and_write_nothing() {
    let router = router();
    let bucket = "metadata-argument-configured";
    given_a_bucket(&router, "the configured bucket", bucket).await;
    let recorded = create_metadata_configuration(&router, bucket, &[], &configuration_with(None))
        .await;
    assert_eq!(
        recorded.status, 200,
        "the configuration the updates act on must be recorded, got {} with body {:?}",
        recorded.status,
        text(&recorded)
    );
    // An update of a table of a configuration is served only once its journal table is in
    // service, so the rows below act on a configuration that has got there.
    wait_for_the_tables();
    let before = text(&get_metadata_configuration(&router, bucket, &[]).await);

    for row in argument_rows() {
        let refused = send(
            &router,
            "PUT",
            &format!("/{bucket}?{}", row.subresource),
            &[],
            &row.payload,
        )
        .await;
        assert_refused(&refused, row.case, row.message);
        let after = text(&get_metadata_configuration(&router, bucket, &[]).await);
        assert_eq!(
            after, before,
            "case {:?}: a refused update must leave the stored configuration exactly as it was",
            row.case
        );
    }

    // And each state rule, which the configuration's absence stood in front of above, is what
    // the very same document earns here — the rules the request alone decides, and the rules
    // about the state this configuration is asked to take alike.
    for row in state_rows().into_iter().chain(configuration_state_rows()) {
        let refused = send(
            &router,
            "PUT",
            &format!("/{bucket}?{}", row.subresource),
            &[],
            &row.payload,
        )
        .await;
        assert_refused(&refused, row.case, row.message);
    }

    // The well-formed counterpart of the refused role rows is served, and the role it names is
    // what a read of the configuration reports.
    let served = send(
        &router,
        "PUT",
        &format!("/{bucket}?metadataAnnotationTable"),
        &[],
        &annotation_updates("ENABLED", Some(ANNOTATION_ROLE), None),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "an update naming a well-formed role of this account must be served, got {} with body \
         {:?}",
        served.status,
        text(&served)
    );
    let read = text(&get_metadata_configuration(&router, bucket, &[]).await);
    assert!(
        read.contains(ANNOTATION_ROLE),
        "the role the served update applied must read back, got {read:?}"
    );
}

/// RULE: the create states the same arguments and is judged by the same rule, ahead of the
/// configuration the bucket already carries — so a malformed role ARN is answered about the ARN
/// rather than about the configuration that is in the way.
#[tokio::test]
async fn the_create_judges_its_arguments_before_the_configuration_already_there() {
    let router = router();
    let bucket = "metadata-argument-create";
    given_a_bucket(&router, "the create's bucket", bucket).await;
    let recorded =
        create_metadata_configuration(&router, bucket, &[], &configuration_with(None)).await;
    assert_eq!(
        recorded.status, 200,
        "the configuration the second create runs into must be recorded, got {} with body {:?}",
        recorded.status,
        text(&recorded)
    );

    for (case, payload, message) in [
        (
            "a bare role name",
            configuration_with(Some(annotation_container(
                "ENABLED",
                Some("s3-metadata-annotations"),
            ))),
            INVALID_ROLE_ARN_MESSAGE,
        ),
        (
            "an ARN of another IAM resource",
            configuration_with(Some(annotation_container(
                "ENABLED",
                Some("arn:aws:iam::000000000000:user/s3-metadata-annotations"),
            ))),
            INVALID_ROLE_ARN_MESSAGE,
        ),
    ] {
        let refused = create_metadata_configuration(&router, bucket, &[], &payload).await;
        assert_refused(&refused, case, message);
    }
}
