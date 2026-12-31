// SPDX-License-Identifier: CC0-1.0

//! RUNNING a contact through the flow it was started on: the walk over the flow program that
//! executes each action, follows the transition that action hands the contact on through, and
//! writes onto the contact what the flow set on it.
//!
//! One concern, so one file. Every start of a contact names the flow that runs it
//! (`StartTaskContactRequest$ContactFlowId`, "The identifier of the flow for initiating the
//! tasks"; `StartChatContactRequest$ContactFlowId`), and starting a contact "[i]nitiates a
//! flow" — so the contact is then run through that flow's saved content: each action of it
//! executes, a Customer Profiles block calls into the domain the instance is integrated with
//! ([`super::customer_profiles_blocks`]) and routes the contact down its success or error
//! transition, and an `UpdateContactAttributes` action on the branch that was taken writes its
//! attributes onto the contact, which `GetContactAttributes` then reports.
//!
//! The run is started by the call that starts the contact and proceeds on its own, because
//! that call answers with the contact's identifier rather than with the flow's outcome: a
//! client observes the flow having run by reading the contact back. What the document says
//! and what each action's own parameters mean stay in [`super::contact_flow_program`]; what a
//! profile block takes of Customer Profiles stays in [`super::customer_profiles_blocks`].

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::SystemTime;

use smithy_server_runtime::{EmbeddedEmulator, OperationContext};

use ::service_com_amazonaws_connectparticipant_amazonconnectparticipantservicelambda as participant;

use super::contact_flow_program::{
    resolved_members, FlowAction, FlowNamespaces, FlowProgram, GENERIC_ERROR_TYPE,
    MAX_FLOW_ACTIONS,
};
use super::customer_profiles_blocks::{
    self as profiles, ProfilesBlockFailure, PROFILE_ID, PROFILE_REQUEST_DATA,
};
use super::InstanceRecord;

/// The action type that writes onto the contact: "creates or updates user-defined contact
/// attributes associated with the specified contact", the same rule
/// `UpdateContactAttributes` applies ([`super::merged_attributes`]).
const UPDATE_CONTACT_ATTRIBUTES: &str = "UpdateContactAttributes";

/// The action types that END a contact's run through the flow: the participant leaves the
/// flow there, so no later action of the document executes.
const ENDING_ACTIONS: [&str; 2] = ["DisconnectParticipant", "EndFlowExecution"];

/// The action type that SHOWS a view to the customer of a chat: the Show view block of the
/// Amazon Connect Flow language, which is what mints the view token a chat's `DescribeView`
/// resolves (`DescribeViewRequest$ViewToken`: "an encrypted token originating from the
/// interactive message of a ShowView block operation").
const SHOW_VIEW: &str = "ShowView";

/// The parameter of that block naming WHICH view it shows.
const VIEW_RESOURCE_PARAMETER: &str = "ViewResource";

/// The members that parameter can carry the view's identifier in. Either names the view — the
/// identifier and the ARN are both read by the one reader of a view's identifier
/// ([`super::view_label_target`]) — so a block carrying it under any of them shows the view it
/// names; a parameter that is a plain string names it directly.
const VIEW_IDENTIFIER_MEMBERS: [&str; 2] = ["Id", "Arn"];

/// The Customer Profiles action types a flow carries, each one a call into the domain the
/// instance is integrated with.
const CREATE_CUSTOMER_PROFILE: &str = "CreateCustomerProfile";
/// See [`CREATE_CUSTOMER_PROFILE`].
const UPDATE_CUSTOMER_PROFILE: &str = "UpdateCustomerProfile";
/// See [`CREATE_CUSTOMER_PROFILE`].
const GET_CUSTOMER_PROFILE: &str = "GetCustomerProfile";
/// See [`CREATE_CUSTOMER_PROFILE`].
const GET_CUSTOMER_PROFILE_OBJECT: &str = "GetCustomerProfileObject";

/// The namespace a flow reads the CONTACT's own attributes through: "[t]he attributes are
/// standard Amazon Connect attributes, and can be accessed in flows just like any other
/// contact attributes" (`StartTaskContactRequest$Attributes`).
const ATTRIBUTES_NAMESPACE: &str = "Attributes";

