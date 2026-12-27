// SPDX-License-Identifier: CC0-1.0

//! The ENTITIES a security profile is associated with: `AssociateSecurityProfiles`,
//! `DisassociateSecurityProfiles` and what a delete of an associated profile reports, driven
//! over HTTP through the same `MultiServiceRouter` the emulator serves with.
//!
//! RULE: a security profile is associated with one ENTITY of its instance — a USER of that
//! instance or an AI AGENT of another service, the two kinds the modelled `EntityType` declares
//! — and the association is kept where the kind keeps it, so a user's profiles read back
//! through `DescribeUser` while an AI agent's are the entities a delete of the profile reports
//! it as in use by; a disassociation takes it back, which is what makes the profile deletable
//! again. A request whose `EntityArn` names a resource of another kind than its `EntityType` is
//! refused before anything is resolved, and so is one naming an instance or a profile the store
//! does not hold.
//!
//! Each rule is asserted over a TABLE of inputs rather than over one call. The rows differ
//! along what the rule generalises over: the KIND of entity, how many profiles one call
//! associates, whether the same association is written twice, which of several profiles is
//! taken back, and each way the two entity members can fail to describe one entity.

use serde_json::{json, Value};
use service_com_amazonaws_connect_amazonconnectservice::state as connect_state;

use super::harness::{connect_managed, Answer, Connect, ABSENT_ID, RESOURCE_NOT_FOUND};

/// The two members of `com.amazonaws.connect#EntityType`
/// (`smithy_query(query="shape",shape="EntityType")` -> USER, AI_AGENT).
const ENTITY_TYPE_USER: &str = "USER";
/// See [`ENTITY_TYPE_USER`].
const ENTITY_TYPE_AI_AGENT: &str = "AI_AGENT";

/// An AI agent of another service, by the ARN an association carries: `EntityArn` targets a
/// string of `@length` min 1 (`smithy_query(query="shape",shape="EntityArn")`) and the model
/// constrains it no further, so the suite uses an ARN of the service that owns an AI agent.
const AI_AGENT_ARN: &str =
    "arn:aws:wisdom:us-east-1:000000000000:ai-agent/11111111-2222-3333-4444-555555555555/EXAMPLE";

/// A second AI agent, so a row can associate one profile with two entities.
const OTHER_AI_AGENT_ARN: &str =
    "arn:aws:wisdom:us-east-1:000000000000:ai-agent/99999999-8888-7777-6666-555555555555/EXAMPLE";

/// The sentence this service states for an `EntityArn` naming a resource of another kind than
/// the `EntityType` beside it, written out here rather than read off the implementation so the
/// suite pins the text itself.
const INVALID_ENTITY_TYPE: &str = "Invalid entityType provided";

/// The sentence the security-profile plane states for a `SecurityProfileId` the addressed
/// instance does not hold.
fn security_profile_not_found(security_profile_id: &str, instance_id: &str) -> String {
    format!("Security Profile '{security_profile_id}' was not found in instance '{instance_id}'.")
}

/// The sentence a delete of a profile entities are still associated with states.
fn security_profile_in_use(
    security_profile_id: &str,
    instance_id: &str,
    entity_arns: &[String],
) -> String {
    format!(
        "Security Profile '{security_profile_id}' in instance '{instance_id}' is in use and \
         cannot be deleted. Associated entity IDs: [{}]",
        entity_arns.join(", ")
    )
}

/// The `Message` of a refusal, or the whole body when it carries none.
fn message_of(answer: &Answer) -> String {
    answer.body["message"]
        .as_str()
        .or_else(|| answer.body["Message"].as_str())
        .map_or_else(|| answer.body.to_string(), str::to_string)
}

