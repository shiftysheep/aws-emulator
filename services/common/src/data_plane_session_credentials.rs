// SPDX-License-Identifier: CC0-1.0

//! The credentials a service vends for its OWN data plane: which access key id names one, and
//! which requests it authenticates — written by the service that MINTS such a credential and
//! read by every service one can be presented to.
//!
//! A few operations vend a credential that is not an account credential at all. It is minted
//! for ONE resource of the vending service's own data plane and authenticates that service's
//! calls on that resource and nothing else: S3 Express One Zone's `CreateSession` is the
//! shape — its credentials are "scoped to the bucket" and carry "associated permissions to
//! access the Zonal endpoint API operations" (that operation's own documentation) — and no
//! token service issued it, so no other service resolves a principal from it. A request
//! presenting one to another service therefore fails CREDENTIAL RESOLUTION: there is no
//! caller to collect documents for, so the refusal is taken before any policy is read and
//! before any operation runs, and it is the refusal of an access key id that resolves to
//! nothing ([`crate::unusable_credential`], [`crate::authentication_refusal`]) rather than an
//! authorization denial or any modelled resource error.
//!
//! That is a fact about the CREDENTIAL rather than about the identity behind it — the
//! sibling of the classification a temporary credential of the token service carries
//! ([`crate::temporary_credential_classes`]) — so it is held once, in the shared engine,
//! under the access key id the vend handed its caller: the vending service remembers the
//! credential it minted ([`remember`]) and forgets it when the session it belongs to is
//! released ([`forget`]), and every service deciding a presented credential asks the one
//! question [`vended_for_another_service`] answers. The record names the SIGNING NAMES the
//! credential signs requests for, so the service that vended it goes on accepting it and
//! narrows it to its own resource itself, which is a rule only that service holds the records
//! for.
//!
//! Bounded like every other shared store: at most [`MAX_DATA_PLANE_SESSIONS`] records, and a
//! record whose own expiry the clock has passed is dropped when the next one is written, so a
//! vending service that never forgets one cannot make this grow without end. The cap REFUSES
//! a new record rather than evicting a live one, because evicting one would widen a
//! credential that is still in force.
//!
//! Nothing here reads a secret: the access key id a request presents is public, and the
//! record beside it holds no secret material at all.

use std::collections::HashMap;
use std::time::SystemTime;

/// How many vended data-plane credentials the register holds at once.
///
/// An EMULATOR ceiling, not an AWS quota: one record per credential a service vended and has
/// not released, so the register needs a declared cap. It sits above the number of live
/// sessions a vending service keeps, so a record is refused only when something failed to
/// forget one.
pub const MAX_DATA_PLANE_SESSIONS: usize = 1_024;

/// One credential a service vended for its own data plane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataPlaneSession {
    /// The SigV4 signing names the credential signs requests for: the vending service's own,
    /// every name it claims a request under. A request signed for any other name presents a
    /// credential that resolves to nothing.
    pub signing_names: Vec<String>,
    /// The resource of that data plane the credential is scoped to, as the vend named it (a
    /// directory bucket, say). Recorded because what the vending service accepts the
    /// credential for is narrower than the plane, and it is that service that judges it.
    pub scope: String,
    /// The instant past which the vend itself says the credential is good for nothing. The
    /// register only PRUNES by it: a credential whose window has closed resolves to nothing
    /// everywhere, which is what the read already answers.
    pub expires_at: SystemTime,
}

impl DataPlaneSession {
    /// Whether this credential signs requests served under `signing_name`.
    ///
    /// Compared the way the router compares a routing key — trimmed and case-insensitively —
    /// so `S3Express` and `s3express` name the one endpoint here as they do there.
    #[must_use]
    pub fn signs_for(&self, signing_name: &str) -> bool {
        self.signing_names
            .iter()
            .any(|name| name.trim().eq_ignore_ascii_case(signing_name.trim()))
    }
}