/// The namespace a flow reads the loaded customer PROFILE through, which is what a Customer
/// Profiles block publishes when it succeeds.
const CUSTOMER_NAMESPACE: &str = "Customer";

/// The namespace a flow reads the contact's own identity through.
const CONTACT_NAMESPACE: &str = "Contact";

/// The member of `UpdateContactAttributes`' parameters carrying the attributes it writes.
const ATTRIBUTES_PARAMETER: &str = "Attributes";

/// The member of a profile block's data naming the profile OBJECT type it reads.
const OBJECT_TYPE_PARAMETERS: [&str; 2] = ["ObjectType", "ObjectTypeName"];

impl InstanceRecord {
    /// The flow a contact of this instance was STARTED on, whichever start recorded it, or
    /// `None` for an identifier this instance holds no contact under.
    ///
    /// Over the same two maps, in the same order, as every other reader of a contact of an
    /// instance ([`InstanceRecord::contact_attributes`]): a start names the flow that runs the
    /// contact whichever kind of contact it is.
    #[must_use]
    pub fn contact_flow_label(&self, contact_id: &str) -> Option<&str> {
        if let Some(chat) = self.chat_contacts.get(contact_id) {
            return chat.contact_flow_id.as_deref();
        }
        self.task_contacts
            .get(contact_id)
            .map(|task| task.contact_flow_id.as_str())
    }
}

/// Run the contact `contact_id` of the instance `instance_id` through the flow it was started
/// on.
///
/// Started by the call that started the contact and proceeding on its own: that call answers
/// with the contact's identifier, and the flow's own effects — the profiles it writes, the
/// attributes it sets — become visible on the contact as the run reaches them. Call it with NO
/// state guard held.
pub fn start_contact_flow_run<Eng: Send + Sync + 'static>(
    engine: &Arc<Eng>,
    ctx: &OperationContext<'_>,
    instance_id: &str,
    contact_id: &str,
) {
    let engine = Arc::clone(engine);
    let callback = ctx.callback().clone();
    let region = super::request_region(ctx.parts());
    let instance_id = instance_id.to_string();
    let contact_id = contact_id.to_string();
    ::tokio::spawn(async move {
        run_contact_flow(&*engine, &callback, &region, &instance_id, &contact_id).await;
    });
}

