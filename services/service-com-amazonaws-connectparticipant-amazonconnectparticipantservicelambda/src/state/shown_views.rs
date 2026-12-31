// SPDX-License-Identifier: CC0-1.0

//! SHOWING a view to a chat's participant: the interactive message the chat is delivered and
//! the view token that message carries.
//!
//! One concern, so one file. A `ViewToken` is "an encrypted token originating from the
//! interactive message of a ShowView block operation"
//! (`DescribeViewRequest$ViewToken`), so both halves of showing a view belong to the component
//! that SHOWS one — the contact flow a chat runs, which is the Amazon Connect service's — and
//! neither is produced by any call this service's API carries. That component writes them here
//! ([`State::show_view`]), through the one entry point, so a view token and the interactive
//! message that carries it cannot be written one without the other; `DescribeView` only reads
//! what was written ([`super::ShownView`]).

use std::time::SystemTime;

use super::{
    new_id, ComAmazonawsConnectparticipantAmazonconnectparticipantservicelambdaState as State,
    ShownView, CHAT_ITEM_TYPE_MESSAGE,
};

/// The content type of the chat item a shown view is delivered as. The interactive message
/// content type `StartChatContactRequest$SupportedMessagingContentTypes` names: "The type
/// application/vnd.amazonaws.connect.message.interactive is required to use the Show view block
/// to show view resources in a chat."
pub const INTERACTIVE_MESSAGE_CONTENT_TYPE: &str =
    "application/vnd.amazonaws.connect.message.interactive";

/// The interactive-message template a shown VIEW is carried in: the message says which kind of
/// interactive content it holds, and a view resource is that kind.
pub const VIEW_RESOURCE_TEMPLATE_TYPE: &str = "ViewResource";

/// The version of the interactive-message document this message is written in.
pub const INTERACTIVE_MESSAGE_VERSION: &str = "1.0";

/// `ParticipantRole$SYSTEM` (`PARTICIPANT_ROLE_VALUES`): a view is shown by the FLOW the
/// contact is running rather than by a participant of the chat, so the item it is delivered as
/// is attributed to the system.
pub const PARTICIPANT_ROLE_SYSTEM: &str = "SYSTEM";

/// What showing a view left in this store: the token the interactive message carries, and the
/// transcript item it was delivered as.
#[derive(Debug, Clone)]
pub struct ShownViewRecord {
    /// The `ViewToken` the shown view is read back with, as the interactive message carries it.
    pub view_token: String,
    /// The `Id` of the transcript item the view was delivered as.
    pub item_id: String,
}

impl State {
    /// Show `view` to the participant of `contact_id`'s chat at `now`: mint the view token the
    /// chat is told to resolve, deliver the interactive message that carries it, and record the
    /// view that token names.
    ///
    /// `None` when this store holds no session for that contact, or when the chat already holds
    /// as many transcript items as it may ([`super::MAX_TRANSCRIPT_ITEMS`]) — a view cannot be
    /// shown in a chat that is not there, and nothing is written for one that is not shown. That
    /// is what bounds this store too: every shown view is also an item of its chat's transcript,
    /// and a view is reclaimed with the session it was shown in
    /// ([`State::prune_expired`]).
    ///
    /// The token is minted HERE rather than derived from the view, because it is a credential
    /// for one participant of one chat: showing the same view in two chats mints two tokens, and
    /// each resolves only on the connection of the chat it was shown in
    /// ([`State::view_for_token`]).
    pub fn show_view(
        &mut self,
        contact_id: &str,
        view: ShownView,
        now: SystemTime,
    ) -> Option<ShownViewRecord> {
        let view_token = new_id();
        let session = self.sessions.get_mut(contact_id)?;
        if !session.has_room() {
            return None;
        }
        let item_id = session.append_from_system(
            Some(view_resource_message(&view_token, &view)),
            INTERACTIVE_MESSAGE_CONTENT_TYPE.to_string(),
            now,
        );
        self.shown_views.insert(
            view_token.clone(),
            ShownView {
                contact_id: contact_id.to_string(),
                ..view
            },
        );
        // The chat is DELIVERED its items: every socket of this chat subscribed to the chat
        // topic is pushed the item that was just appended, exactly as a message sent through
        // this service's own API is.
        self.publish_chat_item(contact_id, &item_id);
        Some(ShownViewRecord {
            view_token,
            item_id,
        })
    }
}

/// The `Content` of the interactive message a shown view is delivered as: the template it is,
/// the document version, and the view the chat is being shown — named by its ARN, with the
/// token the chat resolves its content with and the version of it that was shown.
///
/// The view's CONTENT is not in the message: the token is what the chat exchanges for it, which
/// is what `DescribeView` is for, so the message carries the view's identity and the token
/// alone.
#[must_use]
pub fn view_resource_message(view_token: &str, view: &ShownView) -> String {
    ::serde_json::json!({
        "templateType": VIEW_RESOURCE_TEMPLATE_TYPE,
        "version": INTERACTIVE_MESSAGE_VERSION,
        "data": {
            "content": {
                "viewId": view.arn,
                "viewToken": view_token,
                "viewVersion": view.version,
            }
        }
    })
    .to_string()
}

