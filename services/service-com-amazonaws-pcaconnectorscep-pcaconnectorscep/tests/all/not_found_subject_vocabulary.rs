// SPDX-License-Identifier: CC0-1.0

//! One 404 builder, one word: every `ResourceNotFoundException` this service answers opens its
//! sentence with the word it carries as `ResourceType`.
//!
//! The rule: that word follows from HOW the call reached the resource. A call ADDRESSED AT a
//! resource of this service — a read, which names its subject in its own path or query, and the
//! listing of a connector's challenges — names that resource's KIND ("can be either `Connector`
//! or `Challenge`", smithy_query: doc shape ResourceNotFoundException member ResourceType); a
//! create that carries a REFERENCE to a resource in a member of its own body names that MEMBER
//! (`CreateChallenge`'s `ConnectorArn`, `CreateConnector`'s `CertificateAuthorityArn`), which is
//! the value of the request the caller has to fix. Either way it is both the subject of the
//! `Message` and the value of `ResourceType`, so a client that parses the sentence and one that
//! branches on the field are told the same thing.
//!
//! The rows below span both, over calls that address a resource and calls that reference
//! one, differing along the operation, the word named, the HTTP binding the ARN arrives in
//! (request body, path label, query string), the Region and the resource ids.

use std::sync::Arc;

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{self, label, Answer};
use service_com_amazonaws_pcaconnectorscep_pcaconnectorscep as scep;

/// A Region that is NOT the emulator default, so nothing here passes by a hardcoded one.
const REGION: &str = "eu-central-1";

/// A second Region, so no row's expectation can be met by echoing one Region's values.
const OTHER_REGION: &str = "ap-southeast-2";

/// The canonical emulator account id every ARN of this service carries.
const ACCOUNT: &str = "000000000000";

/// The request MEMBERS the two creates carry their references in, as the model spells them
/// (smithy_query: operations CreateConnector, CreateChallenge) — the words a 404 of a create
/// names.
const MEMBER_CERTIFICATE_AUTHORITY_ARN: &str = "CertificateAuthorityArn";
const MEMBER_CONNECTOR_ARN: &str = "ConnectorArn";

/// The resource KINDS of this service, spelled from that member's own documentation
/// (smithy_query: doc shape ResourceNotFoundException member ResourceType — "The resource type,
/// which can be either `Connector` or `Challenge`"): the words a call ADDRESSED AT one of its
/// resources names.
const KIND_CONNECTOR: &str = "Connector";
const KIND_CHALLENGE: &str = "Challenge";

/// Every word a 404 of this service can be about: the two kinds and the two reference members.
/// A refusal naming anything else is naming a word this API does not speak.
const VOCABULARY: &[&str] = &[
    KIND_CONNECTOR,
    KIND_CHALLENGE,
    MEMBER_CERTIFICATE_AUTHORITY_ARN,
    MEMBER_CONNECTOR_ARN,
];

/// The sentence the rule requires, spelled here independently of the service's own helper.
fn expected_message(word: &str, resource_id: &str) -> String {
    format!("{word} was not found: {resource_id}.")
}

/// A private-CA ARN of exactly the form `CertificateAuthorityArn`'s own pattern requires.
fn ca_arn(region: &str, id: &str) -> String {
    format!("arn:aws:acm-pca:{region}:{ACCOUNT}:certificate-authority/{id}")
}

/// A connector ARN of exactly the form `ConnectorArn`'s own pattern requires.
fn connector_arn(region: &str, id: &str) -> String {
    format!("arn:aws:pca-connector-scep:{region}:{ACCOUNT}:connector/{id}")
}

/// A challenge ARN: its connector's ARN plus the challenge segment `ChallengeArn`'s own pattern
/// requires.
fn challenge_arn(region: &str, connector_id: &str, challenge_id: &str) -> String {
    format!(
        "{}/challenge/{challenge_id}",
        connector_arn(region, connector_id)
    )
}

