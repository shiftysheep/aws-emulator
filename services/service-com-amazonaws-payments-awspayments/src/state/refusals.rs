// SPDX-License-Identifier: CC0-1.0

//! The wording this service states its failures in.
//!
//! One place for the texts more than one handler states, so six operations cannot
//! word the same failure six ways. Each constant names the modelled member it fills
//! and quotes the model for its text; a text only one operation states stays in that
//! operation's own file.

use crate::ops::types::{ValidationException, ValidationExceptionField};
use crate::state::pagination::InvalidPaginationToken;

/// `InternalServerException$message` — what the service says when it cannot reach
/// its own store.
///
/// The model documents `InternalServerException` as "the request processing failed
/// because of an unknown error, exception, or failure. Retry your request", which is
/// exactly this case: the engine the operation was built from does not hold this
/// service's state, so there is nothing to report and retrying is all the caller can
/// do.
pub const STORE_UNREACHABLE: &str =
    "The request processing failed because of an unknown error, exception, or failure. Retry your request.";

/// `ResourceNotFoundException$message` — what the service says when nothing on the
/// account matches the identifier the request named.
///
/// The model documents the error as "the requested resource couldn't be found.
/// Verify that the resource ID is correct"; the resource the caller asked for is
/// named in the modelled `resourceId` and `resourceType` members beside it, which is
/// what those members are for.
pub const RESOURCE_NOT_FOUND: &str =
    "The requested resource couldn't be found. Verify that the resource ID is correct.";

/// `ResourceNotFoundException$resourceType` for a payment instrument — the resource
/// type the service's own ARNs name it by
/// (`arn:…:payments::…:payment-instrument:…`).
pub const PAYMENT_INSTRUMENT_RESOURCE_TYPE: &str = "payment-instrument";

/// `ResourceNotFoundException$resourceType` for an invoice or a credit memo.
pub const FINANCIAL_RECORD_RESOURCE_TYPE: &str = "financial-record";

/// `ValidationExceptionReason$FIELD_VALIDATION_FAILED` — "one or more members failed
/// validation. `fieldList` names them."
pub const REASON_FIELD_VALIDATION_FAILED: &str = "FIELD_VALIDATION_FAILED";

/// `AccessDeniedExceptionReason$NOT_AUTHORIZED` — "your IAM policies don't allow this
/// action", which is the reason every refusal of this service's authorization gate
/// carries.
pub const REASON_NOT_AUTHORIZED: &str = "NOT_AUTHORIZED";

/// `ValidationException$message` for a request whose own members broke the constraints the
/// MODEL declares of them: how MANY of them did, and nothing else.
///
/// The detail of each one belongs to `fieldList` — "the request members that failed
/// validation. This member is populated when `reason` is `FIELD_VALIDATION_FAILED`" —
/// so no member name and no submitted value appears in the message.
///
/// The count word is PARENTHESISED here whatever the count, which is how the layer that
/// checks a request against the model's own constraints words it; a refusal this service's
/// OWN check of a member states opens with the same sentence inflected
/// ([`validation_errors_counted`]), as AWS's validation envelope words it. The two layers
/// each word their own refusal, and the text of each is the tree's
/// ([`service_common::validation_message`]) rather than spelled here.
pub fn validation_errors_detected(members: usize) -> String {
    ::service_common::validation_message::validation_error_count_with_fixed_plural(members)
}

/// `ValidationException$message` for the members THIS SERVICE'S OWN check refused: the same
/// count, with the count word agreeing in number — the sentence every AWS validation refusal
/// opens with, taken from the tree's single home for it
/// ([`service_common::validation_message::validation_error_count`]).
///
/// The empty string for no failed member is unreachable: a refusal is stated only for the
/// members that failed, and it names at least one.
pub fn validation_errors_counted(members: usize) -> String {
    ::service_common::validation_message::validation_error_count(members).unwrap_or_default()
}

/// `ValidationException` for the members that broke a constraint the MODEL declares: the
/// count in the message, the modelled reason, and one `fieldList` entry per member.
///
/// `fields` is `(the member's path from the request root, the requirement it failed)`,
/// which is what `ValidationExceptionField` carries — "the name of the request member
/// that failed validation" and "a description of why this member failed validation".
pub fn field_validation_failed(fields: &[(String, String)]) -> ValidationException {
    members_failing(validation_errors_detected(fields.len()), fields)
}

/// `ValidationException` for the members THIS SERVICE'S OWN check of what a value has to BE
/// refused — the same entries, under that layer's own count sentence
/// ([`validation_errors_counted`]).
pub fn members_failing_their_own_rule(fields: &[(String, String)]) -> ValidationException {
    members_failing(validation_errors_counted(fields.len()), fields)
}

/// The one body behind both: `message`, the modelled reason, and one entry per member, so the
/// two layers' refusals differ in nothing but the sentence each opens with.
fn members_failing(message: String, fields: &[(String, String)]) -> ValidationException {
    ValidationException {
        message,
        reason: REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(
            fields
                .iter()
                .map(|(name, requirement)| ValidationExceptionField {
                    name: name.clone(),
                    message: requirement.clone(),
                })
                .collect(),
        ),
    }
}

