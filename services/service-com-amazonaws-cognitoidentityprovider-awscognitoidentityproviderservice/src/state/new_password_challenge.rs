// SPDX-License-Identifier: CC0-1.0

//! Answering the `NEW_PASSWORD_REQUIRED` challenge: the ONE place the password a
//! user chooses for that challenge, and the attributes the challenge asked for
//! alongside it, are checked and stored.
//!
//! The challenge is started by whichever operation began the sign-in
//! (`InitiateAuth` or `AdminInitiateAuth`) and answered by the matching response
//! operation (`RespondToAuthChallenge` or `AdminRespondToAuthChallenge`). Which
//! API answers it changes who is authorized to call and what the refusal is
//! worded as, not what the challenge requires — so the requirement lives here and
//! each operation only words the refusal it reports
//! ([`NewPasswordChallengeRefusal`]).

use super::*;

/// Why a `NEW_PASSWORD_REQUIRED` response does not answer the challenge
/// ([`answer_new_password_challenge`]). Each operation reports it as the modelled
/// error of its own, carrying [`NewPasswordChallengeRefusal::message`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewPasswordChallengeRefusal {
    /// The response map carries no entry for the chosen password.
    NewPasswordMissing,
    /// The response map names no user, which every challenge response has to.
    UsernameMissing,
    /// The response does not belong to the challenge it presents: it names
    /// another user than the session was started for, so the session it carries
    /// is bound to a sign-in this response is not part of
    /// ([`SESSION_NOT_FOR_THIS_REQUEST_MESSAGE`]).
    SessionNotApplicable,
    /// The chosen password is longer than a password may be: the response map's
    /// value admits far more text than a password shape does
    /// ([`MAX_PASSWORD_LENGTH`]), so a value that passes the map's own bound can
    /// still be a password the pool could never hold.
    PasswordTooLong,
    /// The chosen password misses one of the pool's policy requirements, which
    /// the pool's own wording reports ([`UserPool::check_password`]).
    PasswordRejected(String),
    /// The response submits a value for an attribute the pool's schema does not
    /// declare.
    UnknownAttribute(String),
    /// The response submits a value for an attribute the app client it was carried
    /// by may not write ([`non_writable_attributes_message`]), carrying that app
    /// client's id.
    AttributeNotWritableByClient(String),
    /// The response submits a value that misses a constraint the pool's schema
    /// declares for its attribute, carrying the schema validation's own refusal
    /// for it ([`schema_constraint_refusal`]).
    AttributeOutsideDeclaredBound(String),
    /// A required attribute the challenge asked for is still without a value
    /// after the response's own entries are applied.
    RequiredAttributeUnset(String),
    /// The response submits a value for an alias attribute of the pool that
    /// already names another user of it, so storing it would leave two users
    /// answering to the one name ([`relayed_alias_conflict_message`]).
    AliasTaken(String),
    /// The user the session was started for is gone, or the pool is.
    UserNotFound,
    /// That user is disabled, so no sign-in of it completes.
    UserDisabled,
    /// The chosen password is one this pool's history policy restricts the user
    /// from reusing.
    PasswordReused,
}

impl NewPasswordChallengeRefusal {
    /// What the refusal reports, which is the same sentence whichever operation
    /// carried the response: the challenge's requirements are the pool's, so a
    /// response failing one fails it identically for an administrator and for the
    /// user itself.
    pub fn message(&self) -> String {
        match self {
            Self::NewPasswordMissing => format!(
                "Invalid attributes given, new password should be given with key {NEW_PASSWORD}"
            ),
            Self::UsernameMissing => missing_required_parameter_message(CHALLENGE_USERNAME),
            Self::SessionNotApplicable => SESSION_NOT_FOR_THIS_REQUEST_MESSAGE.to_string(),
            Self::PasswordTooLong => {
                "Invalid attributes given, new password is too long".to_string()
            }
            Self::PasswordRejected(message) => message.clone(),
            Self::UnknownAttribute(name) => format!(
                "Invalid attributes given, {name} is not a valid attribute of this user pool"
            ),
            Self::AttributeNotWritableByClient(client_id) => {
                non_writable_attributes_message(client_id)
            }
            Self::AttributeOutsideDeclaredBound(report) => report.clone(),
            Self::RequiredAttributeUnset(name) => {
                format!("Invalid attributes given, {name} is missing")
            }
            Self::AliasTaken(_) => relayed_alias_conflict_message(),
            Self::UserNotFound => USER_NOT_FOUND_MESSAGE.to_string(),
            Self::UserDisabled => "User is disabled.".to_string(),
            Self::PasswordReused => PASSWORD_REUSED_MESSAGE.to_string(),
        }
    }
}