/// An emulator holding this service AND Amazon Web Services Private CA over one shared engine,
/// which is what the assembled emulator mounts: `CreateConnector` resolves the CA its
/// `CertificateAuthorityArn` references against that service's own read, so the create's
/// unresolvable-reference case needs that service answering.
fn emulator_with_private_ca() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signature verification is the emulator's own concern and is exercised elsewhere; these
    // cases are about this service's behaviour.
    router.set_request_authentication(false);
    router.register_service(scep::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_acmpca_acmprivateca::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// Which service OWNS the resource a row's refusal is about, and so which vocabulary the word it
/// expects comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    /// The missing resource is one of this service's own, whichever way the call reached it.
    ThisService,
    /// The missing resource is Amazon Web Services Private CA's.
    PrivateCa,
}

/// Which operation a row drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Call {
    /// The create whose `CertificateAuthorityArn` references a private CA.
    CreateConnector,
    /// The create whose `ConnectorArn` references the connector a password hangs off.
    CreateChallenge,
    GetConnector,
    ListChallengeMetadata,
    GetChallengeMetadata,
    GetChallengePassword,
}

impl Call {
    /// One call of this operation, naming `arn` as the ARN it cannot resolve. The ARN reaches
    /// the service the way the model binds it: in the request body, as a path label, or as a
    /// query-string value.
    async fn send(self, router: &MultiServiceRouter, region: &str, arn: &str) -> Answer {
        let encoded = label(arn);
        match self {
            Self::CreateConnector => {
                harness::call(
                    router,
                    region,
                    "POST",
                    "/connectors",
                    Some(json!({ MEMBER_CERTIFICATE_AUTHORITY_ARN: arn })),
                )
                .await
            }
            Self::CreateChallenge => {
                harness::call(
                    router,
                    region,
                    "POST",
                    "/challenges",
                    Some(json!({ MEMBER_CONNECTOR_ARN: arn })),
                )
                .await
            }
            Self::GetConnector => {
                harness::call(router, region, "GET", &format!("/connectors/{encoded}"), None).await
            }
            Self::ListChallengeMetadata => {
                harness::call(
                    router,
                    region,
                    "GET",
                    &format!("/challengeMetadata?ConnectorArn={encoded}"),
                    None,
                )
                .await
            }
            Self::GetChallengeMetadata => {
                harness::call(
                    router,
                    region,
                    "GET",
                    &format!("/challengeMetadata/{encoded}"),
                    None,
                )
                .await
            }
            Self::GetChallengePassword => {
                harness::call(
                    router,
                    region,
                    "GET",
                    &format!("/challengePasswords/{encoded}"),
                    None,
                )
                .await
            }
        }
    }
}

/// One row: a call, the ARN it cannot resolve, the service that owns the resource that ARN names
/// and the one word the refusal therefore reports as its type.
#[derive(Debug)]
struct Row {
    case: &'static str,
    region: &'static str,
    call: Call,
    arn: String,
    owner: Owner,
    word: &'static str,
}

