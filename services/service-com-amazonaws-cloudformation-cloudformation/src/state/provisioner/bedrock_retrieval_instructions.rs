// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of Amazon Bedrock Agent's build-time control plane: the
//! RETRIEVAL INSTRUCTION an `AWS::Bedrock::RetrievalInstruction` declares. One file of
//! [`super`]'s per-type arms, dispatched to by its `Provisioner`, beside the knowledge-base,
//! prompt and flow arms of the same owning service ([`super::bedrock_knowledge_bases`],
//! [`super::bedrock_prompts`], [`super::bedrock_flows`]).
//!
//! ## Why the retrieval instruction is really created
//!
//! A retrieval instruction is what the agentic retrieval plane resolves by
//! `retrievalInstructionId` to decide how a question is decomposed, who the assistant is and
//! how an answer is formatted, and the build-time plane's own `GetRetrievalInstruction`,
//! `UpdateRetrievalInstruction`, `CreateRetrievalInstructionVersion` and
//! `DeleteRetrievalInstruction` each address one by that same id. A template publishes it
//! through an output, an SSM parameter or another resource's property, and the first thing a
//! client does with the deployed stack is call that service with it. A stack that reported the
//! instruction created while nothing created it publishes a handle that resolves to nothing,
//! so that first call fails. Creating the instruction where it belongs is what makes the id the
//! stack publishes one the owning service answers for.
//!
//! ## The identifier is the service's
//!
//! `CreateRetrievalInstruction` takes the instruction's NAME and answers the
//! `retrievalInstructionId` it minted — modelled `^[a-z0-9]{10}$`, exactly ten lower-case
//! alphanumeric characters — together with the `retrieval-instruction/<id>` ARN built around
//! it. No name CloudFormation decides, generated or declared, can satisfy either form, so the
//! identity in force is the one that service assigned: the ARN IS this resource's physical id —
//! the type's primary identifier, which its `Ref` returns
//! ([`crate::state::template::identity_is_service_assigned`] names the type) — and the stand-in
//! the naming rules computed is only what a reference was resolved against until the create
//! answered. Every call these arms make is addressed by the ID INSIDE that ARN
//! ([`bedrock_retrieval_instruction_id_in`]), which is the one label this service's operations
//! bind. The NAME the instruction is created under is still CloudFormation's — the `Name` the
//! declaration states, or the generated `<stack>-<logical id>-<suffix>` name.
//!
//! ## What the declaration is
//!
//! Every property of the type is the member of the same name with a lower-cased initial all the
//! way down (`Description` is `description`, `Instruction.RetrievalGuidance` is
//! `instruction.retrievalGuidance`), so the declared document IS the request once its member
//! names are re-cased ([`lower_camel_members`]) — the same relation the knowledge-base and
//! prompt arms beside this one rely on. The declared `Tags` are a MAP for this type, which is
//! the shape `CreateRetrievalInstruction`'s own `tags` member takes, so they travel beside the
//! ones CloudFormation gives the resource ([`tags_of`]).
//!
//! `UpdateRetrievalInstruction` takes the instruction's id together with its new content and
//! description and NOTHING else, so the two members no update carries are the type's
//! create-only ones: the customer managed key, catalogued as such
//! ([`crate::state::template::replacement_properties`]), and the NAME, which the name
//! convention already reports create-only — a declaration that renames one asks for a
//! different instruction, which CloudFormation replaces. The declared `Tags` are no part of
//! that update either, and they are not a change this deployment cannot make: they are that
//! service's own `TagResource`/`UntagResource`, which is where a changed map is reconciled
//! ([`retag_bedrock_retrieval_instruction`]).
//!
//! No `clientToken` is sent. That member is an `@idempotencyToken`, so a token derived from the
//! resource would make the create of a REPLACEMENT instruction replay the one the stack already
//! had instead of minting a new one.

use super::*;

use crate::state::template::{
    bedrock_retrieval_instruction_id_in, BEDROCK_RETRIEVAL_INSTRUCTION_ARN_ATTRIBUTE,
};