/// The calls this suite drives, on the shared fixture.
impl Connect {
    /// `AssociateSecurityProfiles`: `POST /associate-security-profiles/{InstanceId}`.
    async fn associate_security_profiles(
        &self,
        instance_id: &str,
        entity_type: &str,
        entity_arn: &str,
        security_profile_ids: &[String],
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/associate-security-profiles/{instance_id}"),
            Some(json!({
                "EntityType": entity_type,
                "EntityArn": entity_arn,
                "SecurityProfiles": security_profile_ids
                    .iter()
                    .map(|id| json!({ "Id": id }))
                    .collect::<Vec<Value>>(),
            })),
        )
        .await
    }

    /// `DisassociateSecurityProfiles`: `POST /disassociate-security-profiles/{InstanceId}`.
    async fn disassociate_security_profiles(
        &self,
        instance_id: &str,
        entity_type: &str,
        entity_arn: &str,
        security_profile_ids: &[String],
    ) -> Answer {
        self.send_answer(
            "POST",
            &format!("/disassociate-security-profiles/{instance_id}"),
            Some(json!({
                "EntityType": entity_type,
                "EntityArn": entity_arn,
                "SecurityProfiles": security_profile_ids
                    .iter()
                    .map(|id| json!({ "Id": id }))
                    .collect::<Vec<Value>>(),
            })),
        )
        .await
    }

    /// `CreateSecurityProfile`, handing back the identifier it minted.
    async fn associable_security_profile_id(&self, instance_id: &str, name: &str) -> String {
        let created = self
            .send_answer(
                "PUT",
                &format!("/security-profiles/{instance_id}"),
                Some(json!({ "SecurityProfileName": name })),
            )
            .await;
        assert_eq!(
            created.status,
            200,
            "CreateSecurityProfile {name}: got {} {}",
            created.status,
            message_of(&created)
        );
        created.body["SecurityProfileId"]
            .as_str()
            .unwrap_or_else(|| panic!("a SecurityProfileId, got {}", created.body))
            .to_string()
    }

    /// `DeleteSecurityProfile`: `DELETE /security-profiles/{InstanceId}/{SecurityProfileId}`.
    async fn delete_associated_profile(&self, instance_id: &str, profile_id: &str) -> Answer {
        self.send_answer(
            "DELETE",
            &format!("/security-profiles/{instance_id}/{profile_id}"),
            None,
        )
        .await
    }

    /// `DescribeUser`: the read that reports which security profiles a user is granted.
    async fn user_security_profile_ids(&self, instance_id: &str, user_id: &str) -> Vec<String> {
        let read = self
            .send_answer("GET", &format!("/users/{instance_id}/{user_id}"), None)
            .await;
        assert_eq!(
            read.status,
            200,
            "DescribeUser: got {} {}",
            read.status,
            message_of(&read)
        );
        read.body["User"]["SecurityProfileIds"]
            .as_array()
            .unwrap_or_else(|| panic!("a SecurityProfileIds list, got {}", read.body))
            .iter()
            .filter_map(|id| id.as_str().map(str::to_string))
            .collect()
    }

    /// An instance holding one user and `profiles` security profiles: `(InstanceId,
    /// InstanceArn, UserId, UserArn, the profile identifiers)`.
    async fn association_fixture(
        &self,
        alias: &str,
        profiles: usize,
    ) -> (String, String, String, String, Vec<String>) {
        let (instance_id, instance_arn) = self.create_instance(connect_managed(alias)).await;
        let mut profile_ids = Vec::new();
        for index in 0..profiles {
            profile_ids.push(
                self.associable_security_profile_id(&instance_id, &format!("Profile{index}"))
                    .await,
            );
        }
        let (outbound_queue_id, _) = self.born_queue(&instance_id).await;
        let routing_profile = self
            .send_answer(
                "PUT",
                &format!("/routing-profiles/{instance_id}"),
                Some(json!({
                    "Name": "Agents",
                    "Description": "The profile the created user takes contacts under",
                    "DefaultOutboundQueueId": outbound_queue_id,
                    "MediaConcurrencies": [{ "Channel": "VOICE", "Concurrency": 1 }],
                })),
            )
            .await;
        let routing_profile_id = routing_profile.body["RoutingProfileId"]
            .as_str()
            .unwrap_or_else(|| panic!("a RoutingProfileId, got {}", routing_profile.body))
            .to_string();
        // The user is created holding the FIRST profile alone, so what an association adds is
        // visible against what the create granted.
        let user = self
            .send_answer(
                "PUT",
                &format!("/users/{instance_id}"),
                Some(json!({
                    "Username": "pat.agent",
                    "Password": "Passw0rdExample",
                    "RoutingProfileId": routing_profile_id,
                    "SecurityProfileIds": [profile_ids[0]],
                })),
            )
            .await;
        assert_eq!(
            user.status,
            200,
            "CreateUser: got {} {}",
            user.status,
            message_of(&user)
        );
        let user_id = user.body["UserId"]
            .as_str()
            .unwrap_or_else(|| panic!("a UserId, got {}", user.body))
            .to_string();
        let user_arn = user.body["UserArn"]
            .as_str()
            .unwrap_or_else(|| panic!("a UserArn, got {}", user.body))
            .to_string();
        (instance_id, instance_arn, user_id, user_arn, profile_ids)
    }
}

