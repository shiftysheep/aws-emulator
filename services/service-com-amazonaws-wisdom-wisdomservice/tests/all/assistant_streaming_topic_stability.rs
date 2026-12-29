// SPDX-License-Identifier: CC0-1.0

//! The streaming-topic handle an assistant reports is a property of THAT assistant, not of
//! the calls that follow its create.
//!
//! The rule under test: `integrationConfiguration.topicIntegrationArn` is the ARN Amazon SNS
//! answered for the topic this service integrated WITH that assistant, so once a create has
//! reported it, that same ARN is what every later read of the assistant answers and that same
//! topic is what Amazon SNS still holds — whatever is done to the assistant (tags merged and
//! removed, a knowledge base associated and the association deleted, sessions opened) or to
//! the account around it (another assistant created and deleted, a topic of the account
//! created and deleted through Amazon SNS's own API) in between. The create models no member
//! for the value
//! (`smithy_query(query="operation",operation="CreateAssistant",model_path="services/service-com-amazonaws-wisdom-wisdomservice/smithy-model/com-amazonaws-wisdom-wisdomservice.json")`),
//! so what is asserted here is never a literal ARN: it is the IDENTITY between the value the
//! create reported, the value every read reports, and the topic the owning service holds.
//!
//! The sibling suites pin that identity at the instant of the create
//! (`crate::assistant_chat_streaming_topic`) and that the reported topic is one a client can
//! publish on and subscribe to (`crate::assistant_streaming_topic_handle`). This one pins that
//! the identity SURVIVES the calls a client makes next — the flow the assistant-association
//! paths put an assistant through — which is what makes the member a durable handle rather
//! than a value that happened to agree once.
//!
//! The test is a TABLE whose rows differ along what happens after the create; the harness
//! (this model and Amazon SNS on ONE engine) is the sibling suite's.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::assistant_chat_streaming_topic::{Account, Reply, ASSISTANT_TOPIC, REGION};
use crate::resource_tags::label;

/// Where a session reports the stream of the assistant it was opened under.
const SESSION_TOPIC: &str = "/session/integrationConfiguration/topicIntegrationArn";

/// The status a tagging mutation of this endpoint answers a success with (its response
/// structure declares no members) and the one a delete answers with.
const NO_CONTENT: u16 = 204;

/// The only `AssociationType` this model declares
/// (`smithy_query(query="shape",shape="AssociationType")`).
const TYPE_KNOWLEDGE_BASE: &str = "KNOWLEDGE_BASE";

/// The `KnowledgeBaseType` a knowledge base of this suite is created as
/// (`smithy_query(query="shape",shape="KnowledgeBaseType")`).
const TYPE_CUSTOM: &str = "CUSTOM";

/// What happens to the assistant, and to the account around it, after the create.
#[derive(Debug, Clone, Copy)]
enum After {
    /// The control: nothing at all, so the rows below are read against a case where the
    /// create's value is plainly the one reported.
    Nothing,
    /// Tags merged onto the assistant and then removed again.
    TaggedAndUntagged,
    /// A knowledge base associated with the assistant, and the association deleted — the flow
    /// the assistant-association paths put an assistant through.
    AssociatedAndDisassociated,
    /// Sessions opened under the assistant.
    SessionsOpened,
    /// Another assistant of the same account created and deleted, which provisions and
    /// releases a topic of its own.
    NeighbourCreatedAndDeleted,
    /// A topic of the account that belongs to no assistant, created and deleted through
    /// Amazon SNS's own API.
    UnrelatedTopicCreatedAndDeleted,
}

/// One row: a create input, the Region it is signed for, and what happens afterwards.
#[derive(Debug, Clone)]
struct Row {
    label: &'static str,
    region: &'static str,
    body: Value,
    after: After,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "nothing after the create",
            region: REGION,
            body: json!({ "name": "stable-control", "type": "AGENT" }),
            after: After::Nothing,
        },
        Row {
            label: "tags merged onto the assistant, then removed",
            region: REGION,
            body: json!({
                "name": "stable.tagged_1",
                "type": "AGENT",
                "description": "An assistant, with punctuation. -",
                "tags": { "team": "alpha" },
            }),
            after: After::TaggedAndUntagged,
        },
        Row {
            label: "a knowledge base associated, then the association deleted",
            region: "eu-west-3",
            body: json!({ "name": "s", "type": "AGENT" }),
            after: After::AssociatedAndDisassociated,
        },
        Row {
            label: "sessions opened under the assistant",
            region: REGION,
            body: json!({ "clientToken": "stable-sessions", "name": "stable-sessions", "type": "AGENT" }),
            after: After::SessionsOpened,
        },
        Row {
            label: "another assistant created and deleted",
            region: "ap-southeast-2",
            body: json!({
                "name": "n".repeat(255),
                "type": "AGENT",
                "serverSideEncryptionConfiguration": { "kmsKeyId": "alias/aws/wisdom" },
            }),
            after: After::NeighbourCreatedAndDeleted,
        },
        Row {
            label: "a topic no assistant owns created and deleted in Amazon SNS",
            region: REGION,
            body: json!({ "name": "stable-unrelated-topic", "type": "AGENT" }),
            after: After::UnrelatedTopicCreatedAndDeleted,
        },
    ]
}

