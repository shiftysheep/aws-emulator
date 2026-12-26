// SPDX-License-Identifier: CC0-1.0

//! The references a contact of an instance carries, and the one projection that reports
//! them.
//!
//! A reference is "well-formed data on a contact, used by agents to complete a contact
//! request" (`Reference`), so it is recorded on the contact itself —
//! [`super::TaskContactRecord`] holds the map its start carried — and is dropped with it.
//! It is reached here rather than from one operation's file for the reason a contact's
//! attributes are ([`super::merged_attributes`]): the operations that address a contact's
//! references name a contact of an instance without saying which kind of start recorded it,
//! so a reader that went to one of the maps would report "no such contact" for a contact the
//! instance does hold.
//!
//! The projection itself is one rule (see [`reference_summary`]): the stored reference's
//! own `Type` picks the `ReferenceSummary` member that describes it, and the map key is the
//! reference's `Name` — the key of `ContactReferences` is a `ReferenceKey`, which is the
//! name the summary reports.

use std::collections::BTreeMap;

use super::InstanceRecord;
use crate::ops::types::{
    AttachmentReference, ContactAnalysisReference, DateReference, EmailMessageReference,
    EmailReference, NumberReference, Reference, ReferenceSummary, StringReference, UrlReference,
    VoicemailAnalysisReference, VoicemailRecordingReference,
};

/// The references a contact that records none carries: the empty set.
///
/// A contact of a channel whose start carries no `References` member at all — a chat, whose
/// `StartChatContact` models none — still EXISTS, so a read of its references answers the
/// empty set rather than "no such contact". It is a `static` so the one lookup below can
/// hand back a borrow of it beside a borrow of a stored map.
static NO_REFERENCES: BTreeMap<String, Reference> = BTreeMap::new();

impl InstanceRecord {
    /// The references the contact `contact_id` of this instance carries, whichever start
    /// recorded it, or `None` for an identifier this instance holds no contact under.
    ///
    /// Over the same contact maps, in the same order, as every other reader of a contact of
    /// an instance ([`InstanceRecord::contact_detail`]), so a read of one contact's
    /// references and a read of the contact itself cannot resolve to different records.
    pub fn contact_references(&self, contact_id: &str) -> Option<&BTreeMap<String, Reference>> {
        if let Some(task) = self.task_contacts.get(contact_id) {
            return Some(&task.references);
        }
        self.chat_contacts
            .get(contact_id)
            .map(|_| &NO_REFERENCES)
    }
}

/// The modelled `ReferenceSummary` the reference `reference`, stored under the name `name`,
/// is reported as — or `None` for a `Type` the model declares no member for.
///
/// "`ReferenceSummary` contains only one non null field between the URL and attachment
/// based on the reference type" (`ReferenceSummary`): the stored `Type` is what picks that
/// member, and each member carries exactly the fields its own shape declares, so a reference
/// of a type whose summary shape has no `Value` reports none and one whose shape has a
/// `Status` and an `Arn` reports what the reference was stored with. Nothing is stood in for
/// a field the stored reference does not carry.
///
/// Pure: it computes the summary and writes nothing.
pub fn reference_summary(name: &str, reference: &Reference) -> Option<ReferenceSummary> {
    let name = Some(name.to_string());
    let value = reference.value.clone();
    let status = reference.status.clone();
    let arn = reference.arn.clone();
    // Every member of `ReferenceType`
    // (`smithy_query(query="shape",shape="ReferenceType")`), each paired with the
    // `ReferenceSummary` member the model declares for it.
    Some(match reference.r#type.as_str() {
        "URL" => ReferenceSummary::Url(UrlReference { name, value }),
        "ATTACHMENT" => ReferenceSummary::Attachment(AttachmentReference {
            name,
            value,
            status,
            arn,
        }),
        "CONTACT_ANALYSIS" => ReferenceSummary::ContactAnalysis(ContactAnalysisReference {
            name,
            value,
            status,
            arn,
            // The analytics a contact's analysis was produced under, and whether it is the
            // redacted copy, are not members of the stored `Reference`, so this service
            // records neither and reports neither.
            analytics_mode: None,
            is_redacted: None,
        }),
        "NUMBER" => ReferenceSummary::Number(NumberReference { name, value }),
        "STRING" => ReferenceSummary::String(StringReference { name, value }),
        "DATE" => ReferenceSummary::Date(DateReference { name, value }),
        "EMAIL" => ReferenceSummary::Email(EmailReference { name, value }),
        // The email-message summaries carry a name and an ARN alone: the message itself is
        // the resource the ARN names, so it has no inline value.
        "EMAIL_MESSAGE" => ReferenceSummary::EmailMessage(EmailMessageReference { name, arn }),
        "EMAIL_MESSAGE_REDACTED" => {
            ReferenceSummary::EmailMessageRedacted(EmailMessageReference { name, arn })
        }
        "EMAIL_MESSAGE_PLAIN_TEXT" => {
            ReferenceSummary::EmailMessagePlainText(EmailMessageReference { name, arn })
        }
        "EMAIL_MESSAGE_PLAIN_TEXT_REDACTED" => {
            ReferenceSummary::EmailMessagePlainTextRedacted(EmailMessageReference { name, arn })
        }
        "VOICEMAIL_RECORDING" => {
            ReferenceSummary::VoicemailRecording(VoicemailRecordingReference {
                name,
                value,
                status,
                arn,
            })
        }
        "VOICEMAIL_RECORDING_REDACTED" => {
            ReferenceSummary::VoicemailRecordingRedacted(VoicemailRecordingReference {
                name,
                value,
                status,
                arn,
            })
        }
        "VOICEMAIL_ANALYSIS" => ReferenceSummary::VoicemailAnalysis(VoicemailAnalysisReference {
            name,
            value,
            status,
            arn,
        }),
        "VOICEMAIL_ANALYSIS_REDACTED" => {
            ReferenceSummary::VoicemailAnalysisRedacted(VoicemailAnalysisReference {
                name,
                value,
                status,
                arn,
            })
        }
        // A type the model declares no summary member for is reported by no summary at all,
        // rather than under a member that describes something else. The modelled enum is
        // applied at the request boundary, so a stored reference carries one of the members
        // above.
        _ => return None,
    })
}