/// RULE: associating profiles with a USER entity grants them to that user, which its own read
/// reports; the association is a set, so writing it twice grants nothing more; and a
/// disassociation takes back exactly the profiles it names.
///
/// The rows differ along how many profiles one call associates and whether the call repeats one
/// the user already holds.
#[tokio::test]
async fn associating_profiles_with_a_user_grants_them_to_that_user() {
    let connect = Connect::new();
    let (instance_id, _arn, user_id, user_arn, profiles) =
        connect.association_fixture("entity-associations-user", 4).await;

    // The create granted the first profile alone.
    let granted = connect.user_security_profile_ids(&instance_id, &user_id).await;
    assert_eq!(
        granted,
        vec![profiles[0].clone()],
        "the created user holds the profile its create named, got {granted:?}"
    );

    // (case, the profiles this call associates, what the user holds afterwards)
    let rows: Vec<(&str, Vec<String>, Vec<String>)> = vec![
        (
            "one profile beside the one the create granted",
            vec![profiles[1].clone()],
            vec![profiles[0].clone(), profiles[1].clone()],
        ),
        (
            "the same profile again",
            vec![profiles[1].clone()],
            vec![profiles[0].clone(), profiles[1].clone()],
        ),
        (
            "two profiles at once",
            vec![profiles[2].clone(), profiles[3].clone()],
            profiles.clone(),
        ),
        (
            "a profile the user already holds among new ones",
            vec![profiles[0].clone(), profiles[3].clone()],
            profiles.clone(),
        ),
    ];
    for (case, associated, expected) in rows {
        let answer = connect
            .associate_security_profiles(&instance_id, ENTITY_TYPE_USER, &user_arn, &associated)
            .await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected HTTP 200, got {} {}",
            answer.status,
            message_of(&answer)
        );
        let held = connect.user_security_profile_ids(&instance_id, &user_id).await;
        assert_eq!(
            held, expected,
            "case {case:?}: expected the user to hold {expected:?}, got {held:?}"
        );
    }

    // A disassociation takes back exactly the profiles it names.
    let taken_back = connect
        .disassociate_security_profiles(
            &instance_id,
            ENTITY_TYPE_USER,
            &user_arn,
            &[profiles[1].clone(), profiles[3].clone()],
        )
        .await;
    assert_eq!(
        taken_back.status,
        200,
        "expected the disassociation to be served, got {} {}",
        taken_back.status,
        message_of(&taken_back)
    );
    let held = connect.user_security_profile_ids(&instance_id, &user_id).await;
    assert_eq!(
        held,
        vec![profiles[0].clone(), profiles[2].clone()],
        "expected the profiles it did not name to stay granted, got {held:?}"
    );
    // Taking back a profile the user does not hold is nothing to take back.
    let again = connect
        .disassociate_security_profiles(
            &instance_id,
            ENTITY_TYPE_USER,
            &user_arn,
            &[profiles[1].clone()],
        )
        .await;
    assert_eq!(
        again.status,
        200,
        "expected the repeated disassociation to be served, got {} {}",
        again.status,
        message_of(&again)
    );
    let held = connect.user_security_profile_ids(&instance_id, &user_id).await;
    assert_eq!(
        held,
        vec![profiles[0].clone(), profiles[2].clone()],
        "expected the repeat to change nothing, got {held:?}"
    );
}