impl super::ChatSession {
    /// Append an item the FLOW delivered to this chat, attributed to the system rather than to
    /// this session's participant, and answer the `Id` it was stored with.
    ///
    /// A view is shown by the contact flow the chat is running, so the item carries
    /// [`PARTICIPANT_ROLE_SYSTEM`] and no display name: it is not a participant's message. Every
    /// other member is stored exactly as an appended message's is.
    pub fn append_from_system(
        &mut self,
        content: Option<String>,
        content_type: String,
        now: SystemTime,
    ) -> String {
        let item = super::TranscriptItem {
            id: new_id(),
            absolute_time: super::format_instant(now),
            content,
            content_type,
            item_type: CHAT_ITEM_TYPE_MESSAGE.to_string(),
            participant_id: self.participant_id.clone(),
            display_name: None,
            participant_role: PARTICIPANT_ROLE_SYSTEM.to_string(),
            contact_id: self.contact_id.clone(),
            attachments: Vec::new(),
            receipts: Vec::new(),
            processing_status: None,
        };
        let id = item.id.clone();
        self.transcript.push(item);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view as the component that shows one holds it.
    fn view() -> ShownView {
        ShownView {
            contact_id: String::new(),
            id: "11111111-2222-3333-4444-555555555555".to_string(),
            arn: "arn:aws:connect:us-east-1:000000000000:instance/i-1/view/v-1".to_string(),
            name: "order-status".to_string(),
            version: 3,
            input_schema: None,
            template: Some(r#"{"Head":{"Title":"Order"}}"#.to_string()),
            actions: vec!["Next".to_string()],
        }
    }

    /// A store holding one started chat, and that chat's contact id.
    fn chat() -> (State, String) {
        let mut state = State::default();
        let session = super::super::ChatSession::started(
            "contact-1".to_string(),
            "participant-1".to_string(),
            Some("sim-customer".to_string()),
            SystemTime::now() + super::super::CONNECTION_TOKEN_TTL,
        );
        let contact_id = session.contact_id.clone();
        state.register_session("participant-token".to_string(), session);
        (state, contact_id)
    }

    #[test]
    fn showing_a_view_delivers_an_interactive_message_carrying_its_own_token() {
        let (mut state, contact_id) = chat();
        let now = SystemTime::now();
        let shown = state
            .show_view(&contact_id, view(), now)
            .expect("the chat is there, so the view is shown");

        // The item the chat was delivered: an interactive message of the system, carrying the
        // token in the view-resource document.
        let session = state.sessions.get(&contact_id).expect("the session");
        let item = session
            .item(&shown.item_id)
            .expect("the item the view was delivered as");
        assert_eq!(
            item.content_type, INTERACTIVE_MESSAGE_CONTENT_TYPE,
            "expected the interactive message content type, got {:?}",
            item.content_type
        );
        assert_eq!(
            item.participant_role, PARTICIPANT_ROLE_SYSTEM,
            "expected the item to be the system's, got {:?}",
            item.participant_role
        );
        let document: ::serde_json::Value =
            ::serde_json::from_str(item.content.as_deref().unwrap_or_default())
                .expect("the content is a JSON document");
        assert_eq!(
            document["templateType"].as_str(),
            Some(VIEW_RESOURCE_TEMPLATE_TYPE),
            "expected a view-resource template, got {document}"
        );
        assert_eq!(
            document["data"]["content"]["viewId"].as_str(),
            Some(view().arn.as_str()),
            "expected the message to name the view by its ARN, got {document}"
        );
        assert_eq!(
            document["data"]["content"]["viewVersion"].as_i64(),
            Some(i64::from(view().version)),
            "expected the message to name the version shown, got {document}"
        );
        assert_eq!(
            document["data"]["content"]["viewToken"].as_str(),
            Some(shown.view_token.as_str()),
            "expected the message to carry the minted token, got {document}"
        );
        // `ViewToken` is `@length` 1..1000, so the token the message carries has to be one.
        let length = shown.view_token.chars().count();
        assert!(
            (1..=1000).contains(&length),
            "expected a token of 1..1000 characters, got {length}"
        );

        // And the token resolves to the view that was shown, on that chat and no other.
        let resolved = state.view_for_token(&shown.view_token, &contact_id);
        assert_eq!(
            resolved.map(|view| view.id.clone()),
            Some(view().id),
            "expected the token to name the view it was minted for, got {resolved:?}"
        );
        assert!(
            state
                .view_for_token(&shown.view_token, "another-contact")
                .is_none(),
            "expected the token to name nothing on another chat"
        );
    }

    #[test]
    fn each_showing_mints_a_token_of_its_own() {
        // The same view shown twice is two tokens, each naming its own showing: a token is a
        // credential for one showing rather than a name for the view.
        let (mut state, contact_id) = chat();
        let now = SystemTime::now();
        let first = state
            .show_view(&contact_id, view(), now)
            .expect("the first showing");
        let second = state
            .show_view(&contact_id, view(), now)
            .expect("the second showing");
        assert_ne!(
            first.view_token, second.view_token,
            "expected two tokens, got {:?} twice",
            first.view_token
        );
        for shown in [&first, &second] {
            assert!(
                state.view_for_token(&shown.view_token, &contact_id).is_some(),
                "expected {:?} to resolve to the view it was minted for",
                shown.view_token
            );
        }
    }

    #[test]
    fn a_chat_this_store_does_not_hold_is_shown_nothing() {
        let (mut state, _) = chat();
        let shown = state.show_view("no-such-contact", view(), SystemTime::now());
        assert!(
            shown.is_none(),
            "expected no view to be shown in a chat that is not there, got {shown:?}"
        );
        assert!(
            state.shown_views.is_empty(),
            "expected nothing written, got {:?}",
            state.shown_views
        );
    }
}