/// The ARN of the topic `assistant_id` reports in the list of every assistant of `region`.
fn listed_topic(listed: &Reply, assistant_id: &str) -> Option<String> {
    listed
        .body
        .pointer("/assistantSummaries")?
        .as_array()?
        .iter()
        .find(|summary| {
            summary.pointer("/assistantId").and_then(Value::as_str) == Some(assistant_id)
        })?
        .pointer("/integrationConfiguration/topicIntegrationArn")?
        .as_str()
        .map(str::to_string)
}

/// Carry out one row's after-effect, asserting each call it is made of was served, so a row
/// that reports stability really did put the assistant and the account through something.
async fn apply(
    account: &Account,
    case: &str,
    region: &str,
    after: After,
    assistant_id: &str,
    assistant_arn: &str,
) {
    match after {
        After::Nothing => {}
        After::TaggedAndUntagged => {
            let tagged = account
                .send(
                    "POST",
                    &format!("/tags/{}", label(assistant_arn)),
                    region,
                    Some(json!({ "tags": { "owner": "beta", "cost-centre": "42" } })),
                )
                .await;
            assert_eq!(
                tagged.status, NO_CONTENT,
                "case {case:?}: expected HTTP {NO_CONTENT} tagging the assistant, got {} with {}",
                tagged.status, tagged.body
            );
            let untagged = account
                .send(
                    "DELETE",
                    &format!(
                        "/tags/{}?tagKeys=owner&tagKeys=cost-centre",
                        label(assistant_arn)
                    ),
                    region,
                    None,
                )
                .await;
            assert_eq!(
                untagged.status, NO_CONTENT,
                "case {case:?}: expected HTTP {NO_CONTENT} untagging the assistant, got {} with {}",
                untagged.status, untagged.body
            );
        }
        After::AssociatedAndDisassociated => {
            let knowledge_base = account
                .send(
                    "POST",
                    "/knowledgeBases",
                    region,
                    Some(json!({ "name": "stable-kb", "knowledgeBaseType": TYPE_CUSTOM })),
                )
                .await;
            assert_eq!(
                knowledge_base.status, 200,
                "case {case:?}: expected HTTP 200 creating the knowledge base, got {} with {}",
                knowledge_base.status, knowledge_base.body
            );
            let knowledge_base_id = knowledge_base
                .string("/knowledgeBase/knowledgeBaseId")
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: no knowledgeBaseId in {}",
                        knowledge_base.body
                    )
                });
            let associated = account
                .send(
                    "POST",
                    &format!("/assistants/{}/associations", label(assistant_id)),
                    region,
                    Some(json!({
                        "associationType": TYPE_KNOWLEDGE_BASE,
                        "association": { "knowledgeBaseId": knowledge_base_id },
                    })),
                )
                .await;
            assert_eq!(
                associated.status, 200,
                "case {case:?}: expected HTTP 200 associating {knowledge_base_id}, got {} with {}",
                associated.status, associated.body
            );
            let association_id = associated
                .string("/assistantAssociation/assistantAssociationId")
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: no assistantAssociationId in {}",
                        associated.body
                    )
                });
            let deleted = account
                .send(
                    "DELETE",
                    &format!(
                        "/assistants/{}/associations/{}",
                        label(assistant_id),
                        label(&association_id)
                    ),
                    region,
                    None,
                )
                .await;
            assert_eq!(
                deleted.status, NO_CONTENT,
                "case {case:?}: expected HTTP {NO_CONTENT} deleting association \
                 {association_id}, got {} with {}",
                deleted.status, deleted.body
            );
        }
        After::SessionsOpened => {
            for name in ["stable-first-session", "stable-second-session"] {
                let session = account
                    .create_session(region, assistant_id, json!({ "name": name }))
                    .await;
                assert_eq!(
                    session.status, 200,
                    "case {case:?}: expected HTTP 200 opening session {name}, got {} with {}",
                    session.status, session.body
                );
            }
        }
        After::NeighbourCreatedAndDeleted => {
            let neighbour = account
                .create_assistant(
                    region,
                    json!({ "name": "stable-neighbour", "type": "AGENT" }),
                )
                .await;
            assert_eq!(
                neighbour.status, 200,
                "case {case:?}: expected HTTP 200 creating the neighbour, got {} with {}",
                neighbour.status, neighbour.body
            );
            let neighbour_id = neighbour
                .string("/assistant/assistantId")
                .unwrap_or_else(|| panic!("case {case:?}: no assistantId in {}", neighbour.body));
            let neighbour_topic = neighbour.string(ASSISTANT_TOPIC).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: no topicIntegrationArn in {}",
                    neighbour.body
                )
            });
            let deleted = account.delete_assistant(region, &neighbour_id).await;
            assert_eq!(
                deleted.status, NO_CONTENT,
                "case {case:?}: expected HTTP {NO_CONTENT} deleting the neighbour, got {} with {}",
                deleted.status, deleted.body
            );
            let resolved = account.resolved_topic(region, &neighbour_topic).await;
            assert_eq!(
                resolved, None,
                "case {case:?}: the deleted neighbour's topic {neighbour_topic:?} must go with \
                 it, got {resolved:?}"
            );
        }
        After::UnrelatedTopicCreatedAndDeleted => {
            let created = account
                .sns(region)
                .create_topic()
                .name("stable-topic-no-assistant-owns")
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: Amazon SNS must create the unrelated topic: {error:?}")
                })
                .topic_arn
                .unwrap_or_else(|| panic!("case {case:?}: the created topic reports no ARN"));
            account
                .sns(region)
                .delete_topic()
                .topic_arn(&created)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!(
                        "case {case:?}: Amazon SNS must delete the unrelated topic {created}: \
                         {error:?}"
                    )
                });
        }
    }
}