/// RULE: a profile an entity is associated with cannot be deleted — the refusal names the
/// profile, its instance and the ARNs of the entities holding it — and a disassociation of the
/// last entity holding it is what makes the delete serveable.
///
/// The rows differ along the KIND of entity holding the profile and how many entities hold it.
#[tokio::test]
async fn a_profile_an_entity_holds_is_deletable_only_after_the_association_is_taken_back() {
    let connect = Connect::new();
    let (instance_id, _arn, _user_id, user_arn, profiles) = connect
        .association_fixture("entity-associations-deletes", 3)
        .await;

    // (case, the entity kind, its ARN, the profile it is associated with)
    let rows: Vec<(&str, &str, String, String)> = vec![
        (
            "an AI agent of another service",
            ENTITY_TYPE_AI_AGENT,
            AI_AGENT_ARN.to_string(),
            profiles[1].clone(),
        ),
        (
            "a user of the instance",
            ENTITY_TYPE_USER,
            user_arn.clone(),
            profiles[2].clone(),
        ),
    ];
    for (case, entity_type, entity_arn, profile) in rows {
        let associated = connect
            .associate_security_profiles(
                &instance_id,
                entity_type,
                &entity_arn,
                std::slice::from_ref(&profile),
            )
            .await;
        assert_eq!(
            associated.status,
            200,
            "case {case:?}: expected the association to be served, got {} {}",
            associated.status,
            message_of(&associated)
        );

        let refused = connect.delete_associated_profile(&instance_id, &profile).await;
        assert_eq!(
            refused.status,
            409,
            "case {case:?}: expected HTTP 409, got {} {}",
            refused.status,
            message_of(&refused)
        );
        assert_eq!(
            refused.error_code, "ResourceInUseException",
            "case {case:?}: expected a ResourceInUseException, got {:?}",
            refused.error_code
        );
        assert_eq!(
            message_of(&refused),
            security_profile_in_use(&profile, &instance_id, std::slice::from_ref(&entity_arn)),
            "case {case:?}: expected the in-use sentence naming the entity, got {}",
            refused.body
        );

        let taken_back = connect
            .disassociate_security_profiles(
                &instance_id,
                entity_type,
                &entity_arn,
                std::slice::from_ref(&profile),
            )
            .await;
        assert_eq!(
            taken_back.status,
            200,
            "case {case:?}: expected the disassociation to be served, got {} {}",
            taken_back.status,
            message_of(&taken_back)
        );
        let deleted = connect.delete_associated_profile(&instance_id, &profile).await;
        assert_eq!(
            deleted.status,
            200,
            "case {case:?}: expected the delete to be served once nothing holds it, got {} {}",
            deleted.status,
            message_of(&deleted)
        );
    }

    // Several entities holding one profile are all reported, and the delete stays refused until
    // the LAST of them is disassociated.
    let shared = profiles[0].clone();
    for entity in [AI_AGENT_ARN, OTHER_AI_AGENT_ARN] {
        let associated = connect
            .associate_security_profiles(
                &instance_id,
                ENTITY_TYPE_AI_AGENT,
                entity,
                std::slice::from_ref(&shared),
            )
            .await;
        assert_eq!(
            associated.status,
            200,
            "the association of {entity} is served, got {} {}",
            associated.status,
            message_of(&associated)
        );
    }
    let refused = connect.delete_associated_profile(&instance_id, &shared).await;
    // The user the fixture created holds this profile too, so every entity holding it is
    // reported: the user by its own ARN, then the AI agents by theirs.
    let mut entities = vec![user_arn.clone()];
    let mut agents = vec![AI_AGENT_ARN.to_string(), OTHER_AI_AGENT_ARN.to_string()];
    agents.sort();
    entities.extend(agents);
    assert_eq!(
        message_of(&refused),
        security_profile_in_use(&shared, &instance_id, &entities),
        "expected every entity holding the profile to be reported, got {}",
        refused.body
    );
    for entity in [AI_AGENT_ARN, OTHER_AI_AGENT_ARN] {
        connect
            .disassociate_security_profiles(
                &instance_id,
                ENTITY_TYPE_AI_AGENT,
                entity,
                std::slice::from_ref(&shared),
            )
            .await;
    }
    let still_refused = connect.delete_associated_profile(&instance_id, &shared).await;
    assert_eq!(
        message_of(&still_refused),
        security_profile_in_use(&shared, &instance_id, std::slice::from_ref(&user_arn)),
        "the user still holds it, so the delete is still refused for that entity, got {}",
        still_refused.body
    );
    connect
        .disassociate_security_profiles(
            &instance_id,
            ENTITY_TYPE_USER,
            &user_arn,
            std::slice::from_ref(&shared),
        )
        .await;
    let deleted = connect.delete_associated_profile(&instance_id, &shared).await;
    assert_eq!(
        deleted.status,
        200,
        "expected the delete to be served once nothing holds it, got {} {}",
        deleted.status,
        message_of(&deleted)
    );
}

