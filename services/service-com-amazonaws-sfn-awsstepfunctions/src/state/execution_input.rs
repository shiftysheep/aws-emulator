// SPDX-License-Identifier: CC0-1.0

//! What a caller submits as an execution INPUT, and what a refusal about one says.
//!
//! One concern, held in one file: the two starts and the single-state test each take a
//! JSON document from the request ("The string that contains the JSON input data"), and
//! each of them refuses a value that is not one in the same words — so the reading of
//! what makes an input no document at all lives here rather than three times over.

/// What `InvalidExecutionInput` quotes for an execution input that carries NO content at
/// all ([`resource_error_message`] states it after
/// [`INVALID_STATE_MACHINE_EXECUTION_INPUT`]).
///
/// RECORDED text, and the WHOLE of what is quoted: an input of no characters, or of
/// nothing but whitespace, carries no document for a diagnostic to name a position in —
/// nothing stopped parsing, because there was nothing to parse — so the service states
/// that the value is no execution input rather than quoting a reading of it, and nothing
/// of the request reaches the caller through this refusal. An input that DOES carry a
/// document and fails to parse is quoted as the reading of that document
/// ([`json_parse_diagnostic`]), which names where the parse stopped and what was expected
/// there.
pub const INVALID_EXECUTION_INPUT: &str = "Invalid execution input.";

/// Whether `input` carries no document at all: an empty string, or one of nothing but
/// whitespace.
///
/// The ONE reading of that condition, so every operation a caller submits an execution
/// input to refuses it in the same words ([`INVALID_EXECUTION_INPUT`]). An input a
/// request does not carry AT ALL is a different thing and is not this: the member is
/// optional, and an execution started without it runs on the empty JSON object, which is
/// what each of those operations defaults it to.
#[must_use]
pub fn carries_no_document(input: &str) -> bool {
    input.trim().is_empty()
}
