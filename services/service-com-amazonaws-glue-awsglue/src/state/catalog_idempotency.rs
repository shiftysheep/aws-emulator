// SPDX-License-Identifier: CC0-1.0

//! What one `ClientToken` of the business-metadata catalog's writes stands for.
//!
//! # The rule
//!
//! `ClientToken` is "a unique, case-sensitive identifier that you provide to ensure the
//! idempotency of the request" and carries `@idempotencyToken`, so it names ONE request. A
//! second request carrying a token this catalog has already served is therefore one of two
//! things, and the two are answered differently:
//!
//! * the REPLAY of that request — the same operation and the same values — which is answered
//!   with the answer the first delivery was served with; or
//! * a DIFFERENT request under an identifier that already names one, which is refused, leaving
//!   what is stored exactly as it is.
//!
//! What a REPLAY leaves behind follows what the write it replays DOES to the record it lands on.
//! A write whose record carries the instant it was last written at — the asset's put, the asset
//! update and the form type put, each of which reports that instant in the answer a replay is
//! owed — writes nothing at all on a replay, so that instant does not move even where another
//! write has landed on the record since. A write onto a named slot whose record carries nothing
//! stamped per call — the attachment write, last-wins by its own documentation — applies its
//! content again, so two deliveries of one request leave exactly what one delivery leaves
//! (`src/ops/put_attachment.rs`).
//!
//! # Why the ledger is not the record
//!
//! The answer a replay is owed is the FIRST answer, which the record the write landed on no
//! longer holds once another write has landed on it: a put, an intervening put under another
//! token, and then the replay of the first must still report the first put's own answer and
//! leave the intervening one's record standing. So what a token stands for is kept here,
//! against the token, rather than on the resource.
//!
//! # What it holds
//!
//! Per token, the FINGERPRINT of the request it was served for — the operation and every value
//! that request set, mixed by this tree's one stable derivation
//! (`service_common::stable_hex_id`), so two requests fingerprint alike exactly when they ask
//! for the same thing — and the answer that request was served with, as the record it was read
//! off. The fingerprint is an OPAQUE digest and nothing authenticates on it.
//!
//! The ledger is resident memory reachable by any caller, so it is bounded
//! ([`MAX_SERVED_CLIENT_TOKENS`]): past the ceiling the OLDEST token served is forgotten first,
//! so the retries a client is in the middle of are the ones still honoured.

use std::collections::{BTreeMap, VecDeque};

use super::*;

/// The request shapes this module fingerprints. Named here rather than reached through the
/// glob above, which does not carry them: the two the overlay model declares are reached
/// through the module that declares them.
use crate::ops::types::PutFormTypeInput;
use crate::service::types_local::{PutAssetInput, PutAttachmentInput};

/// The most tokens one store remembers having served a write under.
///
/// CHOSEN, not documented: Glue publishes no lifetime and no ceiling for an idempotency token,
/// so this is the emulator's own bound — large enough that every retry a client is making still
/// resolves, and small enough that one long-running process holds a bounded number of them. The
/// same ceiling the continuation tokens of this service's listings are held under
/// ([`MAX_ISSUED_PAGE_TOKENS`]), which is the same kind of bookkeeping.
pub const MAX_SERVED_CLIENT_TOKENS: usize = MAX_ISSUED_PAGE_TOKENS;

/// What separates the parts of one fingerprinted request, so a value carrying it cannot be read
/// as two values.
const REQUEST_FIELD_SEPARATOR: char = '\u{1f}';

/// The answer one tokened write was served with, as the record it was read off — so a replay
/// reports exactly what the first request reported.
#[derive(Debug, Clone)]
pub enum IdempotentAnswer {
    /// The asset a `PutAsset` stored or an `UpdateAsset` wrote.
    Asset(Box<AssetEntry>),
    /// The attachment a `PutAttachment` stored, on the asset and under the name that write
    /// addressed.
    Attachment(Box<AssetAttachment>),
    /// The form type a `PutFormType` stored.
    FormType(Box<FormTypeEntry>),
}