/// The retrieval-instruction COLLECTION `CreateRetrievalInstruction` is bound to
/// (`POST /retrievalinstructions/`, trailing slash included, as that operation's own `@http`
/// binding spells it); one instruction is addressed under it by its `retrievalInstructionId`
/// (`GET`/`PUT`/`DELETE /retrievalinstructions/{retrievalInstructionId}`).
const RETRIEVAL_INSTRUCTIONS_URI: &str = "/retrievalinstructions/";

/// The operations these arms call, as Amazon Bedrock Agent's own model names them. The name
/// travels with each call ([`call_rest_json_named`]) because the SDK of a refused one NAMES the
/// service it was made against, and that plane shares its signing name with the rest of the
/// Bedrock family ([`crate::state::provisioning::sdk_diagnostics`]).
const CREATE_RETRIEVAL_INSTRUCTION: &str = "CreateRetrievalInstruction";
const GET_RETRIEVAL_INSTRUCTION: &str = "GetRetrievalInstruction";
const UPDATE_RETRIEVAL_INSTRUCTION: &str = "UpdateRetrievalInstruction";
const DELETE_RETRIEVAL_INSTRUCTION: &str = "DeleteRetrievalInstruction";
const LIST_TAGS_FOR_RESOURCE: &str = "ListTagsForResource";
const TAG_RESOURCE: &str = "TagResource";
const UNTAG_RESOURCE: &str = "UntagResource";

/// The collection the tagging calls of that plane address a resource under
/// (`/tags/{resourceArn}`), and the `@httpQuery` member `UntagResource` takes the keys it is to
/// drop in.
const TAGS_URI: &str = "/tags/";
const TAG_KEYS_QUERY: &str = "tagKeys";

/// The member `CreateRetrievalInstruction` takes the instruction's name in, which is the one
/// member CloudFormation decides.
const NAME_MEMBER: &str = "name";

/// The member the declared `Tags` map reaches `CreateRetrievalInstruction` as — its own `tags`,
/// which `UpdateRetrievalInstruction` does not take.
const TAGS_MEMBER: &str = "tags";

/// The two members `UpdateRetrievalInstruction` takes beside the instruction's id: the content
/// it puts under review and the description applied with it. Every other declared property is
/// create-only, so no update carries it.
const UPDATABLE_MEMBERS: &[&str] = &["instruction", "description"];

/// The `RetrievalInstructionStatus` an instruction can be RESOLVED in: "You can resolve only an
/// ACTIVE retrieval instruction at retrieval time."
const RETRIEVAL_INSTRUCTION_ACTIVE: &str = "ACTIVE";

/// The `RetrievalInstructionLastTransitionStatus` values a create or an update is still
/// RUNNING in — the state the model documents as "the operation is still running".
const RETRIEVAL_INSTRUCTION_IN_FLIGHT: [&str; 2] = ["CREATING", "UPDATING"];

/// The `RetrievalInstructionLastTransitionStatus` values a create or an update was REJECTED in,
/// which no wait brings an instruction out of.
const RETRIEVAL_INSTRUCTION_REJECTED: [&str; 2] = ["CREATE_FAILED", "UPDATE_FAILED"];

/// The members an answered retrieval instruction reports, as (member, attribute): the values
/// this type publishes as return values, read off the answer rather than recomputed here.
///
/// `lastTransitionStatusReasons` is not among them — it is a LIST, and the attribute map is
/// string-valued, so reporting one entry as the whole of it would be worse than reporting none;
/// the reasons are read for the diagnosis of an instruction whose review was REJECTED instead
/// ([`retrieval_instruction_readiness`]).
const RETRIEVAL_INSTRUCTION_ATTRIBUTES: &[(&str, &str)] = &[
    ("retrievalInstructionId", "RetrievalInstructionId"),
    ("retrievalInstructionArn", "RetrievalInstructionArn"),
    ("status", "Status"),
    ("lastTransitionStatus", "LastTransitionStatus"),
    ("createdAt", "CreatedAt"),
    ("updatedAt", "UpdatedAt"),
];