/// The message `AliasExistsException` carries when answering the
/// `NEW_PASSWORD_REQUIRED` challenge is refused because a value the response
/// would store for an alias attribute already names another account of the pool
/// ([`NewPasswordChallengeRefusal::AliasTaken`]).
///
/// Completing the challenge writes the account through the directory that holds
/// a pool's users and enforces the uniqueness of the names they answer to, and
/// on this path Amazon Cognito RELAYS that directory's own conflict instead of
/// stating the collision in its own words — unlike the attribute-update
/// operations, which word it as one short sentence ([`ALIAS_EXISTS_MESSAGE`]).
/// So the message states that an account already exists and then carries the
/// directory's exception class, the unique attribute the write collided on and
/// the AWS service-error clause the relayed failure came with, the 400 of its
/// own `ConflictException` included.
///
/// Every word of it is fixed but the DIRECTORY request id, which identifies the
/// one relayed write and so is minted per refusal, from the randomness every
/// other identifier of this service draws on ([`new_uuid`]); it names neither
/// the attribute the response submitted, the value it carried nor the account
/// that holds it, so the refusal still discloses nothing about the pool's other
/// users.
pub fn relayed_alias_conflict_message() -> String {
    let request_id = new_uuid();
    format!(
        "User account already exists: {IDENTITY_STORE_CONFLICT_CLASS}: \
         Duplicate unique attribute value for {USER_ALIAS_UNIQUE_ATTRIBUTE} \
         (Service: {IDENTITY_STORE_SERVICE}; Status Code: 400; \
         Error Code: ConflictException; Request ID: {request_id}; Proxy: null)"
    )
}

/// The exception class the relayed conflict is reported under
/// ([`relayed_alias_conflict_message`]): the directory service's own
/// `ConflictException`, named by its fully qualified class as a relayed AWS
/// service error names the exception it carries.
const IDENTITY_STORE_CONFLICT_CLASS: &str =
    "com.amazonaws.services.identitystoreservice.model.ConflictException";

/// The directory service whose write the relayed conflict came from, as the
/// `Service:` clause of an AWS service error names it
/// ([`relayed_alias_conflict_message`]).
const IDENTITY_STORE_SERVICE: &str = "AWSIdentityStoreService";

/// The unique attribute the directory holds the names a pool's account answers
/// to under, and so the constraint a second account claiming one of them
/// violates ([`relayed_alias_conflict_message`]): a system-reserved attribute of
/// Amazon Cognito's own namespace.
const USER_ALIAS_UNIQUE_ATTRIBUTE: &str = "aws:cognito:system.userAlias";

/// How a challenge response that would write an attribute outside the answering app
/// client's `WriteAttributes` grant is refused.
///
/// `WriteAttributes` is "the list of user attributes that you want your app client to
/// have write access to. After your user authenticates in your app, their access token
/// authorizes them to set or modify their own attribute value for any attribute in this
/// list" (`CreateUserPoolClient.WriteAttributes` in this service's model), so an
/// attribute outside it is one this client may not set on ANY path it authorizes — the
/// challenge response that completes a first sign-in included. The sentence names the app
/// client the request was made for, which is the one value it carries, and names neither
/// the attributes submitted nor the grant that refused them.
pub fn non_writable_attributes_message(client_id: &str) -> String {
    format!("Input attributes include non-writable attributes for the client {client_id}.")
}

/// The `ChallengeResponses` entry a `NEW_PASSWORD_REQUIRED` response carries the
/// chosen password in: `"ChallengeResponses": {"NEW_PASSWORD":
/// "[new_password]", "USERNAME": "[username]"}` (`ChallengeResponses` in this
/// service's model).
pub const NEW_PASSWORD: &str = "NEW_PASSWORD";