/// The whole run: read what the flow is, walk it, and leave on the contact what it set.
async fn run_contact_flow<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    region: &str,
    instance_id: &str,
    contact_id: &str,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    // What the run needs off this service's own state, taken once: a flow is what it was when
    // the contact entered it, so a later edit of the content does not re-point a running
    // contact. The guard is released before anything is awaited.
    let started = {
        let store = state.lock();
        let Some(instance) = store.instances.get(instance_id) else {
            return;
        };
        let Some(flow) = instance
            .contact_flow_label(contact_id)
            .and_then(|label| instance.contact_flow_for_label(label))
        else {
            return;
        };
        StartedFlow {
            instance_arn: instance.arn.clone(),
            content: flow.running_content().to_string(),
            attributes: instance
                .contact_attributes(contact_id)
                .cloned()
                .unwrap_or_default(),
        }
    };
    let Some(program) = FlowProgram::parse(&started.content) else {
        return;
    };

    let mut namespaces = FlowNamespaces::default();
    namespaces.set(ATTRIBUTES_NAMESPACE, started.attributes.clone());
    namespaces.set(
        CONTACT_NAMESPACE,
        [("ContactId".to_string(), contact_id.to_string())]
            .into_iter()
            .collect(),
    );

    let mut at = program.start().to_string();
    for _ in 0..MAX_FLOW_ACTIONS {
        let Some(action) = program.action(&at) else {
            return;
        };
        let next = if action.kind == UPDATE_CONTACT_ATTRIBUTES {
            let resolved: HashMap<String, String> = resolved_members(
                action.parameter(ATTRIBUTES_PARAMETER).and_then(|it| it.as_object()),
                &namespaces,
            )
            .into_iter()
            .collect();
            match write_contact_attributes(&state, instance_id, contact_id, &resolved) {
                Some(attributes) => {
                    namespaces.set(ATTRIBUTES_NAMESPACE, attributes);
                    action.next_action.clone()
                }
                None => action.error_branch(GENERIC_ERROR_TYPE).map(ToString::to_string),
            }
        } else if ENDING_ACTIONS.contains(&action.kind.as_str()) {
            return;
        } else if action.kind == SHOW_VIEW {
            if show_view(engine, &state, instance_id, contact_id, action, &namespaces) {
                // The block has handed the contact to the PARTICIPANT: it shows the view and
                // then waits for the customer to submit it, and nothing in this emulator
                // answers for a customer, so the run stops in the block it is waiting in
                // rather than taking a branch nobody has chosen.
                return;
            }
            action.error_branch(GENERIC_ERROR_TYPE).map(ToString::to_string)
        } else if is_profiles_block(&action.kind) {
            match run_profiles_block(callback, region, &started.instance_arn, action, &namespaces)
                .await
            {
                Ok(loaded) => {
                    publish_profile(&mut namespaces, &action.kind, loaded);
                    action.next_action.clone()
                }
                Err(failure) => action
                    .error_branch(failure.error_type())
                    .map(ToString::to_string),
            }
        } else {
            // Every other action type is a step this emulator does not act on — it plays a
            // prompt, waits, sets a routing property — so the contact goes on where that
            // action hands it on to rather than stopping there. `Transitions.NextAction` is
            // the action's own DEFAULT branch: it is where the flow language sends a contact
            // whose action chooses its branch from `Transitions.Conditions` and none of them
            // matched, so a contact reaching such an action is routed to the branch a
            // condition that selected nothing would route it to rather than down one of the
            // conditional branches.
            action.next_action.clone()
        };
        match next {
            Some(next) => at = next,
            None => return,
        }
    }
}

/// What one run needs off this service's own state, read once before anything is awaited.
#[derive(Debug, Clone)]
struct StartedFlow {
    /// The instance's ARN, which is what names it to Customer Profiles.
    instance_arn: String,
    /// The content the flow RUNS ([`super::ContactFlowRecord::running_content`]).
    content: String,
    /// The attributes the contact carried when it entered the flow.
    attributes: BTreeMap<String, String>,
}

/// Whether `kind` is one of the Customer Profiles blocks.
fn is_profiles_block(kind: &str) -> bool {
    matches!(
        kind,
        CREATE_CUSTOMER_PROFILE
            | UPDATE_CUSTOMER_PROFILE
            | GET_CUSTOMER_PROFILE
            | GET_CUSTOMER_PROFILE_OBJECT
    )
}

/// Show the view a Show view block names to the customer of the chat `contact_id`, answering
/// whether it was shown.
///
/// A view is shown by MINTING a view token for this chat and delivering the interactive message
/// that carries it (`participant::state::show_view`), which is the only way a chat comes to
/// hold one: the Connect Participant Service's API carries no call that shows a view, exactly
/// as it carries none that starts a chat.
///
/// `false` — the block's error branch — for a block naming no view, a view this instance does
/// not hold, a view with no content under the qualifier the block names (a view nothing has
/// published), and a contact that is no chat of that service at all: in each case nothing is
/// shown and nothing is written.
///
/// This store is read and released BEFORE the participant service's is taken, so the two are
/// never held at once.
fn show_view<Eng: Send + Sync + 'static>(
    engine: &Eng,
    state: &::engine::ServiceState<super::ComAmazonawsConnectAmazonconnectserviceState>,
    instance_id: &str,
    contact_id: &str,
    action: &FlowAction,
    namespaces: &FlowNamespaces,
) -> bool {
    let Some(label) = addressed_view(action, namespaces) else {
        return false;
    };
    let shown = {
        let store = state.lock();
        let Some(instance) = store.instances.get(instance_id) else {
            return false;
        };
        let Some((view, qualifier)) = instance.view_addressed(&label) else {
            return false;
        };
        let Some((content, version)) = view.content_for(qualifier) else {
            return false;
        };
        // What the chat is shown is the STORED view: every member of it is the record's, so a
        // participant reading the token back is reported the view this instance holds.
        participant::state::ShownView {
            contact_id: contact_id.to_string(),
            id: view.id.clone(),
            arn: view.arn.clone(),
            name: view.name.clone(),
            version,
            input_schema: content.input_schema.clone(),
            template: content.template.clone(),
            actions: content.actions.clone(),
        }
    };
    let Some(sessions) = super::chat_session_state(engine) else {
        return false;
    };
    let shown = sessions
        .lock()
        .show_view(contact_id, shown, SystemTime::now());
    shown.is_some()
}