/// The properties an instruction's own read reports back under the same names, for drift
/// detection, as (property, member): the scalars `GetRetrievalInstruction` answers that a
/// declaration also states.
///
/// The instruction CONTENT is left out: it is a structure, and a property the read does not
/// report as a comparable scalar is not evidence of anything ([`crate::state::drift`]).
const RETRIEVAL_INSTRUCTION_REPORTED_PROPERTIES: &[(&str, &str)] = &[
    ("Name", "name"),
    ("Description", "description"),
    ("CustomerEncryptionKeyArn", "customerEncryptionKeyArn"),
];

/// The error code Amazon Bedrock Agent answers when the name a create asks for is one this
/// account's retrieval instructions already hold: `CreateRetrievalInstruction`'s modelled 409
/// (`ConflictException`), whose one cause for that operation is the name — the only value of
/// the request that has to be unique in the account.
const BEDROCK_CONFLICT: &str = "ConflictException";

/// Create the retrieval instruction an `AWS::Bedrock::RetrievalInstruction` declares, so a
/// client that deployed the stack and calls `GetRetrievalInstruction` with the id the stack
/// publishes reads the instruction back — and so every hop off it (cutting a version, resolving
/// it from an agentic retrieval) addresses an instruction that exists.
///
/// The identity is Amazon Bedrock Agent's: the ARN it minted becomes this resource's physical
/// id — the primary identifier of the type — and the ARN, the id inside it, the two status
/// members and the two instants it answered are the resource's attributes.
///
/// A create that service refuses because the NAME is taken is reported as the collision it is
/// ([`name_taken`]): the class a client branches on for "the resource is already there" is
/// `AlreadyExists`, which is what this type's handler puts such a refusal in, and it is what
/// the create of a REPLACEMENT instruction would run into — the replacement is created before
/// the instruction it replaces is deleted.
pub(super) async fn create_bedrock_retrieval_instruction(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    let mut request = declared_retrieval_instruction_members(&resource.properties)?;
    let name = declared_retrieval_instruction_name_or(&resource.properties, resource);
    request.insert(NAME_MEMBER.to_string(), Value::String(name.clone()));
    let tags = tags_of(&resource.properties, propagated);
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&tags)));
    }
    let answered = call_rest_json_named(
        ctx,
        BEDROCK_SIGNING_NAME,
        region,
        CREATE_RETRIEVAL_INSTRUCTION,
        "POST",
        RETRIEVAL_INSTRUCTIONS_URI,
        Some(&Value::Object(request)),
    )
    .await
    .map_err(|refusal| name_taken(resource, &name, refusal))?;
    let attributes = reported_attributes(&answered);
    let Some(arn) = attributes
        .get(BEDROCK_RETRIEVAL_INSTRUCTION_ARN_ATTRIBUTE)
        .cloned()
    else {
        return Err(no_retrieval_instruction_answered());
    };
    Ok(Created {
        // Amazon Bedrock Agent assigned the instruction's identity, so the ARN it answered is
        // what `Ref` resolves to, and the id inside it is what every call on the instruction is
        // addressed by.
        physical_resource_id: Some(arn),
        attributes,
    })
}

/// A create Amazon Bedrock Agent refused because the instruction's NAME is already taken, as
/// this type's handler reports it: the `AlreadyExists` class — the one a client branches on to
/// rename or stage the change — and the handler's own sentence naming the type and the
/// identifier it asked for. Every other refusal is passed on as it came.
fn name_taken(resource: &StoredResource, name: &str, refusal: Refusal) -> Refusal {
    if refusal.code != BEDROCK_CONFLICT {
        return refusal;
    }
    Refusal {
        code: ALREADY_EXISTS.to_string(),
        message: crate::state::early_validation::already_exists(&resource.resource_type, name),
    }
}

