// SPDX-License-Identifier: CC0-1.0

//! WHICH FUNCTION an AWS API call was made from, for the service that has to authorize that
//! call.
//!
//! A running handler reaches every other service with the credentials of the function's own
//! EXECUTION ROLE ([`super::execution::execution_role_session`]), and Lambda tells the service
//! serving such a call that a function made it: it adds the `lambda:SourceFunctionArn` key to
//! the request context of every AWS API call made by a function's code, valued at the
//! UNQUALIFIED ARN of the function that ran — never the version or alias ARN, whichever
//! qualifier the invoke named (Lambda Developer Guide, *Using the SourceFunctionArn condition
//! key*; the key itself is this service's own, declared by its model's
//! `aws.iam#defineConditionKeys`). Populating it is what lets ONE grant written on a SHARED
//! execution role be narrowed to a single function, which is the documented way to stop one
//! function from using that role to reach another function's resources — and a service that
//! hands the evaluator no value for the key cannot decide such a statement at all, so the grant
//! refuses even the function it names.
//!
//! WHICH CREDENTIAL the call presents is what says so, the way every other fact about a caller
//! is keyed here: the SDK seam a run is handed records in this directory, under the access key
//! id of the execution-role session that seam signs with, the ARN of the function the run is of;
//! the service SERVING the call reads the record for the access key id that call's signature was
//! verified against — the one thing about a request a client cannot choose for itself — and puts
//! the pair into the request context it decides the call under
//! ([`source_function_conditions`]). So no client can claim the key by sending a header, and a
//! call made by any other principal carries no value for it at all, which leaves a clause over
//! it undecided rather than decided from a guess: the fail-closed reading the shared evaluator
//! takes (`service_common::iam_authorization`).
//!
//! A record lives exactly as long as the credential it names: the seam writes it whenever a run
//! is handed that credential, and the session being given up — re-minted as the clock brings it
//! near its expiry, or expired outright — forgets it ([`forget_source_function`]). A record the
//! clock has passed answers nothing either way, and the directory holds at most
//! [`MAX_SOURCE_FUNCTIONS`] records, refusing a new one rather than evicting a live one.
//!
//! LOCK ORDER: this directory's lock is taken alone — nothing here reaches another store — so a
//! caller may ask it while holding a guard of its own.

use ::std::collections::HashMap;
use ::std::time::SystemTime;

/// `lambda:SourceFunctionArn` — this service's own condition key for the function an AWS API
/// call was made from (see the module docs).
pub const SOURCE_FUNCTION_ARN_CONDITION_KEY: &str = "lambda:SourceFunctionArn";

/// How many execution environments' credentials this directory names at once.
///
/// An EMULATOR ceiling, not an AWS quota: a record is written per execution-role session a run
/// is handed, so the directory needs a declared cap. At the cap a new record is REFUSED rather
/// than taking the source function off a credential already in use.
pub const MAX_SOURCE_FUNCTIONS: usize = 1_024;

/// What one execution-role credential answers for: the function whose code signs with it, and
/// the instant that credential stops being valid.
#[derive(Debug, Clone)]
struct SourceFunction {
    /// The UNQUALIFIED ARN of the function the run is of, which is the value the condition key
    /// carries ([`source_function_arn`]).
    function_arn: String,
    /// The expiry of the session the record is keyed by, past which it answers nothing: a
    /// credential the clock has ended signs for no run.
    expires_at: SystemTime,
}

/// The functions this emulator's live execution-role credentials belong to, keyed by the access
/// key id each credential is presented under.
#[derive(Debug, Default)]
pub struct SourceFunctionCredentials {
    /// At most [`MAX_SOURCE_FUNCTIONS`] records.
    held: HashMap<String, SourceFunction>,
}