/// The `ChallengeResponses` entry naming the user a response is for: "all
/// challenges require `USERNAME`" (`ChallengeResponses` in this service's model).
pub const CHALLENGE_USERNAME: &str = "USERNAME";

/// Answer the `NEW_PASSWORD_REQUIRED` challenge that `session_username`'s session
/// of the pool `user_pool_id` is waiting on, with the response map `responses`, as
/// of `now` — storing the chosen password and the attributes the response carried,
/// and answering the STORED username the sign-in completes for.
///
/// Everything the response would leave behind is computed from the stored user
/// FIRST, so a response that does not satisfy the challenge writes nothing at all;
/// a successful one leaves the user holding the password it chose, owing no further
/// change, and confirmed.
pub fn answer_new_password_challenge(
    store: &mut ComAmazonawsCognitoidentityproviderAwscognitoidentityproviderserviceState,
    user_pool_id: &str,
    client_id: &str,
    session_username: &str,
    responses: &HashMap<String, String>,
    now: SystemTime,
) -> Result<String, NewPasswordChallengeRefusal> {
    let new_password = responses
        .get(NEW_PASSWORD)
        .cloned()
        .ok_or(NewPasswordChallengeRefusal::NewPasswordMissing)?;
    // "All challenges require USERNAME" (`ChallengeResponses` in this service's
    // model), so a response that names no user answers none.
    if !responses.contains_key(CHALLENGE_USERNAME) {
        return Err(NewPasswordChallengeRefusal::UsernameMissing);
    }
    // `"userAttributes.[attribute_name]": "[attribute_value]"` for the attributes
    // the challenge asked for (`ChallengeResponses` in this service's model). The
    // challenge that ASKS for them names them under the same prefix, so both sides
    // read it from the one place.
    let requested: BTreeMap<String, String> = responses
        .iter()
        .filter_map(|(key, value)| {
            key.strip_prefix(USER_ATTRIBUTES_PREFIX)
                .map(|name| (name.to_string(), value.clone()))
        })
        .collect();

    let pool = store
        .pool_mut(user_pool_id)
        .ok_or(NewPasswordChallengeRefusal::UserNotFound)?;
    // A response that names a user is answered only for the user its own session
    // was started for.
    if let Some(named) = responses.get(CHALLENGE_USERNAME) {
        if pool.user_storage_key(named) != pool.user_storage_key(session_username) {
            return Err(NewPasswordChallengeRefusal::SessionNotApplicable);
        }
    }
    // The chosen password travels in a `ChallengeResponses` value, whose modelled
    // length admits far more text than a password shape does — `PasswordType` is
    // `len 0..256` (this service's model), the bound every member that carries a
    // password declares — so a response the map's own bound accepts can still
    // carry a password no pool could hold. Checked before the policy's own
    // requirements and before anything is written, so neither the user nor the
    // session it answers moves.
    if new_password.chars().count() > MAX_PASSWORD_LENGTH {
        return Err(NewPasswordChallengeRefusal::PasswordTooLong);
    }
    if let Some(message) = pool.check_password(&new_password, PasswordPolicyWording::AnswersChallenge)
    {
        return Err(NewPasswordChallengeRefusal::PasswordRejected(message));
    }
    let requested_names: Vec<String> = requested.keys().cloned().collect();
    if let Some(unknown) = pool.unknown_attribute(&requested_names) {
        return Err(NewPasswordChallengeRefusal::UnknownAttribute(unknown));
    }
    // The APP CLIENT the response was carried by bounds the attributes it may set,
    // exactly as it bounds the ones a token it issued may set
    // ([`UserPoolClient::writes_every_attribute`]): this response is made on that
    // client's behalf, so an attribute outside its `WriteAttributes` grant is one it
    // may not write here either. Refused before anything is written, so the user stays
    // as the challenge left it — still owing the password change.
    if store
        .pool(user_pool_id)
        .and_then(|pool| pool.clients.get(client_id))
        .is_some_and(|client| {
            !client.writes_every_attribute(requested_names.iter().map(String::as_str))
        })
    {
        return Err(NewPasswordChallengeRefusal::AttributeNotWritableByClient(
            client_id.to_string(),
        ));
    }
    let pool = store
        .pool_mut(user_pool_id)
        .ok_or(NewPasswordChallengeRefusal::UserNotFound)?;
    // Every value written has to satisfy the constraints the pool's schema declares
    // for its attribute, the same rule every other writer of a user attribute
    // applies ([`schema_constraint_refusal`]) — this response writing the
    // attributes of a user the pool already holds, so with the UPDATE stage's own
    // wording.
    if let Some(refusal) = schema_constraint_refusal(
        pool,
        SchemaValidationStage::Update,
        requested
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str())),
    ) {
        return Err(NewPasswordChallengeRefusal::AttributeOutsideDeclaredBound(
            refusal,
        ));
    }

    let stored = pool
        .user(session_username)
        .ok_or(NewPasswordChallengeRefusal::UserNotFound)?;
    if !stored.enabled {
        return Err(NewPasswordChallengeRefusal::UserDisabled);
    }
    // An alias value names ONE user of the pool, so this response may not store
    // a value the pool already resolves to another user of it — that user's
    // username, a sign-in or alias value it answers to, or its own id
    // ([`UserPool::names_another_user`]). The same rule every other writer of a
    // user attribute applies ([`plan_attribute_update`]), and over the same
    // attributes: an alias attribute whose value is vouched for by a verified
    // flag ([`verified_flag`]) becomes an alias only once that flag says so,
    // and this response sets no flag, so only an alias attribute that carries
    // none — a `preferred_username`, which is a NAME its holder answers to — is
    // an alias the moment it is written.
    if let Some(taken) = requested
        .iter()
        .filter(|(name, _)| pool.is_alias_attribute(name) && verified_flag(name).is_none())
        .find(|(_, value)| pool.names_another_user(value, &stored.username))
        .map(|(name, _)| name.clone())
    {
        return Err(NewPasswordChallengeRefusal::AliasTaken(taken));
    }
    // The OUTSTANDING session is the state the server holds for this challenge: a
    // `Session` is "the session identifier that maintains the state of
    // authentication requests and challenge responses" (`RespondToAuthChallenge`
    // in this service's model), and answering it is what spends it — so a session
    // the store still holds answers its challenge whatever the stored user's
    // status has become since the challenge was raised, a user that already chose
    // a password among them. The only user refused here is one that cannot sign in
    // at all, which is the disabled one checked above.
    //
    // A password this pool's policy restricts the user from reusing is refused
    // before anything is written, as on every other path where the user itself
    // chooses the password it will sign in with.
    if pool.restricts_password_reuse(stored, &new_password) {
        return Err(NewPasswordChallengeRefusal::PasswordReused);
    }
    let username = stored.username.clone();
    let mut attributes = stored.attributes.clone();
    for (name, value) in requested {
        // `SchemaAttributeType.Mutable` is what decides whether a value this user
        // already holds may change at all — "specifies whether the value of the
        // attribute can be changed" (this service's model) — so an IMMUTABLE
        // attribute that already holds a value keeps it, and every other attribute
        // the response names takes the value the response carries, whether or not the
        // pool declares it required and whether or not the user already had one.
        if attributes.contains_key(&name) && !pool.attribute_mutable(&name) {
            continue;
        }
        // An empty value is no value of the attribute, so it is stored for nobody
        // and takes a held value away ([`stored_text`]); a required attribute left
        // without one then leaves the challenge unanswered below.
        match stored_text(Some(value)) {
            Some(value) => {
                let stored = pool.stored_attribute_value(&name, &value);
                attributes.insert(name, stored)
            }
            None => attributes.remove(&name),
        };
    }
    // The challenge asks for every required attribute the user has no value for,
    // so one still unset leaves it unanswered.
    if let Some(missing) = pool.unset_required_attributes(&attributes).first() {
        return Err(NewPasswordChallengeRefusal::RequiredAttributeUnset(
            missing.clone(),
        ));
    }

    let user = pool
        .user_mut(&username)
        .ok_or(NewPasswordChallengeRefusal::UserNotFound)?;
    user.attributes = attributes;
    // The challenge is answered, so the password the user signs in with from now
    // on is the one it just chose, and it owes no further change; the one it
    // replaces joins this user's password history.
    user.set_password(new_password, true, now);
    user.status = UserStatus::Confirmed;
    Ok(username)
}