/// For every row: the ARN the create reported is still the ARN every read of that assistant
/// reports and still the one topic Amazon SNS holds for the account, after the row's calls.
#[tokio::test]
async fn the_reported_streaming_topic_survives_what_follows_the_create() {
    for row in rows() {
        // One emulator per row, so the topic listing below names exactly this row's topics.
        let account = Account::new();
        let case = row.label;
        let created = account.create_assistant(row.region, row.body.clone()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            created.status, created.body
        );
        let assistant_id = created
            .string("/assistant/assistantId")
            .unwrap_or_else(|| panic!("case {case:?}: no assistantId in {}", created.body));
        let assistant_arn = created
            .string("/assistant/assistantArn")
            .unwrap_or_else(|| panic!("case {case:?}: no assistantArn in {}", created.body));
        let reported = created
            .string(ASSISTANT_TOPIC)
            .unwrap_or_else(|| panic!("case {case:?}: no topicIntegrationArn in {}", created.body));

        apply(
            &account,
            case,
            row.region,
            row.after,
            &assistant_id,
            &assistant_arn,
        )
        .await;

        // Every read of the assistant still answers the create's own value: the handle is the
        // assistant's, so nothing that happened since could re-point it.
        let read = account.get_assistant(row.region, &assistant_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetAssistant, got {} with {}",
            read.status, read.body
        );
        let got = read.string(ASSISTANT_TOPIC);
        assert_eq!(
            got.as_ref(),
            Some(&reported),
            "case {case:?}/GetAssistant: expected the create's topic {reported:?}, got {got:?}"
        );
        let listed = account.list_assistants(row.region).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from ListAssistants, got {} with {}",
            listed.status, listed.body
        );
        let got = listed_topic(&listed, &assistant_id);
        assert_eq!(
            got.as_ref(),
            Some(&reported),
            "case {case:?}/ListAssistants: expected the create's topic {reported:?} for \
             assistant {assistant_id}, got {got:?} in {}",
            listed.body
        );
        // ... and so does a session opened now, which is where a client reads the stream of a
        // live contact.
        let session = account
            .create_session(row.region, &assistant_id, json!({ "name": "stable-after" }))
            .await;
        assert_eq!(
            session.status, 200,
            "case {case:?}: expected HTTP 200 from CreateSession, got {} with {}",
            session.status, session.body
        );
        let got = session.string(SESSION_TOPIC);
        assert_eq!(
            got.as_ref(),
            Some(&reported),
            "case {case:?}/CreateSession: expected the assistant's topic {reported:?}, got {got:?}"
        );

        // And the topic itself is still there, in the service that owns topics, with nothing
        // beside it: the row's calls provisioned and released only what they owned.
        let resolved = account.resolved_topic(row.region, &reported).await;
        assert_eq!(
            resolved.as_ref(),
            Some(&reported),
            "case {case:?}: expected Amazon SNS to still hold the reported topic {reported:?}, \
             got {resolved:?}"
        );
        let held = account.topics(row.region).await;
        assert_eq!(
            held,
            BTreeSet::from([reported.clone()]),
            "case {case:?}: expected Amazon SNS to hold exactly the assistant's topic \
             {reported:?}, got {held:?}"
        );
    }
}