impl SourceFunctionCredentials {
    /// Record that a call signed with `access_key_id` is made from the function `function_arn`,
    /// for as long as that credential is valid (`expires_at`).
    ///
    /// Prunes first: a record whose credential the clock has ended can decide nothing, so it is
    /// dropped — owed at this instant whether or not anybody called. `false` when the directory
    /// already holds [`MAX_SOURCE_FUNCTIONS`] live records and nothing was written, which leaves
    /// the call carrying no value for the key, the same as a call no function made.
    pub fn remember(
        &mut self,
        access_key_id: impl Into<String>,
        function_arn: impl Into<String>,
        expires_at: SystemTime,
        now: SystemTime,
    ) -> bool {
        self.held.retain(|_, held| now < held.expires_at);
        let key = access_key_id.into();
        if self.held.len() >= MAX_SOURCE_FUNCTIONS && !self.held.contains_key(&key) {
            return false;
        }
        self.held.insert(
            key,
            SourceFunction {
                function_arn: function_arn.into(),
                expires_at,
            },
        );
        true
    }

    /// The function a call signed with `access_key_id` is made from, or `None` when this
    /// directory holds no record of that credential the clock has not already passed.
    #[must_use]
    pub fn function_arn(&self, access_key_id: &str, now: SystemTime) -> Option<&str> {
        self.held
            .get(access_key_id)
            .filter(|held| now < held.expires_at)
            .map(|held| held.function_arn.as_str())
    }

    /// Forget the credential `access_key_id` — called where the session it names is given up, so
    /// a record never outlives the credential it describes.
    pub fn forget(&mut self, access_key_id: &str) {
        self.held.remove(access_key_id);
    }

    /// How many records the directory holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.held.len()
    }

    /// Whether the directory holds no record at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
}

/// The directory in the SAME shared engine: written by the seam that hands a run its credential
/// and read by the service that authorizes a call made with it.
///
/// `None` for an engine carrying none, which is evidence of nothing: a call is then decided with
/// no value for the key, exactly as a call no function made.
#[must_use]
pub fn source_function_credentials<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<SourceFunctionCredentials>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<SourceFunctionCredentials>)
}

/// Record that every AWS API call signed with `access_key_id` is made from the function
/// `function_arn`, until that credential expires at `expires_at`.
///
/// Called where a run is handed its execution-role credential, with the function's UNQUALIFIED
/// ARN ([`source_function_arn`]). Writing it again for a credential already recorded replaces
/// the record, so a held session re-handed to the next invocation of the same function keeps
/// naming that function.
pub fn remember_source_function<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_key_id: &str,
    function_arn: &str,
    expires_at: SystemTime,
    now: SystemTime,
) {
    if let Some(directory) = source_function_credentials(engine) {
        directory
            .lock()
            .remember(access_key_id, function_arn, expires_at, now);
    }
}

/// Forget the credential `access_key_id`: the session it named has been given up, so no call can
/// present it any more and nothing may be decided from it.
pub fn forget_source_function<Eng: Send + Sync + 'static>(engine: &Eng, access_key_id: &str) {
    if let Some(directory) = source_function_credentials(engine) {
        directory.lock().forget(access_key_id);
    }
}

/// The function a call signed with `access_key_id` was made from, or `None` for a credential
/// this directory holds no live record of — every credential no function's run was handed.
///
/// A pure READ of the directory, so asking changes nothing a later caller sees.
#[must_use]
pub fn source_function_of<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_key_id: &str,
    now: SystemTime,
) -> Option<String> {
    let directory = source_function_credentials(engine)?;
    let held = directory.lock();
    held.function_arn(access_key_id, now).map(str::to_string)
}

/// The condition keys a call signed with `access_key_id` carries BECAUSE a function's code made
/// it: one pair, [`SOURCE_FUNCTION_ARN_CONDITION_KEY`] valued at that function's unqualified
/// ARN.
///
/// EMPTY for every other caller, which is what leaves a clause over the key undecided for a
/// request this emulator cannot answer it for — rather than decided as absent, which would turn
/// a negated or `…IfExists` clause into a grant nothing established. This is the whole read
/// side: a service deciding a request chains these pairs onto the context it read off the
/// request itself, so a statement conditioned on the key is decided on its own terms.
#[must_use]
pub fn source_function_conditions<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_key_id: &str,
    now: SystemTime,
) -> Vec<(String, String)> {
    source_function_of(engine, access_key_id, now)
        .map(|function_arn| {
            vec![(
                SOURCE_FUNCTION_ARN_CONDITION_KEY.to_string(),
                function_arn,
            )]
        })
        .unwrap_or_default()
}