/// The view a Show view block shows, as its own parameter names it: the identifier under either
/// member it can travel in, or the parameter itself where the block names the view directly.
/// `None` for a block naming none, which is a block with no view to show.
///
/// A reference is resolved against the flow's namespaces exactly as every other parameter of a
/// block is, so a flow can show the view its contact's attributes name.
fn addressed_view(action: &FlowAction, namespaces: &FlowNamespaces) -> Option<String> {
    let parameter = action.parameter(VIEW_RESOURCE_PARAMETER)?;
    let named = |value: Option<&::serde_json::Value>| {
        let text = super::contact_flow_program::value_text(value?)?;
        let resolved = namespaces.resolved(&text);
        (!resolved.is_empty()).then_some(resolved)
    };
    named(Some(parameter)).or_else(|| {
        VIEW_IDENTIFIER_MEMBERS
            .into_iter()
            .find_map(|member| named(parameter.get(member)))
    })
}

/// The namespace a flow reads the profile OBJECT a block read through.
const PROFILE_OBJECT_NAMESPACE: &str = "CustomerProfileObject";

/// Publish what a Customer Profiles block of type `kind` loaded, so the rest of the flow can
/// reference it.
///
/// A block that loaded the PROFILE replaces what the flow knows of the customer: the profile it
/// created, updated or looked up is now the profile the contact is. A block that read an OBJECT
/// of that profile ADDS what the object carries — the object belongs to the profile the flow
/// already holds, so the profile's own members stay reachable — and the object is published
/// under its own namespace besides.
fn publish_profile(namespaces: &mut FlowNamespaces, kind: &str, loaded: BTreeMap<String, String>) {
    if kind != GET_CUSTOMER_PROFILE_OBJECT {
        namespaces.set(CUSTOMER_NAMESPACE, loaded);
        return;
    }
    let mut customer = namespaces.namespace(CUSTOMER_NAMESPACE);
    customer.extend(loaded.iter().map(|(key, value)| (key.clone(), value.clone())));
    namespaces.set(CUSTOMER_NAMESPACE, customer);
    namespaces.set(PROFILE_OBJECT_NAMESPACE, loaded);
}

/// Execute one Customer Profiles block, answering the profile the flow can see afterwards or
/// the failure that decides which error branch the contact takes.
///
/// The domain is resolved first and for every block alike: a flow whose instance is integrated
/// with no usable Customer Profiles domain has no domain to act in, so every profile block of
/// it fails rather than acting somewhere.
async fn run_profiles_block(
    callback: &EmbeddedEmulator,
    region: &str,
    instance_arn: &str,
    action: &FlowAction,
    namespaces: &FlowNamespaces,
) -> Result<BTreeMap<String, String>, ProfilesBlockFailure> {
    let domain = profiles::integrated_domain(callback, region, instance_arn)
        .await
        .ok_or(ProfilesBlockFailure::Failed)?;
    let data = action.parameter(PROFILE_REQUEST_DATA);
    let fields = profiles::profile_fields(data, namespaces);
    match action.kind.as_str() {
        CREATE_CUSTOMER_PROFILE => {
            profiles::create_profile(callback, region, &domain, &fields).await
        }
        UPDATE_CUSTOMER_PROFILE => {
            let profile_id =
                addressed_profile(action, namespaces).ok_or(ProfilesBlockFailure::Failed)?;
            profiles::update_profile(callback, region, &domain, &profile_id, &fields).await
        }
        GET_CUSTOMER_PROFILE => {
            let (key, value) =
                profiles::search_key(data, namespaces).ok_or(ProfilesBlockFailure::Failed)?;
            profiles::search_profile(callback, region, &domain, &key, &value).await
        }
        _ => {
            let profile_id =
                addressed_profile(action, namespaces).ok_or(ProfilesBlockFailure::Failed)?;
            let object_type =
                object_type(action, namespaces).ok_or(ProfilesBlockFailure::Failed)?;
            profiles::profile_object(callback, region, &domain, &object_type, &profile_id).await
        }
    }
}

