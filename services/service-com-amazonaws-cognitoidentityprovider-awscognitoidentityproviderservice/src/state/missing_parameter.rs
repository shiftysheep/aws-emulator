// SPDX-License-Identifier: CC0-1.0

//! The sentence this service refuses a request that left out a parameter one of
//! its operations requires.
//!
//! Amazon Cognito words that refusal the same way wherever the missing value is
//! stated — a member of the request, an `AuthParameters` entry a sign-in flow
//! requires, a `ChallengeResponses` entry a challenge requires — so the rule
//! lives in one place and every operation that reports it reads it from here
//! rather than wording its own.
//!
//! Which of the sentences here a request earns follows from WHAT it left out:
//! a member it did not send at all is reported by the service's own request
//! validation ([`null_member_message`]), a container it sent EMPTY is reported
//! for the parameters it holds none of, and only a container that holds entries
//! can have one of them named ([`missing_required_parameter_message`]) — so a
//! caller is told whether to add the member, its contents, or one key of it.

/// What this service's `InvalidParameterException` says for a parameter one of
/// its operations requires and the request did not carry: fixed text whose only
/// variable part is the NAME of the parameter the caller has to add.
///
/// Nothing else of the request is quoted back — not the operation, not the flow
/// or challenge the parameter belongs to, not the values the request did carry —
/// because the name is the one thing that tells the caller what to send.
#[must_use]
pub fn missing_required_parameter_message(parameter: &str) -> String {
    format!("Missing required parameter {parameter}")
}

/// The member a sign-in request carries its flow's parameters in, as the
/// service's own validation of the REQUEST SHAPE names it: the member spelled
/// the way the wire spells it, which is how a validation finding names the
/// position of the value it is about (`InitiateAuth.AuthParameters`,
/// `AdminInitiateAuth.AuthParameters` in this service's model).
pub const AUTH_PARAMETERS_MEMBER: &str = "authParameters";

/// What this service's `InvalidParameterException` says for a request that left
/// a member the operation requires out ALTOGETHER, rather than leaving an entry
/// out of a container it did send: the service's request validation reports the
/// member it found nothing at.
///
/// Fixed text whose only variable part is the member, named as the wire spells
/// it. A request that carries the member and leaves an ENTRY of it out is a
/// different finding and gets the sentence that names the entry
/// ([`missing_required_parameter_message`]), so a caller is told whether it has
/// to add a key or the container itself.
#[must_use]
pub fn null_member_message(member: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: Member \
         must not be null"
    )
}

/// What a sign-in is refused with when it carries its `AuthParameters` member
/// EMPTY: the container was sent and holds no parameter at all, so no entry of
/// it can be named and the refusal names the parameters themselves.
///
/// The envelope of [`missing_required_parameter_message`] with the member named
/// in words and the sentence terminated, which is how Amazon Cognito words this
/// one: fixed text, quoting nothing of the request.
pub const MISSING_AUTH_PARAMETERS_MESSAGE: &str = "Missing required parameter auth parameters.";

/// What a sign-in request's `AuthParameters` left out, where the request carries
/// no parameter of its flow at all ([`absent_auth_parameters`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbsentAuthParameters {
    /// The member itself was never sent, so there is no container to read a
    /// parameter out of.
    Member,
    /// The member was sent EMPTY: the container is there and holds no parameter.
    Entries,
}

impl AbsentAuthParameters {
    /// The sentence this finding is reported with, which is the same one
    /// whichever sign-in operation the request was made to: the requirement is
    /// the FLOW's, so a request leaving the same thing out is refused
    /// identically for an administrator and for the user itself.
    #[must_use]
    pub fn message(self) -> String {
        match self {
            Self::Member => null_member_message(AUTH_PARAMETERS_MEMBER),
            Self::Entries => MISSING_AUTH_PARAMETERS_MESSAGE.to_string(),
        }
    }
}

/// The finding the `AuthParameters` map `stated` earns, or `None` for a map that
/// carries parameters — whose individual entries each flow then reads for the
/// ones it requires, reporting an absent one by name
/// ([`missing_required_parameter_message`]).
///
/// A pure reading of the request: nothing of the pool or the app client decides
/// it, because the shape of the request is not theirs to decide.
#[must_use]
pub fn absent_auth_parameters(
    stated: Option<&::std::collections::HashMap<String, String>>,
) -> Option<AbsentAuthParameters> {
    match stated {
        None => Some(AbsentAuthParameters::Member),
        Some(stated) if stated.is_empty() => Some(AbsentAuthParameters::Entries),
        Some(_) => None,
    }
}