/// `aws:SecureTransport` — "whether the request was sent using SSL" (the AWS General
/// Reference's global condition keys) — and the value every request this endpoint serves
/// carries for it.
///
/// An AWS API endpoint is reached over TLS and nothing else, so the key is `true` for every
/// call a client makes to it and for every in-process call another emulated service makes.
/// It travels with the DECISION rather than being read off the request, because the transport
/// a request reached this process over is the emulator's own deployment detail and not a fact
/// about the call AWS would have served; a statement conditioned on the key is therefore
/// decided on the value AWS's own endpoint would have carried, rather than left undecidable —
/// which, for a `Deny`, is read fail-closed and would refuse a call AWS serves.
const SECURE_TRANSPORT_CONDITION: (&str, &str) = ("aws:SecureTransport", "true");

/// The condition context a call is DECIDED under: the keys the request itself publishes a value
/// for (`request_context`), with the keys the CREDENTIAL it was signed with fixes chained onto
/// them, and the keys the ENDPOINT fixes for every call it serves
/// ([`SECURE_TRANSPORT_CONDITION`]).
///
/// The readings are chained rather than merged, because a request, the credential it is
/// signed with and the endpoint it reached fix different keys: what the request carries is read
/// off its own members, what the credential carries is read off this directory, under the
/// access key id in the request's credential scope — the one thing about a request a client
/// cannot choose for itself — and what the endpoint carries is true of every call alike.
/// Every service that authorizes a call a function's code made asks through here, so none of
/// them has to know how the value was recorded.
#[must_use]
pub fn decision_context<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_context: &[(String, String)],
) -> Vec<(String, String)> {
    let access_key_id = ::engine::extract_akid(&ctx.parts().headers);
    request_context
        .iter()
        .cloned()
        .chain(source_function_conditions(
            engine,
            &access_key_id,
            SystemTime::now(),
        ))
        .chain([(
            SECURE_TRANSPORT_CONDITION.0.to_string(),
            SECURE_TRANSPORT_CONDITION.1.to_string(),
        )])
        .collect()
}

/// The value the condition key carries for a run of the function `reference` names in `region`:
/// that function's UNQUALIFIED ARN, `arn:<partition>:lambda:<region>:<account>:function:<name>`.
///
/// `reference` is any spelling of a function the model admits — a bare name, a name with a
/// qualifier, a full or partial ARN, with or without a version or alias qualifier
/// ([`crate::state::parse_function_reference`]) — and the qualifier is dropped from all of them,
/// because the key names the FUNCTION and not the reference an invoke reached it through: a run
/// started through an alias answers the same value as one started on the function itself. The
/// Region a full ARN names is the function's own; every other spelling names none, so such a
/// reference is of the function in `region`.
///
/// `None` for a value that names no function at all.
#[must_use]
pub fn source_function_arn(region: &str, reference: &str) -> Option<String> {
    let parsed = crate::state::parse_function_reference(reference)?;
    let named_region = parsed.region.filter(|named| !named.is_empty());
    Some(crate::state::function_arn(
        named_region.as_deref().unwrap_or(region),
        &parsed.name,
    ))
}

#[cfg(test)]
mod tests {
    use ::std::time::Duration;

    use super::*;

    /// A credential whose record was never written, and one the clock has passed.
    const AKID: &str = "ASIASOURCEFUNCTIONONE";
    const OTHER_AKID: &str = "ASIASOURCEFUNCTIONTWO";