/// Apply a changed declaration to the retrieval instruction the stack created, through
/// `UpdateRetrievalInstruction` — the one call that changes an instruction that exists.
///
/// It takes the instruction's id together with the content it is to serve and the description
/// applied with it, so a member the declaration no longer states leaves the instruction without
/// it rather than keeping the one an earlier deployment gave it. The instruction keeps the id
/// and the ARN that service minted, so the handle the stack publishes is unchanged.
///
/// Every other declared property is create-only, so there is no change this call cannot make:
/// the declared `Tags` reach the instruction through that service's own tagging calls
/// ([`retag_bedrock_retrieval_instruction`]) rather than through this one.
pub(super) async fn update_bedrock_retrieval_instruction(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Created, Refusal> {
    let mut request = declared_retrieval_instruction_members(declared)?;
    request.retain(|member, _| UPDATABLE_MEMBERS.contains(&member.as_str()));
    let answered = call_rest_json_named(
        ctx,
        BEDROCK_SIGNING_NAME,
        region,
        UPDATE_RETRIEVAL_INSTRUCTION,
        "PUT",
        &retrieval_instruction_uri(&resource.physical_resource_id),
        Some(&Value::Object(request)),
    )
    .await?;
    Ok(Created::attributes(reported_attributes(&answered)))
}

/// Bring the tags of the retrieval instruction a stack created to the ones this deployment
/// gives it, through Amazon Bedrock Agent's own `TagResource` and `UntagResource`.
///
/// `CreateRetrievalInstruction`'s `tags` map applies to the instruction that call creates and
/// to none that already exists, and `UpdateRetrievalInstruction` carries no tag member at all,
/// so this is where the set the instruction is to end up carrying is reconciled: a key outside
/// it is one this deployment no longer gives the instruction and is removed, and one in it with
/// another value is re-valued. Where the two already agree nothing is called, which is what
/// makes this safe to ask on every deployment. An instruction that service no longer holds has
/// no tags to reconcile.
pub(super) async fn retag_bedrock_retrieval_instruction(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource: &StoredResource,
    declared: &Value,
    propagated: &[(String, String)],
) -> Result<(), Refusal> {
    // The tagging calls address the instruction by its ARN, which is this resource's physical
    // id; a record still carrying the stand-in the naming rules computed names no instruction
    // that service holds, and its read below answers nothing.
    let arn = resource.physical_resource_id.clone();
    let answered = match call_rest_json_named(
        ctx,
        BEDROCK_SIGNING_NAME,
        region,
        LIST_TAGS_FOR_RESOURCE,
        "GET",
        &retrieval_instruction_tags_uri(&arn),
        None,
    )
    .await
    {
        Ok(answered) => answered,
        Err(refusal) if refusal.code == BEDROCK_RESOURCE_NOT_FOUND => return Ok(()),
        Err(refusal) => return Err(refusal),
    };
    // That service answers an instruction's tags as the MAP its own `TagsMap` is, which is the
    // shape a declaration's `Tags` property takes for this type, so one reader serves both
    // sides.
    let held = reported_tag_map(&answered, TAGS_MEMBER);
    let desired = tags_of(declared, propagated);
    let (added, removed) = tag_delta(&held, &desired);
    if !added.is_empty() {
        let request = Value::Object(
            [(TAGS_MEMBER.to_string(), Value::Object(tags_as_map(&added)))]
                .into_iter()
                .collect(),
        );
        call_rest_json_named(
            ctx,
            BEDROCK_SIGNING_NAME,
            region,
            TAG_RESOURCE,
            "POST",
            &retrieval_instruction_tags_uri(&arn),
            Some(&request),
        )
        .await?;
    }
    if !removed.is_empty() {
        call_rest_json_named(
            ctx,
            BEDROCK_SIGNING_NAME,
            region,
            UNTAG_RESOURCE,
            "DELETE",
            &retrieval_instruction_untag_uri(&arn, &removed),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Whether Amazon Bedrock Agent has finished the content review the create or the update this
/// stack made put in flight.
///
/// Both calls are asynchronous: each answers `202 Accepted` with the instruction's
/// `lastTransitionStatus` still `CREATING` or `UPDATING` — "the operation is still running" —
/// and in that state the instruction serves the previous content and refuses a further update,
/// a version cut and its own delete. So the resource is held open until that service reports
/// the review settled: a rejected review is a state no wait brings it out of, and so is an
/// instruction that service no longer holds, nothing being left to create it. The reasons it
/// reports for a rejection are the diagnosis of the failure, so they travel with it.
pub(super) async fn retrieval_instruction_readiness(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Readiness, Refusal> {
    let Some(instruction) = read_retrieval_instruction(ctx, region, physical_resource_id).await?
    else {
        return Ok(Readiness::Failed(format!(
            "Amazon Bedrock holds no retrieval instruction {physical_resource_id}"
        )));
    };
    let transition = reported_text(&instruction, "lastTransitionStatus").unwrap_or_default();
    if RETRIEVAL_INSTRUCTION_IN_FLIGHT.contains(&transition.as_str()) {
        return Ok(Readiness::Pending(transition));
    }
    if RETRIEVAL_INSTRUCTION_REJECTED.contains(&transition.as_str()) {
        return Ok(Readiness::Failed(rejected_reason(
            physical_resource_id,
            &transition,
            &instruction,
        )));
    }
    let status = reported_text(&instruction, "status").unwrap_or_default();
    if status == RETRIEVAL_INSTRUCTION_ACTIVE {
        return Ok(Readiness::Ready);
    }
    Ok(Readiness::Pending(status))
}

/// The attributes the owning service publishes for an instruction whose review it now reports
/// settled: its own read of the instruction, whose `status`, `lastTransitionStatus` and
/// `updatedAt` are not the ones the create answered with ([`RETRIEVAL_INSTRUCTION_ATTRIBUTES`]).
pub(super) async fn retrieval_instruction_ready_attributes(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<BTreeMap<String, String>, Refusal> {
    Ok(
        read_retrieval_instruction(ctx, region, physical_resource_id)
            .await?
            .map(|instruction| reported_attributes(&instruction))
            .unwrap_or_default(),
    )
}

/// Delete the retrieval instruction a stack created, by the identity it was created under — the
/// id inside this resource's physical id. One the service no longer holds
/// (`ResourceNotFoundException`, judged on the CODE and never on a message that carries the
/// request's own values) is already in the state the delete asks for.
pub(super) async fn delete_bedrock_retrieval_instruction(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    match call_rest_json_named(
        ctx,
        BEDROCK_SIGNING_NAME,
        region,
        DELETE_RETRIEVAL_INSTRUCTION,
        "DELETE",
        &retrieval_instruction_uri(physical_resource_id),
        None,
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == BEDROCK_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The instruction's configuration as Amazon Bedrock Agent reports it, for drift detection:
/// `GetRetrievalInstruction`'s own answer, read by the id inside this resource's physical id
/// ([`RETRIEVAL_INSTRUCTION_REPORTED_PROPERTIES`]). One it no longer holds was deleted.
pub(super) async fn describe_bedrock_retrieval_instruction(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        read_retrieval_instruction(ctx, region, physical_resource_id)
            .await?
            .map(|instruction| {
                reported_as_properties(&instruction, RETRIEVAL_INSTRUCTION_REPORTED_PROPERTIES)
            }),
    )
}

/// The retrieval instruction Amazon Bedrock Agent holds under `physical_resource_id`, or
/// `None` when it holds none (`ResourceNotFoundException`, judged on the CODE and never on a
/// message).
///
/// The read takes no version selector, so it answers the instruction's DRAFT — "the retrieval
/// instruction's current reviewed content", which is the record a stack created and the one
/// every arm here is about.
async fn read_retrieval_instruction(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    match call_rest_json_named(
        ctx,
        BEDROCK_SIGNING_NAME,
        region,
        GET_RETRIEVAL_INSTRUCTION,
        "GET",
        &retrieval_instruction_uri(physical_resource_id),
        None,
    )
    .await
    {
        // `GetRetrievalInstruction` answers the instruction itself, not one inside a member.
        Ok(answer) => Ok(Some(answer)),
        Err(refusal) if refusal.code == BEDROCK_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// The URI one retrieval instruction is addressed at: the collection plus the
/// `retrievalInstructionId` `@httpLabel`, which is the id INSIDE this resource's physical id
/// ([`bedrock_retrieval_instruction_id_in`]) — escaped as a single path segment
/// ([`percent_encoded`]) so a value carrying URI structure addresses one instruction rather
/// than another path.
fn retrieval_instruction_uri(physical_resource_id: &str) -> String {
    format!(
        "{RETRIEVAL_INSTRUCTIONS_URI}{}",
        percent_encoded(bedrock_retrieval_instruction_id_in(physical_resource_id))
    )
}

/// The URI the tagging calls address one instruction at (`/tags/{resourceArn}`), the ARN
/// escaped as a single path segment so its own `:` and `/` address one resource rather than
/// another path.
fn retrieval_instruction_tags_uri(arn: &str) -> String {
    format!("{TAGS_URI}{}", percent_encoded(arn))
}

/// That URI with the keys `UntagResource` is to drop as its `tagKeys` `@httpQuery` list — one
/// parameter per key, which is how a list bound to a query string travels.
fn retrieval_instruction_untag_uri(arn: &str, keys: &[String]) -> String {
    let parameters = keys
        .iter()
        .map(|key| format!("{TAG_KEYS_QUERY}={}", percent_encoded(key)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{}?{parameters}", retrieval_instruction_tags_uri(arn))
}

/// One declared property document as the request members Amazon Bedrock Agent takes: every
/// member name re-cased ([`lower_camel_members`]), with the tags left out — the create adds
/// them as the map that call takes, and the update does not take them at all — so one reader
/// serves both.
fn declared_retrieval_instruction_members(
    declared: &Value,
) -> Result<Map<String, Value>, Refusal> {
    let mut request = match lower_camel_members(declared, 0)? {
        Value::Object(members) => members,
        // A declaration that is not an object declares no member of the request.
        _ => Map::new(),
    };
    request.remove(TAGS_MEMBER);
    Ok(request)
}

/// The NAME the instruction is created under: the `Name` the template asked for, or the
/// `<stack>-<logical id>-<suffix>` name CloudFormation generated for a declaration that states
/// none — which is this resource's physical id until that service assigns one.
///
/// The fallback is the resource's own `Name` attribute where the record carries one, the
/// physical id being the ARN that service minted once the create has answered, and the physical
/// id itself before then.
fn declared_retrieval_instruction_name_or(declared: &Value, resource: &StoredResource) -> String {
    if let Some(name) = declared
        .get("Name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
    {
        return name.to_string();
    }
    resource
        .attributes
        .get("Name")
        .cloned()
        .unwrap_or_else(|| resource.physical_resource_id.clone())
}

/// The attributes one reported retrieval instruction carries
/// ([`RETRIEVAL_INSTRUCTION_ATTRIBUTES`]), with the ARN that service minted under every name a
/// resource's ARN is read off ([`crate::state::template::arn_attributes`], the one place that
/// set is built) — so none of them is left holding the ARN the naming rules computed around the
/// stand-in before the instruction existed.
fn reported_attributes(instruction: &Value) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    for (member, attribute) in RETRIEVAL_INSTRUCTION_ATTRIBUTES {
        if let Some(value) = reported_text(instruction, member) {
            attributes.insert((*attribute).to_string(), value);
        }
    }
    if let Some(arn) = attributes
        .get(BEDROCK_RETRIEVAL_INSTRUCTION_ARN_ATTRIBUTE)
        .cloned()
    {
        attributes.extend(crate::state::template::arn_attributes(
            crate::state::template::BEDROCK_RETRIEVAL_INSTRUCTION,
            &arn,
        ));
    }
    attributes
}

/// The refusal an answer carrying no identified retrieval instruction is reported as.
fn no_retrieval_instruction_answered() -> Refusal {
    Refusal {
        code: "InternalFailure".to_string(),
        message: "Amazon Bedrock Agent answered a retrieval instruction without an id".to_string(),
    }
}

/// Why the review of an instruction this stack created or changed cannot settle: the transition
/// that service reports it in, with the reasons it reports for it where there are any
/// (`GetRetrievalInstruction$lastTransitionStatusReasons`).
fn rejected_reason(
    retrieval_instruction_id: &str,
    transition: &str,
    instruction: &Value,
) -> String {
    let reasons: Vec<String> = instruction
        .get("lastTransitionStatusReasons")
        .and_then(Value::as_array)
        .map(|reasons| reasons.iter().filter_map(scalar_text).collect())
        .unwrap_or_default();
    let reported = format!(
        "Amazon Bedrock reports retrieval instruction {retrieval_instruction_id} as {transition}"
    );
    if reasons.is_empty() {
        return reported;
    }
    format!("{reported}: {}", reasons.join("; "))
}