/// The profile a block acts on: the one its own data names, and otherwise the one the flow has
/// already loaded — a block placed after a lookup acts on the profile that lookup found.
/// `None` when neither names one, which is a block with no profile to act on.
fn addressed_profile(action: &FlowAction, namespaces: &FlowNamespaces) -> Option<String> {
    let named = action
        .parameter(PROFILE_REQUEST_DATA)
        .and_then(|data| data.get(PROFILE_ID))
        .and_then(super::contact_flow_program::value_text)
        .map(|text| namespaces.resolved(&text))
        .filter(|id| !id.is_empty());
    named.or_else(|| {
        namespaces
            .namespace(CUSTOMER_NAMESPACE)
            .get(PROFILE_ID)
            .cloned()
            .filter(|id| !id.is_empty())
    })
}

/// The profile OBJECT type a block reads, as its data names it.
fn object_type(action: &FlowAction, namespaces: &FlowNamespaces) -> Option<String> {
    let data = action.parameter(PROFILE_REQUEST_DATA)?;
    OBJECT_TYPE_PARAMETERS.into_iter().find_map(|member| {
        let text = super::contact_flow_program::value_text(data.get(member)?)?;
        let resolved = namespaces.resolved(&text);
        (!resolved.is_empty()).then_some(resolved)
    })
}