    /// RULE: the key's value is the function's UNQUALIFIED ARN, whichever spelling of the
    /// function the run was reached through.
    ///
    /// The rows span every form the model admits a function to be named by — a bare name, a name
    /// with an alias qualifier, a name with a version qualifier, a full ARN, a full ARN at an
    /// alias, a full ARN at a version, a partial ARN, the `function:` prefix form — plus a value
    /// that names no function.
    #[test]
    fn the_source_function_arn_is_the_unqualified_arn_of_the_function() {
        let region = "us-east-1";
        let unqualified = crate::state::function_arn(region, "orchestrator");
        let elsewhere = crate::state::function_arn("eu-west-2", "orchestrator");
        let account = ::engine::emulator_account_id();
        for (case, reference, expected) in [
            ("a bare name", "orchestrator".to_string(), Some(unqualified.clone())),
            (
                "a name at an alias",
                "orchestrator:live".to_string(),
                Some(unqualified.clone()),
            ),
            (
                "a name at a version",
                "orchestrator:3".to_string(),
                Some(unqualified.clone()),
            ),
            ("the function's own ARN", unqualified.clone(), Some(unqualified.clone())),
            (
                "the ARN of its alias",
                format!("{unqualified}:live"),
                Some(unqualified.clone()),
            ),
            (
                "the ARN of a version",
                format!("{unqualified}:7"),
                Some(unqualified.clone()),
            ),
            (
                "a full ARN of another Region",
                format!("{elsewhere}:live"),
                Some(elsewhere.clone()),
            ),
            (
                "a partial ARN",
                format!("{account}:function:orchestrator:live"),
                Some(unqualified.clone()),
            ),
            (
                "the function: prefix form",
                "function:orchestrator".to_string(),
                Some(unqualified.clone()),
            ),
            ("a value naming no function", String::new(), None),
        ] {
            let answered = source_function_arn(region, &reference);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?} for {reference:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the key is answered for the one credential its record was written for, while that
    /// credential is valid, and for no other — so a call no function's run made carries no value
    /// for it.
    ///
    /// The rows differ along the access key id asked about, whether the record was forgotten and
    /// whether the clock has passed the credential's expiry.
    #[test]
    fn the_key_is_answered_for_the_credential_its_record_was_written_for() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let expires_at = now + Duration::from_secs(3_600);
        let function = crate::state::function_arn("us-east-1", "orchestrator");
        let mut directory = SourceFunctionCredentials::default();
        assert!(
            directory.remember(AKID, &function, expires_at, now),
            "case a first record: the directory must accept it"
        );

        for (case, key, at, expected) in [
            ("the credential the run holds", AKID, now, Some(function.as_str())),
            (
                "the same credential later in its life",
                AKID,
                now + Duration::from_secs(3_599),
                Some(function.as_str()),
            ),
            (
                "the same credential past its expiry",
                AKID,
                expires_at,
                None,
            ),
            ("a credential nothing recorded", OTHER_AKID, now, None),
        ] {
            let answered = directory.function_arn(key, at);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }

        directory.forget(AKID);
        assert_eq!(
            directory.function_arn(AKID, now),
            None,
            "case a forgotten credential: expected no record, got {:?}",
            directory.function_arn(AKID, now)
        );
    }

    /// RULE: the directory never grows past its cap, and the cap refuses the NEW record rather
    /// than evicting a live one — so a credential already in use keeps naming its function.
    #[test]
    fn the_cap_refuses_a_new_record_and_keeps_every_live_one() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let expires_at = now + Duration::from_secs(3_600);
        let first = crate::state::function_arn("us-east-1", "first");
        let mut directory = SourceFunctionCredentials::default();
        directory.remember(AKID, &first, expires_at, now);
        for index in 0..MAX_SOURCE_FUNCTIONS + 8 {
            directory.remember(
                format!("ASIAFILLER{index}"),
                crate::state::function_arn("us-east-1", &format!("filler-{index}")),
                expires_at,
                now,
            );
            assert!(
                directory.len() <= MAX_SOURCE_FUNCTIONS,
                "case record {index}: expected at most {MAX_SOURCE_FUNCTIONS} records, got {}",
                directory.len()
            );
        }
        let kept = directory.function_arn(AKID, now);
        assert_eq!(
            kept,
            Some(first.as_str()),
            "case the record held before the cap was reached: expected {first:?}, got {kept:?}"
        );
    }
}
