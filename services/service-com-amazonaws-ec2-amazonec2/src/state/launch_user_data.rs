// SPDX-License-Identifier: CC0-1.0

//! What every request member that carries a launch's USER DATA is held to.
//!
//! Two rules, and two readings of them, because the members do not all carry the same
//! contract:
//!
//! * the SIZE is every such member's: "user data is limited to 16 KB"
//!   (`RequestLaunchTemplateData$UserData`, `RequestSpotLaunchSpecification$UserData`), which
//!   is [`super::MAX_USER_DATA_BYTES`] and what [`refuse_oversized_user_data`] holds a value
//!   to. The model declares no `@length` on any of them, so a handler is the only place the
//!   ceiling can exist, and it is asked of every launch path of this crate;
//! * the FORM is the LAUNCH TEMPLATE's: "the user data to make available to the instance. YOU
//!   MUST PROVIDE BASE64-ENCODED TEXT" (`RequestLaunchTemplateData$UserData`), so a template
//!   that would store text the base64 codec cannot read is refused outright
//!   ([`refuse_unusable_user_data`]) rather than kept for a launch that could never decode it.
//!   Both creates of a launch template take that reading, which is the one EC2 is recorded
//!   answering for a template.
//!
//! The member targets a plain string in the model, so the framework's own blob reader
//! ([`super::blob_parameter_is_readable`] is what it decides readability with) never sees it
//! and this is the only place either rule can be held to.

use crate::scaffolded::Scaffolded;

/// EC2's error code for user data that is not the base64 text the member carries: the API's
/// own code for a malformed `UserData`, which is a different fault from a value outside a
/// parameter's range — what is wrong is the ENCODING the member is documented to be in.
pub const INVALID_USER_DATA_MALFORMED: &str = "InvalidUserData.Malformed";

/// The sentence EC2 answers [`INVALID_USER_DATA_MALFORMED`] with.
///
/// FIXED text end to end: it states the condition and echoes no part of the value — user data
/// is `@sensitive` on every member that carries it, so none of it is stated back.
pub const INVALID_USER_DATA_MALFORMED_MESSAGE: &str = "Invalid BASE64 encoding of user data.";

/// Refuse `user_data` when it is longer than the documented ceiling, and answer `Ok(())`
/// otherwise — the ONE reading of that ceiling, so every launch path of this crate refuses the
/// same oversized value with the same words.
///
/// `None`, and a member carrying no text at all, carry nothing to bound.
pub fn refuse_oversized_user_data<E>(user_data: Option<&str>) -> Result<(), Scaffolded<E>> {
    let Some(user_data) = user_data.filter(|text| !text.is_empty()) else {
        return Ok(());
    };
    if user_data.len() > super::MAX_USER_DATA_BYTES {
        return Err(Scaffolded::invalid_parameter_value(format!(
            "User data accepts at most {} bytes",
            super::MAX_USER_DATA_BYTES
        )));
    }
    Ok(())
}

/// Refuse `user_data` when it is not user data a LAUNCH TEMPLATE may store: over the ceiling
/// above, or text the base64 codec cannot read.
///
/// The ceiling is asked FIRST, so an over-long value is told about its length rather than
/// about its encoding. A member carrying no text at all is not refused: a template that names
/// no user data makes no claim about its form, and what a parameter carrying no text means is
/// the launch-template path's own reading of it
/// ([`super::specified_launch_template_data`]).
pub fn refuse_unusable_user_data<E>(user_data: Option<&str>) -> Result<(), Scaffolded<E>> {
    refuse_oversized_user_data(user_data)?;
    let Some(user_data) = user_data.filter(|text| !text.is_empty()) else {
        return Ok(());
    };
    if !super::blob_parameter_is_readable(user_data) {
        return Err(Scaffolded::service_error(
            INVALID_USER_DATA_MALFORMED,
            400,
            INVALID_USER_DATA_MALFORMED_MESSAGE,
        ));
    }
    Ok(())
}