/// `ValidationException` for a `nextToken` a listing cannot resume from — the one
/// assembly behind every paginated operation's refusal of such a token.
///
/// The three paginated operations state this refusal identically, so it is assembled
/// here beside the sibling `ValidationException` the handlers share
/// ([`field_validation_failed`]) rather than once per handler; the only part that
/// differs between them is the per-operation error enum each wraps it in, which stays
/// in each handler's own file. The texts themselves stay beside the pagination layer
/// that decides the refusal ([`InvalidPaginationToken::MESSAGE`] and
/// [`InvalidPaginationToken::REASON`]), and the argument is that layer's own verdict,
/// so the refusal cannot be stated for a token nothing refused. The verdict carries no
/// detail of its own and nothing of it is read: which part of a token a caller built
/// was unusable is never quoted back.
///
/// `fieldList` is left absent: the model populates it "when `reason` is
/// `FIELD_VALIDATION_FAILED`", and this reason is not that one — no request member
/// broke a constraint, the position the token names is simply not one this listing
/// offered.
pub fn invalid_pagination_token(_refused: InvalidPaginationToken) -> ValidationException {
    ValidationException {
        message: InvalidPaginationToken::MESSAGE.to_string(),
        reason: InvalidPaginationToken::REASON.to_string(),
        field_list: None,
    }
}

/// `ValidationExceptionField$message` for a member carrying a value outside the set
/// the enum the model types it as declares.
///
/// `declared` is that enum's members, in the order the model declares them; the SET is
/// listed in the order this service's front door walks its table of those values
/// ([`service_common::validation_message::hashed_enum_order`]), and the sentence is the
/// framework's own ([`service_common::validation_message::requirement`]) — so a refusal a
/// handler words and one the request gate words state one wording and one order.
pub fn enum_value_set<T: ::std::fmt::Display>(declared: &[T]) -> String {
    let values: Vec<String> = declared
        .iter()
        .map(::std::string::ToString::to_string)
        .collect();
    ::service_common::validation_message::requirement(
        ::smithy_server_runtime::ViolationKind::EnumValue(
            ::service_common::validation_message::hashed_enum_order(&values)
                .into_iter()
                .map(str::to_string)
                .collect(),
        ),
    )
}

/// `ValidationExceptionField$message` on each of a set of mutually exclusive members when a
/// request sets more than one of them, or none.
///
/// Both `GetFinancialRecord` and the `FinancialRecordKey` union state the same rule:
/// "specify exactly one member: the ID that Amazon Web Services Payments issued, in
/// `identifier`, or the invoice ID that Amazon Web Services Invoicing issued, in
/// `invoiceIdentifier`. If you specify both or neither, the request fails with
/// `ValidationException`." The rule is about ALL of them together, so each one's entry
/// states it, naming every member the rule is about — and nothing of what the request
/// carried.
///
/// `members` is those members, in the order the model declares them: the two identifier
/// members of a request ([`crate::ops::get_financial_record`]), or the alternatives a UNION
/// declares, which the request gate reads off that union's own schema
/// ([`crate::service::union_arity`]). So the half of the rule a body spells as two members of
/// a request and the half it spells inside a union state ONE sentence, and a union of any
/// arity states it over its own alternatives.
pub fn exactly_one_of(members: &[&str]) -> String {
    format!("Exactly one of {} must be set", any_one_of(members))
}

/// `a`, `a or b`, `a, b or c`: how a sentence names the alternatives of a rule.
fn any_one_of(members: &[&str]) -> String {
    match members.split_last() {
        None => String::new(),
        Some((last, [])) => (*last).to_string(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    }
}

/// `ValidationExceptionField$message` for a member that names one of this service's
/// resources by EITHER its ARN or its bare id — the whole requirement of such a member in
/// one sentence, naming what the value has to be.
///
/// `resource` is the resource the member addresses, as this service's own ARNs name it
/// with its words separated ([`crate::service::validation`] reads it off the member's
/// modelled expression). Such a member's constraints — that it be present, that it be
/// within its length bounds, and that it match the ARN-or-id expression — are one rule
/// about one value, so the sentence states that rule rather than whichever half of it a
/// particular value happened to break.
pub fn valid_arn_or_id(resource: &str) -> String {
    format!("Member must be a valid {resource} ARN or id")
}

/// `GetFinancialRecordRequest$identifier` / `FinancialRecordKey$identifier`, as a
/// `ValidationExceptionField$name` names it.
pub const IDENTIFIER_MEMBER: &str = "identifier";

/// `GetFinancialRecordRequest$invoiceIdentifier` /
/// `FinancialRecordKey$invoiceIdentifier`, as a `ValidationExceptionField$name`
/// names it.
pub const INVOICE_IDENTIFIER_MEMBER: &str = "invoiceIdentifier";