/// Write `update` onto the contact as the flow's attribute action sets it, answering the
/// attributes the contact then holds — or `None` when the write could not be made, which is
/// the action failing.
///
/// The same rule `UpdateContactAttributes` applies ([`super::merged_attributes`]): an entry
/// the action does not mention keeps its value and one it gives an empty value is removed. The
/// set a contact ends up holding is bounded however it came to be
/// ([`super::stored_attributes_problem`]), so an action that would take the contact past that
/// bound writes nothing and fails, exactly as the operation would refuse it.
fn write_contact_attributes(
    state: &::engine::ServiceState<super::ComAmazonawsConnectAmazonconnectserviceState>,
    instance_id: &str,
    contact_id: &str,
    update: &HashMap<String, String>,
) -> Option<BTreeMap<String, String>> {
    let mut store = state.lock();
    let instance = store.instances.get_mut(instance_id)?;
    let stored = instance.contact_attributes(contact_id)?.clone();
    let merged = super::merged_attributes(&stored, update);
    if super::stored_attributes_problem(&merged).is_some() {
        return None;
    }
    instance
        .write_contact_attributes(contact_id, merged.clone(), SystemTime::now())
        .then_some(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which action types are the Customer Profiles blocks, and which are not.
    #[test]
    fn the_profile_blocks_are_the_four_customer_profiles_action_types() {
        let cases: Vec<(&str, bool)> = vec![
            ("CreateCustomerProfile", true),
            ("UpdateCustomerProfile", true),
            ("GetCustomerProfile", true),
            ("GetCustomerProfileObject", true),
            ("UpdateContactAttributes", false),
            ("DisconnectParticipant", false),
            ("MessageParticipant", false),
            ("", false),
        ];
        for (kind, expected) in cases {
            let actual = is_profiles_block(kind);
            assert_eq!(
                actual, expected,
                "case {kind:?}: expected is_profiles_block={expected}, got {actual}"
            );
        }
    }

    /// Which profile a block acts on: the one its data names, the one a reference in its data
    /// resolves to, the one a lookup already loaded, and none at all.
    #[test]
    fn a_block_acts_on_the_profile_its_data_or_its_flow_names() {
        let identifier = "0123456789abcdef0123456789abcdef";
        let loaded = "fedcba9876543210fedcba9876543210";
        let mut namespaces = FlowNamespaces::default();
        namespaces.set(
            ATTRIBUTES_NAMESPACE,
            [("profile".to_string(), identifier.to_string())]
                .into_iter()
                .collect(),
        );
        namespaces.set(
            CUSTOMER_NAMESPACE,
            [(PROFILE_ID.to_string(), loaded.to_string())]
                .into_iter()
                .collect(),
        );
        let cases: Vec<(&str, String, Option<&str>)> = vec![
            (
                "a profile the block names outright",
                format!(r#"{{"ProfileRequestData":{{"ProfileId":"{identifier}"}}}}"#),
                Some(identifier),
            ),
            (
                "a profile taken from the contact's attributes",
                r#"{"ProfileRequestData":{"ProfileId":"$.Attributes.profile"}}"#.to_string(),
                Some(identifier),
            ),
            (
                "the profile the flow already loaded",
                r#"{"ProfileRequestData":{"FirstName":"Ada"}}"#.to_string(),
                Some(loaded),
            ),
            (
                "a reference resolving to nothing falls back to the loaded profile",
                r#"{"ProfileRequestData":{"ProfileId":"$.Attributes.unset"}}"#.to_string(),
                Some(loaded),
            ),
        ];
        for (case, parameters, expected) in cases {
            let content = format!(
                r#"{{"Version":"2019-10-30","StartAction":"a","Actions":[{{"Identifier":"a",
                   "Type":"UpdateCustomerProfile","Parameters":{parameters}}}]}}"#
            );
            let program = FlowProgram::parse(&content).expect("a test document is a program");
            let action = program.action("a").expect("the action is declared");
            let addressed = addressed_profile(action, &namespaces);
            assert_eq!(
                addressed.as_deref(),
                expected,
                "case {case:?}: expected the block to act on {expected:?}, got {addressed:?}"
            );
        }
        // And with nothing loaded, a block naming no profile acts on none.
        let empty = FlowNamespaces::default();
        let content = r#"{"Version":"2019-10-30","StartAction":"a","Actions":[{"Identifier":"a",
            "Type":"UpdateCustomerProfile","Parameters":{"ProfileRequestData":{}}}]}"#;
        let program = FlowProgram::parse(content).expect("a test document is a program");
        let addressed = addressed_profile(program.action("a").expect("declared"), &empty);
        assert!(
            addressed.is_none(),
            "case no profile anywhere: expected no profile, got {addressed:?}"
        );
    }

    /// The object type a profile-object block reads, under either member the flow language
    /// states it in, and taken from a reference where the block carries one.
    #[test]
    fn a_profile_object_block_reads_the_object_type_its_data_names() {
        let mut namespaces = FlowNamespaces::default();
        namespaces.set(
            ATTRIBUTES_NAMESPACE,
            [("type".to_string(), "CTR".to_string())]
                .into_iter()
                .collect(),
        );
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "the object type",
                r#"{"ProfileRequestData":{"ObjectType":"CTR","UseLatest":"true"}}"#,
                Some("CTR"),
            ),
            (
                "the object type under the operation's own member name",
                r#"{"ProfileRequestData":{"ObjectTypeName":"Asset"}}"#,
                Some("Asset"),
            ),
            (
                "an object type taken from the contact's attributes",
                r#"{"ProfileRequestData":{"ObjectType":"$.Attributes.type"}}"#,
                Some("CTR"),
            ),
            (
                "a block naming none",
                r#"{"ProfileRequestData":{"UseLatest":"true"}}"#,
                None,
            ),
        ];
        for (case, parameters, expected) in cases {
            let content = format!(
                r#"{{"Version":"2019-10-30","StartAction":"a","Actions":[{{"Identifier":"a",
                   "Type":"GetCustomerProfileObject","Parameters":{parameters}}}]}}"#
            );
            let program = FlowProgram::parse(&content).expect("a test document is a program");
            let named = object_type(program.action("a").expect("declared"), &namespaces);
            assert_eq!(
                named.as_deref(),
                expected,
                "case {case:?}: expected the object type {expected:?}, got {named:?}"
            );
        }
    }
}