/// One write this catalog served under a `ClientToken`.
#[derive(Debug, Clone)]
pub struct IdempotentWrite {
    /// The fingerprint of the request the token was served for ([`request_fingerprint`]).
    pub request: String,
    /// The answer that request was served with.
    pub answer: IdempotentAnswer,
}

/// The writes one store has served under a `ClientToken`, keyed by the token.
///
/// The queue is the order they were served in, which is what [`MAX_SERVED_CLIENT_TOKENS`] drops
/// from.
#[derive(Debug, Default)]
pub struct IdempotentWrites {
    /// What each token served stands for.
    served: BTreeMap<String, IdempotentWrite>,
    /// The tokens in the order they were served, oldest first.
    order: VecDeque<String>,
}

impl IdempotentWrites {
    /// What `token` stands for, or `None` for a token this store has not served a write under
    /// — one a client is using for the first time, and one the ceiling has forgotten.
    pub fn served(&self, token: &str) -> Option<&IdempotentWrite> {
        self.served.get(token)
    }

    /// Record that `token` was served for the request `request` fingerprints, answered with
    /// `answer`.
    ///
    /// A token already recorded keeps its place in the order and its record is replaced, which
    /// is what an update of the same resource under the same token leaves behind; past the
    /// ceiling the oldest token is forgotten first.
    pub fn record(&mut self, token: &str, request: String, answer: IdempotentAnswer) {
        if self
            .served
            .insert(token.to_string(), IdempotentWrite { request, answer })
            .is_none()
        {
            self.order.push_back(token.to_string());
        }
        while self.order.len() > MAX_SERVED_CLIENT_TOKENS {
            match self.order.pop_front() {
                Some(oldest) => {
                    self.served.remove(&oldest);
                }
                None => break,
            }
        }
    }

    /// How many tokens this store currently remembers, which is what
    /// [`MAX_SERVED_CLIENT_TOKENS`] bounds.
    #[must_use]
    pub fn remembered(&self) -> usize {
        self.served.len()
    }
}

/// The fingerprint of one request: `fields` — the operation and every value that request SETS —
/// mixed into this tree's one stable derivation (`service_common::stable_hex_id`).
///
/// Two requests fingerprint alike exactly when they carry the same fields, so this is what tells
/// the replay of a request from a different request under the same token. An OPAQUE digest, not
/// an unguessable one: nothing authenticates on it.
fn request_fingerprint(fields: &[String]) -> String {
    let borrowed: Vec<&str> = fields.iter().map(String::as_str).collect();
    ::service_common::stable_hex_id(&borrowed)
}

/// How an OPTIONAL value is fingerprinted: a value the request omitted and one it sent as the
/// empty string are different requests, so the two cannot render alike.
fn optional_field(value: Option<&str>) -> String {
    match value {
        Some(value) => format!("1{REQUEST_FIELD_SEPARATOR}{value}"),
        None => "0".to_string(),
    }
}

/// The fingerprint of a `PutAsset`: the asset it addresses and every member that put SETS — the
/// asset type it resolved to `asset_type_id`, the name, the description and the whole set of
/// forms it built, each by name, form type and content.
pub fn put_asset_fingerprint(
    input: &PutAssetInput,
    asset_type_id: &str,
    forms: &BTreeMap<String, AssetFormEntry>,
) -> String {
    let mut fields = vec![
        "PutAsset".to_string(),
        input.identifier.clone(),
        asset_type_id.to_string(),
        input.name.clone(),
        optional_field(input.description.as_deref()),
        forms.len().to_string(),
    ];
    for (form_name, form) in forms {
        fields.push(form_name.clone());
        fields.push(optional_field(form.form_type_id.as_deref()));
        fields.push(optional_field(form.content.as_deref()));
    }
    request_fingerprint(&fields)
}