/// The credentials services vended for their own data planes, keyed by the access key id each
/// was vended under.
#[derive(Debug, Default)]
pub struct DataPlaneSessionCredentials {
    /// At most [`MAX_DATA_PLANE_SESSIONS`] records.
    sessions: HashMap<String, DataPlaneSession>,
}

impl DataPlaneSessionCredentials {
    /// Remember the credential vended under `access_key_id`.
    ///
    /// Prunes first: a record the vend's own expiry has passed describes a credential that
    /// authenticates nothing anywhere, so it is dropped — owed at this instant whether or not
    /// anybody is vending. `false` when the register is at [`MAX_DATA_PLANE_SESSIONS`] live
    /// records and nothing was written, the new credential being left unrecorded rather than
    /// a live one being widened.
    pub fn remember(
        &mut self,
        access_key_id: impl Into<String>,
        session: DataPlaneSession,
        now: SystemTime,
    ) -> bool {
        self.sessions.retain(|_, held| now < held.expires_at);
        let key = access_key_id.into();
        if self.sessions.len() >= MAX_DATA_PLANE_SESSIONS && !self.sessions.contains_key(&key) {
            return false;
        }
        self.sessions.insert(key, session);
        true
    }

    /// The credential `access_key_id` names, or `None` when the register holds no record of
    /// it — which is every ordinary account credential.
    #[must_use]
    pub fn session(&self, access_key_id: &str) -> Option<&DataPlaneSession> {
        self.sessions.get(access_key_id)
    }

    /// Forget the credential vended under `access_key_id` — called by the service that
    /// vended it when it releases that session, so a record never outlives the credential.
    pub fn forget(&mut self, access_key_id: &str) {
        self.sessions.remove(access_key_id);
    }

    /// How many records the register holds.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    /// Whether the register holds no record at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }
}

/// The shared register, in the one shared engine: written by the service that vends such a
/// credential and read by every service one can be presented to.
///
/// `None` for an engine carrying no register, which is evidence of nothing: no service vended
/// such a credential, so every presented key is an ordinary one.
#[must_use]
pub fn vended_credentials<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<DataPlaneSessionCredentials>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<DataPlaneSessionCredentials>)
}

/// Remember the credential `access_key_id`, vended for the data plane `session` describes.
///
/// `false` when the engine carries no register or the register is full, in which case nothing
/// was recorded: the vending service's own records still scope the credential, and no other
/// service learns to refuse it.
pub fn remember<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_key_id: &str,
    session: DataPlaneSession,
) -> bool {
    let now = SystemTime::now();
    vended_credentials(engine)
        .is_some_and(|register| register.lock().remember(access_key_id, session, now))
}

/// Forget the credential `access_key_id`, the vending service having released the session it
/// belongs to.
pub fn forget<Eng: Send + Sync + 'static>(engine: &Eng, access_key_id: &str) {
    if let Some(register) = vended_credentials(engine) {
        register.lock().forget(access_key_id);
    }
}