/// One row of the refusal table: the case, the entity kind and its ARN, the instance the
/// request addresses, the profiles it names, and the status, error code and sentence it is
/// refused with.
type RefusalRow = (
    &'static str,
    &'static str,
    String,
    String,
    Vec<String>,
    u16,
    &'static str,
    String,
);

/// RULE: a request whose two entity members do not describe ONE entity is refused before
/// anything is resolved, and one naming an instance or a profile the store does not hold is
/// refused as the missing resource it is — in each case writing no association at all.
///
/// The rows differ along which part of the request cannot be acted on, and run against both the
/// association and the disassociation, which hold a request to the same rules.
#[tokio::test]
async fn a_request_that_breaks_a_rule_associates_nothing() {
    let connect = Connect::new();
    let (instance_id, _arn, user_id, user_arn, profiles) = connect
        .association_fixture("entity-associations-refusals", 2)
        .await;
    let profile = profiles[1].clone();

    // (case, the entity kind, its ARN, the instance addressed, the profiles named, status,
    //  error code, sentence)
    let rows: Vec<RefusalRow> = vec![
        (
            "a user entity whose ARN names an AI agent",
            ENTITY_TYPE_USER,
            AI_AGENT_ARN.to_string(),
            instance_id.clone(),
            vec![profile.clone()],
            400,
            "InvalidParameterException",
            INVALID_ENTITY_TYPE.to_string(),
        ),
        (
            "an AI-agent entity whose ARN names a user of the instance",
            ENTITY_TYPE_AI_AGENT,
            user_arn.clone(),
            instance_id.clone(),
            vec![profile.clone()],
            400,
            "InvalidParameterException",
            INVALID_ENTITY_TYPE.to_string(),
        ),
        (
            "an entity ARN that is no ARN at all",
            ENTITY_TYPE_AI_AGENT,
            "pats-agent".to_string(),
            instance_id.clone(),
            vec![profile.clone()],
            400,
            "InvalidParameterException",
            INVALID_ENTITY_TYPE.to_string(),
        ),
        (
            "an instance the account does not hold",
            ENTITY_TYPE_AI_AGENT,
            AI_AGENT_ARN.to_string(),
            ABSENT_ID.to_string(),
            vec![profile.clone()],
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
        (
            "a profile the instance holds nothing for",
            ENTITY_TYPE_AI_AGENT,
            AI_AGENT_ARN.to_string(),
            instance_id.clone(),
            vec![ABSENT_ID.to_string()],
            404,
            "ResourceNotFoundException",
            security_profile_not_found(ABSENT_ID, &instance_id),
        ),
        (
            "a profile the instance holds nothing for beside one it does",
            ENTITY_TYPE_AI_AGENT,
            AI_AGENT_ARN.to_string(),
            instance_id.clone(),
            vec![profile.clone(), ABSENT_ID.to_string()],
            404,
            "ResourceNotFoundException",
            security_profile_not_found(ABSENT_ID, &instance_id),
        ),
        (
            "a user entity the instance does not hold",
            ENTITY_TYPE_USER,
            format!("{}/agent/{ABSENT_ID}", user_arn.rsplit_once("/agent/").expect("a user ARN").0),
            instance_id.clone(),
            vec![profile.clone()],
            404,
            "ResourceNotFoundException",
            RESOURCE_NOT_FOUND.to_string(),
        ),
    ];

    for (case, entity_type, entity_arn, instance, named, status, error_code, sentence) in rows {
        for (call, answer) in [
            (
                "the association",
                connect
                    .associate_security_profiles(&instance, entity_type, &entity_arn, &named)
                    .await,
            ),
            (
                "the disassociation",
                connect
                    .disassociate_security_profiles(&instance, entity_type, &entity_arn, &named)
                    .await,
            ),
        ] {
            assert_eq!(
                answer.status,
                status,
                "case {case:?} ({call}): expected HTTP {status}, got {} {}",
                answer.status,
                message_of(&answer)
            );
            assert_eq!(
                answer.error_code, error_code,
                "case {case:?} ({call}): expected {error_code}, got {:?}",
                answer.error_code
            );
            assert_eq!(
                message_of(&answer),
                sentence,
                "case {case:?} ({call}): expected {sentence:?}, got {}",
                answer.body
            );
        }
        // Nothing a refused call named was associated or taken back: the user still holds
        // exactly the profile its create granted, and the profile the rows name is deletable
        // only because nothing holds it.
        let held = connect.user_security_profile_ids(&instance_id, &user_id).await;
        assert_eq!(
            held,
            vec![profiles[0].clone()],
            "case {case:?}: a refused call changes no association, got {held:?}"
        );
    }

    let deletable = connect.delete_associated_profile(&instance_id, &profile).await;
    assert_eq!(
        deletable.status,
        200,
        "nothing was associated with it, so the delete is served, got {} {}",
        deletable.status,
        message_of(&deletable)
    );
}

/// RULE: the entities one instance keeps associations for are bounded — an `EntityArn` is a value
/// the caller chooses, so a request that would take the instance past that bound is refused in
/// this service's one sentence for an exceeded limit, while an entity the instance already holds
/// an association for is associated with another profile whatever the bound is.
#[tokio::test]
async fn an_association_past_the_entities_an_instance_keeps_is_refused() {
    let connect = Connect::new();
    let (instance_id, _arn, _user_id, _user_arn, profiles) = connect
        .association_fixture("entity-associations-bound", 2)
        .await;
    let held = profiles[1].clone();
    let associated = connect
        .associate_security_profiles(
            &instance_id,
            ENTITY_TYPE_AI_AGENT,
            AI_AGENT_ARN,
            std::slice::from_ref(&held),
        )
        .await;
    assert_eq!(
        associated.status,
        200,
        "the first association is served, got {} {}",
        associated.status,
        message_of(&associated)
    );

    // Fill the instance to the entities it keeps associations for, through the same shared
    // engine the handlers write, so the request below is the one that is past the bound.
    let bound = connect_state::AI_AGENT_ASSOCIATIONS_PER_INSTANCE_QUOTA;
    {
        let state = connect_state::service_state(connect.engine())
            .expect("the shared in-memory engine carries this service's store");
        let mut store = state.lock();
        let instance = store
            .instances
            .get_mut(&instance_id)
            .expect("the created instance");
        for index in 0..bound {
            instance
                .ai_agent_security_profiles
                .entry(format!("{AI_AGENT_ARN}/filler{index}"))
                .or_default()
                .insert(held.clone());
        }
        assert!(
            instance.ai_agent_security_profiles.len() >= bound,
            "the fixture fills the instance to the bound"
        );
    }

    // Another entity is one too many; the entity already holding an association is not.
    let past = connect
        .associate_security_profiles(
            &instance_id,
            ENTITY_TYPE_AI_AGENT,
            OTHER_AI_AGENT_ARN,
            std::slice::from_ref(&held),
        )
        .await;
    assert_eq!(
        past.status,
        400,
        "expected HTTP 400 past the bound, got {} {}",
        past.status,
        message_of(&past)
    );
    assert_eq!(
        past.error_code, "InvalidRequestException",
        "expected an InvalidRequestException, got {:?}",
        past.error_code
    );
    assert_eq!(
        message_of(&past),
        "The API has throttled due to throttling limit exceeded",
        "expected this service's one limit sentence, got {}",
        past.body
    );
    let again = connect
        .associate_security_profiles(
            &instance_id,
            ENTITY_TYPE_AI_AGENT,
            AI_AGENT_ARN,
            &[profiles[0].clone()],
        )
        .await;
    assert_eq!(
        again.status,
        200,
        "an entity already holding an association is not past the bound, got {} {}",
        again.status,
        message_of(&again)
    );
    // And a USER entity is bounded with the users, not here.
    let (other_instance, _other_arn, other_user, other_user_arn, other_profiles) = connect
        .association_fixture("entity-associations-bound-user", 2)
        .await;
    let user_association = connect
        .associate_security_profiles(
            &other_instance,
            ENTITY_TYPE_USER,
            &other_user_arn,
            &[other_profiles[1].clone()],
        )
        .await;
    assert_eq!(
        user_association.status,
        200,
        "a user association is served, got {} {}",
        user_association.status,
        message_of(&user_association)
    );
    let granted = connect
        .user_security_profile_ids(&other_instance, &other_user)
        .await;
    assert_eq!(
        granted, other_profiles,
        "expected the user to hold both profiles, got {granted:?}"
    );
}
