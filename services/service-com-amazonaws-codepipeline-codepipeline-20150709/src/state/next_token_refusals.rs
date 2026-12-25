// SPDX-License-Identifier: CC0-1.0

//! How each paginated operation of this service words `InvalidNextTokenException`.
//!
//! The error CODE is one: a `nextToken` no listing issued — syntactic garbage, or a
//! cursor another listing of another collection issued — is refused HTTP 400
//! `InvalidNextTokenException` by every operation that takes one. The SENTENCE is not:
//! this service words that one error class differently per operation, so the wording is
//! a property of the operation that refused the cursor rather than of the service, and
//! the refusals are built from the functions below rather than from one shared
//! formatter — which is what keeps two operations from being worded alike because they
//! happen to share a code path.
//!
//! A client that classifies a page-token failure by its text (to restart paging from
//! the first page) reads these bytes, so each one is reproduced as the operation emits
//! it: the fixed text exactly, and the one variable part — where there is one — taken
//! from the request.

/// The wording the EXECUTION-HISTORY listings refuse a cursor with:
/// `ListActionExecutions`, `ListPipelineExecutions` and `ListRuleExecutions`.
///
/// Two sentences: the statement, carrying the rejected token quoted back so a paginating
/// client can log WHICH cursor it lost, and the remediation the caller is told to act on
/// (ask for the first page again). `token` is whatever the request carried — the base64
/// cursor of another pipeline's listing, or a raw string that is no cursor at all — and
/// it is the sentence's only variable part.
pub fn execution_history_invalid_next_token_message(token: &str) -> String {
    format!(
        "The nextToken value '{token}' is not valid. Specify a valid nextToken value, \
         and then try again."
    )
}

/// The wording `ListPipelines` refuses a cursor with: one sentence, quoting the rejected
/// token back and stating nothing further.
///
/// `ListWebhooks` carries it too. Its own sentence is not established — nothing records
/// what that operation answers — so it keeps the wording it was already refusing with
/// rather than being moved onto another operation's text on a guess.
pub fn quoted_next_token_message(token: &str) -> String {
    format!("The next token '{token}' is not valid.")
}

/// The wording the CATALOG and TAG listings refuse a cursor with: `ListActionTypes` and
/// `ListTagsForResource`.
///
/// Invariant text — this one interpolates NOTHING. The refusal states that the token
/// presented is not one the service issued and quotes no value, so a caller comparing
/// error payloads against a golden file reads the same bytes whatever cursor it sent.
pub const PROVIDED_NEXT_TOKEN_INVALID_MESSAGE: &str = "The provided next token is invalid.";