/// Whether `access_key_id` names a credential some service vended for its own data plane and
/// that does NOT sign requests served under `serving_signing_name` — so the request presenting
/// it names a credential this endpoint resolves to nothing at all.
///
/// The whole read side: a service deciding a presented credential asks this beside the other
/// questions the account's records answer about it ([`crate::unusable_credential`]), and
/// answers a `true` with its own unresolved-credential code. `false` for every ordinary
/// credential — an engine carrying no register, a key no vend recorded — and for a request
/// served under one of the signing names the credential was vended for, which is the vending
/// service's own request to judge.
///
/// LOCKING: it takes the register's lock and no other, so a caller may ask it while holding
/// its own store's guard.
#[must_use]
pub fn vended_for_another_service<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_key_id: &str,
    serving_signing_name: &str,
) -> bool {
    let Some(register) = vended_credentials(engine) else {
        return false;
    };
    let held = register.lock();
    held.session(access_key_id)
        .is_some_and(|session| !session.signs_for(serving_signing_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// An instant far from both ends of the clock, so a window can be opened either side of
    /// it.
    fn instant() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    /// One credential vended for the Zonal endpoint surface of one directory bucket, the shape
    /// the S3 Express vend records.
    fn zonal_session(now: SystemTime) -> DataPlaneSession {
        DataPlaneSession {
            signing_names: vec!["s3".to_string(), "s3express".to_string()],
            scope: "example--usw2-az1--x-s3".to_string(),
            expires_at: now + Duration::from_secs(300),
        }
    }

    /// RULE: a credential vended for one service's data plane resolves ONLY for a request
    /// served under a signing name it was vended for, and every other endpoint reads it as a
    /// credential it holds no record of.
    ///
    /// The rows differ along what the rule generalises over: the signing name the request is
    /// served under — one the credential was vended for, the vending service's second name,
    /// the same name spelled differently, and the names of four other services — and the
    /// access key id presented.
    #[test]
    fn a_vended_credential_resolves_only_under_the_names_it_was_vended_for() {
        let now = instant();
        let mut register = DataPlaneSessionCredentials::default();
        assert!(
            register.remember("EMULATORAKZONAL", zonal_session(now), now),
            "the register must accept the credential the vend recorded"
        );

        // (case, the access key id the request presents, the signing name it is served under,
        //  whether that endpoint reads it as vended elsewhere)
        let rows: [(&str, &str, &str, bool); 8] = [
            ("the plane it was vended for", "EMULATORAKZONAL", "s3express", false),
            ("the vending service's other name", "EMULATORAKZONAL", "s3", false),
            ("that name spelled differently", "EMULATORAKZONAL", "S3Express", false),
            ("the token service", "EMULATORAKZONAL", "sts", true),
            ("the identity service", "EMULATORAKZONAL", "iam", true),
            ("the secret store", "EMULATORAKZONAL", "secretsmanager", true),
            ("the key service", "EMULATORAKZONAL", "kms", true),
            ("a credential nothing vended", "AKIAORDINARYACCOUNT01", "sts", false),
        ];
        for (case, access_key_id, signing_name, expected) in rows {
            let actual = register
                .session(access_key_id)
                .is_some_and(|session| !session.signs_for(signing_name));
            assert_eq!(
                actual, expected,
                "case {case:?} ({access_key_id} under {signing_name}): expected \
                 vended-elsewhere={expected}, got {actual}"
            );
        }

        register.forget("EMULATORAKZONAL");
        assert!(
            register.session("EMULATORAKZONAL").is_none(),
            "case a released session: expected no record, got {:?}",
            register.session("EMULATORAKZONAL")
        );
    }

    /// The register never grows past its cap, the cap refuses the NEW record rather than
    /// evicting a live one, and a record the clock has passed is pruned on the next write.
    #[test]
    fn the_cap_refuses_a_new_record_and_the_clock_prunes_a_closed_one() {
        let now = instant();
        let mut register = DataPlaneSessionCredentials::default();
        register.remember("EMULATORAKFIRST", zonal_session(now), now);
        for index in 0..MAX_DATA_PLANE_SESSIONS + 8 {
            register.remember(format!("EMULATORAK{index}"), zonal_session(now), now);
            assert!(
                register.len() <= MAX_DATA_PLANE_SESSIONS,
                "case record {index}: expected at most {MAX_DATA_PLANE_SESSIONS} records, got {}",
                register.len()
            );
        }
        assert!(
            register.session("EMULATORAKFIRST").is_some(),
            "case the record held before the cap was reached: it must not be evicted"
        );

        let past = now + Duration::from_secs(301);
        register.remember("EMULATORAKLATER", zonal_session(past), past);
        assert!(
            register.session("EMULATORAKFIRST").is_none(),
            "case a credential whose window the clock has closed: expected it pruned, got {:?}",
            register.session("EMULATORAKFIRST")
        );
        assert!(
            register.session("EMULATORAKLATER").is_some(),
            "case the credential written at that instant: expected it recorded"
        );
    }
}