/// The table: both creates that resolve a reference, and a read of each resource kind over each
/// binding the ARN can arrive in. Every row names different ids, so no assertion can pass by
/// echoing one value.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create whose private CA reference names no certificate authority",
            region: REGION,
            call: Call::CreateConnector,
            arn: ca_arn(REGION, "11111111-2222-3333-4444-555555555555"),
            owner: Owner::PrivateCa,
            word: MEMBER_CERTIFICATE_AUTHORITY_ARN,
        },
        Row {
            case: "the same create in another Region, naming another CA id",
            region: OTHER_REGION,
            call: Call::CreateConnector,
            arn: ca_arn(OTHER_REGION, "0123456f-89ab-cdef-0123-456789abcdef"),
            owner: Owner::PrivateCa,
            word: MEMBER_CERTIFICATE_AUTHORITY_ARN,
        },
        Row {
            case: "a create whose connector reference names no connector",
            region: REGION,
            call: Call::CreateChallenge,
            arn: connector_arn(REGION, "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
            owner: Owner::ThisService,
            word: MEMBER_CONNECTOR_ARN,
        },
        Row {
            case: "the same create in another Region, naming another connector id",
            region: OTHER_REGION,
            call: Call::CreateChallenge,
            arn: connector_arn(OTHER_REGION, "deadbeef-0000-1111-2222-333344445555"),
            owner: Owner::ThisService,
            word: MEMBER_CONNECTOR_ARN,
        },
        Row {
            case: "a read addressed at a connector that was never created",
            region: REGION,
            call: Call::GetConnector,
            arn: connector_arn(REGION, "99999999-8888-7777-6666-555544443333"),
            owner: Owner::ThisService,
            word: KIND_CONNECTOR,
        },
        Row {
            case: "a listing addressed at a connector, the ARN arriving in the query string",
            region: OTHER_REGION,
            call: Call::ListChallengeMetadata,
            arn: connector_arn(OTHER_REGION, "abcdef01-2345-6789-abcd-ef0123456789"),
            owner: Owner::ThisService,
            word: KIND_CONNECTOR,
        },
        Row {
            case: "a read addressed at a challenge under a connector that does not exist",
            region: REGION,
            call: Call::GetChallengeMetadata,
            arn: challenge_arn(
                REGION,
                "12345678-9abc-def0-1234-56789abcdef0",
                "87654321-cba9-0fed-4321-fedcba098765",
            ),
            owner: Owner::ThisService,
            word: KIND_CHALLENGE,
        },
        Row {
            case: "the password of another challenge, in another Region",
            region: OTHER_REGION,
            call: Call::GetChallengePassword,
            arn: challenge_arn(
                OTHER_REGION,
                "00000000-1111-2222-3333-444455556666",
                "66665555-4444-3333-2222-111100000000",
            ),
            owner: Owner::ThisService,
            word: KIND_CHALLENGE,
        },
    ]
}

/// Every operation that answers this error reports the SAME word in its sentence and in
/// `ResourceType`, and which word it is follows from HOW the call reached the resource.
#[tokio::test]
async fn a_not_found_names_one_word_in_its_sentence_and_in_its_resource_type() {
    for row in rows() {
        let Row {
            case,
            region,
            call,
            arn,
            owner,
            word,
        } = row;
        // A fresh emulator per row, so the ARN under test names nothing because nothing was
        // created rather than because a previous row tore something down.
        let (router, _engine) = emulator_with_private_ca();
        let answer = call.send(&router, region, &arn).await;

        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled 404 from {call:?} for {arn:?}, got {} / {:?}",
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.message(),
            expected_message(word, &arn),
            "case {case:?}: expected the not-found sentence naming {word:?}, got {:?}",
            answer.message()
        );
        assert_eq!(
            (
                answer.body["ResourceId"].as_str(),
                answer.body["ResourceType"].as_str()
            ),
            (Some(arn.as_str()), Some(word)),
            "case {case:?}: the refusal must carry the supplied ARN and the word {word:?} it is \
             about, got {:?}",
            answer.body
        );

        // The sentence and the field are one word, whichever way the call reached the resource
        // — the property that makes the two readings of a 404 agree.
        let resource_type = answer.text("ResourceType");
        let sentence_word = answer
            .message()
            .split(' ')
            .next()
            .expect("a sentence has a first word")
            .to_string();
        assert_eq!(
            sentence_word, resource_type,
            "case {case:?} ({owner:?}): the sentence's word and ResourceType must be the \
             same word, got {sentence_word:?} and {resource_type:?}"
        );
        assert!(
            VOCABULARY.contains(&resource_type.as_str()),
            "case {case:?}: ResourceType must be a word this API speaks ({VOCABULARY:?}), got \
             {resource_type:?}"
        );
        // A word of this API, not a copy of the request's own bytes.
        assert!(
            !resource_type.contains("arn:"),
            "case {case:?}: ResourceType must not be built from the ARN, got {resource_type:?}"
        );

        // Which word it is follows from the call, and the service that OWNS the resource the
        // ARN names decides which of them it can be.
        let is_own_word = resource_type == KIND_CONNECTOR
            || resource_type == KIND_CHALLENGE
            || resource_type == MEMBER_CONNECTOR_ARN;
        match owner {
            Owner::ThisService => assert!(
                is_own_word,
                "case {case:?}: a resource of this service is named by its kind or by the member \
                 a create carried its reference in, got {resource_type:?}"
            ),
            Owner::PrivateCa => assert_eq!(
                resource_type, MEMBER_CERTIFICATE_AUTHORITY_ARN,
                "case {case:?}: a certificate authority is named by the member a create carries \
                 it in, got {resource_type:?}"
            ),
        }
    }
}