/// The fingerprint of an `UpdateAsset`: the asset it addresses and the two members it may name,
/// each as named or omitted — "only the fields that you provide are updated", so a request that
/// names one member and one that names both are different requests.
pub fn update_asset_fingerprint(input: &UpdateAssetInput) -> String {
    request_fingerprint(&[
        "UpdateAsset".to_string(),
        input.identifier.clone(),
        optional_field(input.name.as_deref()),
        optional_field(input.description.as_deref()),
    ])
}

/// The fingerprint of a `PutAttachment`: the asset and the name it addresses, the target inside
/// an iterable form where it names one, and the form type and content it attaches.
pub fn put_attachment_fingerprint(input: &PutAttachmentInput, form_type_id: &str) -> String {
    request_fingerprint(&[
        "PutAttachment".to_string(),
        input.asset_identifier.clone(),
        optional_field(input.iterable_form_name.as_deref()),
        optional_field(input.item_identifier.as_deref()),
        input.attachment_name.clone(),
        form_type_id.to_string(),
        input.content.clone(),
    ])
}

/// The fingerprint of a `PutFormType`: the name it is keyed by and the schema it stores, which
/// are the two members that write sets.
pub fn put_form_type_fingerprint(input: &PutFormTypeInput) -> String {
    request_fingerprint(&[
        "PutFormType".to_string(),
        input.name.clone(),
        input.schema.clone(),
    ])
}