/// The word a call of this API names a resource it could not resolve by: the MEMBER a create
/// carried its reference in, and the resource's own KIND for a call addressed at it — derived
/// from the call and from the ARN rather than from a list, so a refusal naming some OTHER word
/// fails the row.
fn expected_word_of(call: Call, arn: &str) -> String {
    match call {
        Call::CreateConnector => MEMBER_CERTIFICATE_AUTHORITY_ARN.to_string(),
        Call::CreateChallenge => MEMBER_CONNECTOR_ARN.to_string(),
        _ => {
            let resource = arn
                .splitn(6, ':')
                .nth(5)
                .unwrap_or_else(|| panic!("an ARN has a resource part, got {arn:?}"));
            let segments: Vec<&str> = resource.split('/').collect();
            let kind = segments[segments.len().saturating_sub(2)];
            kind.split('-')
                .map(|word| {
                    let mut characters = word.chars();
                    match characters.next() {
                        Some(first) => first.to_ascii_uppercase().to_string() + characters.as_str(),
                        None => String::new(),
                    }
                })
                .collect()
        }
    }
}

/// The word a 404 reports follows the CALL and the ARN, for every row above — never the
/// operation's own name.
///
/// Asserted against the call and the ARN rather than against the row's own expectation, so a
/// refusal naming some OTHER word — the connector a create would have made, say, over an ARN
/// naming a certificate authority — fails here even where both words are this API's.
#[tokio::test]
async fn the_word_follows_the_call_and_the_identifier() {
    for row in rows() {
        let case = row.case;
        let (router, _engine) = emulator_with_private_ca();
        let answer = row.call.send(&router, row.region, &row.arn).await;
        let expected = expected_word_of(row.call, &row.arn);

        assert_eq!(
            (answer.status, answer.error_type.as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled 404 from {:?} for {:?}, got {} / {:?}",
            row.call,
            row.arn,
            answer.status,
            answer.body
        );
        assert_eq!(
            (answer.text("ResourceId"), answer.text("ResourceType")),
            (row.arn.clone(), expected.clone()),
            "case {case:?}: the refusal must identify the ARN it was handed and name \
             {expected:?}, got {:?}",
            answer.body
        );
    }
}

/// The words the service EXPORTS for those vocabularies are spelled as this API spells them, so
/// the builders and the responses cannot drift from it.
#[test]
fn the_service_speaks_the_words_the_model_spells() {
    for (what, exported, expected) in [
        (
            "the connector kind",
            scep::state::RESOURCE_TYPE_CONNECTOR,
            KIND_CONNECTOR,
        ),
        (
            "the challenge kind",
            scep::state::RESOURCE_TYPE_CHALLENGE,
            KIND_CHALLENGE,
        ),
        (
            "the member a create carries its connector reference in",
            scep::state::NOT_FOUND_CONNECTOR_ARN,
            MEMBER_CONNECTOR_ARN,
        ),
        (
            "the member a create carries its certificate authority reference in",
            scep::state::NOT_FOUND_CERTIFICATE_AUTHORITY_ARN,
            MEMBER_CERTIFICATE_AUTHORITY_ARN,
        ),
    ] {
        assert_eq!(
            exported, expected,
            "case {what:?}: the service must spell this word as the model does, got \
             {exported:?}"
        );
    }
}