/// The message this catalog refuses a `ClientToken` reused for a DIFFERENT request with: the
/// value of that refusal's `Message`.
///
/// RECORDED constant, and the whole sentence: it states that the request is not the one the
/// token was served for and carries nothing of either request — neither the token nor the member
/// that differs — so one wording answers every reuse.
pub const NOT_FULLY_IDENTICAL_REQUEST: &str = "Not fully identical request";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a token stands for the request it was served for — the same request fingerprints
    /// alike and a request differing in any one value does not — over every member class these
    /// writes carry: a required value, an omitted optional, an optional sent as the empty
    /// string, and a collection's entries.
    #[test]
    fn a_request_fingerprints_alike_exactly_when_it_asks_for_the_same_thing() {
        let form = |form_type: Option<&str>, content: Option<&str>| AssetFormEntry {
            form_type_id: form_type.map(str::to_string),
            content: content.map(str::to_string),
        };
        let forms = |entries: &[(&str, AssetFormEntry)]| {
            entries
                .iter()
                .map(|(name, form)| ((*name).to_string(), form.clone()))
                .collect::<BTreeMap<String, AssetFormEntry>>()
        };
        let put = |identifier: &str, name: &str, description: Option<&str>| PutAssetInput {
            identifier: identifier.to_string(),
            name: name.to_string(),
            description: description.map(str::to_string),
            ..PutAssetInput::default()
        };

        let base = put("asset-1", "Ledger", Some("owned by finance"));
        let base_forms = forms(&[("Details", form(Some("OrderForm"), Some("{\"a\":1}")))]);
        let fingerprint = put_asset_fingerprint(&base, "catalog::Table", &base_forms);

        // One row of the table: the case it stands for, the request, the asset type it
        // resolved to, the forms it built, and whether it is the same request as the one the
        // token was served for.
        struct Row {
            case: &'static str,
            request: PutAssetInput,
            asset_type: &'static str,
            forms: BTreeMap<String, AssetFormEntry>,
            same: bool,
        }

        let rows: Vec<Row> = vec![
            Row {
                case: "the same request again",
                request: put("asset-1", "Ledger", Some("owned by finance")),
                asset_type: "catalog::Table",
                forms: base_forms.clone(),
                same: true,
            },
            Row {
                case: "another identifier",
                request: put("asset-2", "Ledger", Some("owned by finance")),
                asset_type: "catalog::Table",
                forms: base_forms.clone(),
                same: false,
            },
            Row {
                case: "another name",
                request: put("asset-1", "Renamed", Some("owned by finance")),
                asset_type: "catalog::Table",
                forms: base_forms.clone(),
                same: false,
            },
            Row {
                case: "no description at all",
                request: put("asset-1", "Ledger", None),
                asset_type: "catalog::Table",
                forms: base_forms.clone(),
                same: false,
            },
            Row {
                case: "an empty description",
                request: put("asset-1", "Ledger", Some("")),
                asset_type: "catalog::Table",
                forms: base_forms.clone(),
                same: false,
            },
            Row {
                case: "another asset type",
                request: put("asset-1", "Ledger", Some("owned by finance")),
                asset_type: "catalog::ReferenceLink",
                forms: base_forms.clone(),
                same: false,
            },
            Row {
                case: "another form content",
                request: put("asset-1", "Ledger", Some("owned by finance")),
                asset_type: "catalog::Table",
                forms: forms(&[("Details", form(Some("OrderForm"), Some("{\"a\":2}")))]),
                same: false,
            },
            Row {
                case: "another form name",
                request: put("asset-1", "Ledger", Some("owned by finance")),
                asset_type: "catalog::Table",
                forms: forms(&[("Audit", form(Some("OrderForm"), Some("{\"a\":1}")))]),
                same: false,
            },
            Row {
                case: "one form more",
                request: put("asset-1", "Ledger", Some("owned by finance")),
                asset_type: "catalog::Table",
                forms: forms(&[
                    ("Details", form(Some("OrderForm"), Some("{\"a\":1}"))),
                    ("Audit", form(Some("AuditForm"), Some("{\"a\":1}"))),
                ]),
                same: false,
            },
            Row {
                case: "no forms at all",
                request: put("asset-1", "Ledger", Some("owned by finance")),
                asset_type: "catalog::Table",
                forms: BTreeMap::new(),
                same: false,
            },
        ];

        for row in &rows {
            let other = put_asset_fingerprint(&row.request, row.asset_type, &row.forms);
            assert_eq!(
                other == fingerprint,
                row.same,
                "case {:?}: expected the same request {}, got {other} against {fingerprint}",
                row.case,
                row.same
            );
        }
    }

    /// RULE: the ledger answers what a token stands for, remembers no more than its ceiling,
    /// and forgets the oldest token first.
    #[test]
    fn the_ledger_remembers_the_most_recent_tokens_up_to_its_ceiling() {
        let mut ledger = IdempotentWrites::default();
        let answer = |name: &str| {
            IdempotentAnswer::FormType(Box::new(FormTypeEntry::new(
                name.to_string(),
                "structure S {}".to_string(),
                ::std::time::SystemTime::UNIX_EPOCH,
            )))
        };

        ledger.record("token-one", "fingerprint-one".to_string(), answer("One"));
        assert_eq!(
            ledger.served("token-one").map(|write| write.request.clone()),
            Some("fingerprint-one".to_string()),
            "case one token: the ledger must answer what the token stands for"
        );
        assert!(
            ledger.served("token-two").is_none(),
            "case an unserved token: the ledger must answer nothing for it"
        );

        // Past the ceiling the oldest token is forgotten and the newest is remembered.
        for index in 0..MAX_SERVED_CLIENT_TOKENS {
            ledger.record(
                &format!("filler-{index}"),
                format!("fingerprint-{index}"),
                answer("Filler"),
            );
        }
        assert_eq!(
            ledger.remembered(),
            MAX_SERVED_CLIENT_TOKENS,
            "case past the ceiling: the ledger must hold no more than its ceiling"
        );
        assert!(
            ledger.served("token-one").is_none(),
            "case past the ceiling: the oldest token must be forgotten first"
        );
        assert!(
            ledger
                .served(&format!("filler-{}", MAX_SERVED_CLIENT_TOKENS - 1))
                .is_some(),
            "case past the ceiling: the newest token must still be remembered"
        );
    }
}
