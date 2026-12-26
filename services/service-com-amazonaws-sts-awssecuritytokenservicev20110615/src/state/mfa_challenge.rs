// SPDX-License-Identifier: CC0-1.0

//! The MFA CHALLENGE a mint presents, and what decides it: the device the account holds
//! under the serial a request names, the one-time pass codes that device answers, and the
//! refusal a challenge it does not answer earns.
//!
//! One concern, in one file, because every mint that can be MFA-gated decides it the same
//! way: `GetSessionToken` and `AssumeRole` both read the caller's device out of the IAM store
//! of the same engine ([`held_mfa_device`]), both ask [`mfa_challenge_failure`] whether the
//! challenge the request presents is satisfied, and both SPEND the code it presented
//! ([`spend_presented_pass_code`]), because a one-time pass code authenticates once.

use super::*;

/// An MFA device the account holds, reduced to what an MFA challenge is decided by.
///
/// Read from the IAM store in the same engine ([`held_mfa_device`]), so a challenge is
/// decided against the devices the account actually holds rather than against anything
/// the request asserts.
#[derive(Debug, Clone)]
pub struct HeldMfaDevice {
    /// The serial number the device is addressed by — the value a request's
    /// `SerialNumber` names it as.
    pub serial_number: String,
    /// [`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::name_key`] of
    /// the IAM user the device is enabled for: the challenge is the CALLER's, so a device
    /// enabled for another user answers none of the caller's codes.
    pub user_key: String,
    /// What one-time pass codes this device answers, which is what a presented `TokenCode`
    /// is authenticated against.
    pub pass_codes: PassCodes,
}

impl HeldMfaDevice {
    /// Whether this device emits `token_code` at `now` — the proof a request presenting an
    /// MFA challenge has to carry.
    #[must_use]
    pub fn answers(&self, token_code: &str, now: SystemTime) -> bool {
        match &self.pass_codes {
            PassCodes::None => false,
            PassCodes::TimeBased(base32_string_seed) => {
                ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::virtual_mfa_device_answers(
                    base32_string_seed,
                    token_code,
                    now,
                )
            }
        }
    }
}

/// Whether an MFA device answers a one-time pass code at all, and what the codes it answers
/// are computed from.
///
/// `Debug` is written out rather than derived, so no formatter of a resolved device can print
/// the seed — the same treatment the IAM store's own device record gives it.
#[derive(Clone)]
pub enum PassCodes {
    /// A device that answers no one-time pass code: a FIDO security key authenticates by
    /// challenge and response, so no six-digit code presented against one is a code it emits.
    None,
    /// A virtual MFA device, which emits the time-based pass codes of the seed it was
    /// provisioned with ("the base32 seed", `VirtualMFADevice$Base32StringSeed`).
    TimeBased(String),
}

impl ::std::fmt::Debug for PassCodes {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            Self::None => f.write_str("None"),
            Self::TimeBased(_) => f.write_str("TimeBased(..)"),
        }
    }
}

/// The MFA device the account holds under `serial_number`, or `None` when it holds none.
///
/// A READ of the IAM store, which holds the two kinds of device a serial number can name: a
/// FIDO security key of its own device registry, and a VIRTUAL MFA device `iam:EnableMFADevice`
/// enabled for a user — addressed, as the model says, by the device's ARN
/// (`VirtualMFADevice$SerialNumber`). A virtual device no user holds is enabled for nobody, so
/// it answers no caller's challenge.
pub fn held_mfa_device(iam: &IamState, serial_number: &str) -> Option<HeldMfaDevice> {
    if let Some(device) = iam.fido_security_key(serial_number) {
        return Some(HeldMfaDevice {
            serial_number: device.serial_number.clone(),
            user_key: device.user_key.clone(),
            pass_codes: PassCodes::None,
        });
    }
    let device = iam.virtual_mfa_device(serial_number)?;
    Some(HeldMfaDevice {
        serial_number: serial_number.to_string(),
        user_key: device.user_key.clone()?,
        pass_codes: PassCodes::TimeBased(device.base32_string_seed.clone()),
    })
}

/// The key the IAM store holds the user named by `arn` under, or `None` when `arn` is not
/// an IAM user's ARN — which an assumed-role or federated-user ARN is not, and no MFA
/// device is enabled for one.
pub fn iam_user_key(arn: &str) -> Option<String> {
    let named = ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::parse_entity_arn(
        arn,
    )?;
    matches!(
        named.kind,
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::EntityKind::User
    )
    .then(|| {
        ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::name_key(&named.name)
    })
}

/// Why an MFA challenge failed, and how AWS words each case.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MfaChallengeFailure {
    /// The request carried one half of the pair: a serial number with no code to validate, or
    /// a code with no device named to validate it against.
    IncompletePair,
    /// The request named no device the code could be validated against: a serial number naming
    /// no MFA device enabled for the calling identity.
    SerialNotAssociated,
    /// A device of the calling identity answers that serial number, but not the code the
    /// request presented.
    InvalidPassCode,
}

impl MfaChallengeFailure {
    /// The sentence AWS refuses this case with — fixed text, carrying neither the serial
    /// number nor the code the request presented.
    ///
    /// Each is reproduced byte for byte, the padding AWS words them with included: the
    /// unassociated-serial sentence carries two spaces between its two sentences, and the
    /// invalid-code sentence ENDS in one. A client that tells an MFA-code rejection from
    /// every other `AccessDenied` on these operations — which carry no code of their own
    /// for it — compares that string, so a byte the emulator drops is a classification it
    /// loses.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::IncompletePair => {
                "MultiFactorAuthentication failed, must provide both MFA serial number and one \
                 time pass code."
            }
            Self::SerialNotAssociated => {
                "MultiFactorAuthentication failed, unable to validate MFA code.  Please verify \
                 your MFA serial number is valid and associated with this user."
            }
            Self::InvalidPassCode => {
                "MultiFactorAuthentication failed with invalid MFA one time pass code. "
            }
        }
    }
}

/// Decide the MFA challenge a request presents, against the device the account holds.
///
/// "MFA-enabled IAM users must call `GetSessionToken` and submit an MFA code that is
/// associated with their MFA device … an incorrect MFA code causes the API to return an
/// access denied error" (`GetSessionToken`, this service's model), and "if the role being
/// assumed requires MFA and if the `TokenCode` value is missing or expired, the
/// `AssumeRole` call returns an 'access denied' error"
/// (`AssumeRoleRequest$TokenCode`) — so a request that presents an MFA challenge is
/// authenticated against the device enabled for the CALLING identity, and `Some(..)` is
/// the refusal the caller gets instead of a credential.
///
/// `None` when the request presents no challenge at all (neither member), which is every
/// request of an identity no policy requires MFA of, and when it presents one the device
/// ANSWERS — the case a session is MFA-authenticated by. `device` is the record
/// [`held_mfa_device`] read for the serial the request named, and `now` the instant the
/// presented code is checked at.
///
/// Which codes a device answers is the device's own property ([`HeldMfaDevice::answers`]): a
/// virtual MFA device emits the time-based pass codes of the seed it was provisioned with,
/// while a FIDO security key authenticates by challenge and response and emits none, so no
/// code presented against one is a code it would answer.
pub fn mfa_challenge_failure(
    device: Option<&HeldMfaDevice>,
    identity: &Identity,
    serial_number: Option<&str>,
    token_code: Option<&str>,
    now: SystemTime,
) -> Option<MfaChallengeFailure> {
    let (serial_number, token_code) = match (serial_number, token_code) {
        // No challenge: nothing to validate, and nothing MFA-gated is claimed either.
        (None, None) => return None,
        (Some(serial_number), Some(presented)) => (serial_number, presented),
        // Half a challenge cannot be validated at all, and the two members "are only
        // meaningful as a pair": the caller is told its request was INCOMPLETE rather than
        // that a code failed to validate against a device, which is what the other classes
        // say.
        _ => return Some(MfaChallengeFailure::IncompletePair),
    };
    let enabled = device.filter(|device| {
        device.serial_number == serial_number
            && iam_user_key(&identity.arn).is_some_and(|user| user == device.user_key)
    });
    match enabled {
        // The account holds no device of this identity under that serial, which is what
        // the refusal tells the caller to check.
        None => Some(MfaChallengeFailure::SerialNotAssociated),
        // The serial IS this identity's, so what is validated is the CODE: the challenge is
        // satisfied exactly when the device emits the one presented.
        Some(device) => (!device.answers(token_code, now)).then_some(MfaChallengeFailure::InvalidPassCode),
    }
}

/// The one-time pass codes the devices of this account have already been presented with, so
/// none of them authenticates a second request.
///
/// A one-time pass code is single-use: it is "a one-time password" (RFC 6238, which the
/// virtual device's codes are computed by), and the device that emitted it emits it once, so a
/// code a mint has already validated authenticates nothing afterwards. Nothing about the
/// DEVICE records that — a TOTP code is a function of the seed and the clock, so the same code
/// verifies for as long as its time step is inside the drift the verification looks over —
/// which is why the account keeps the codes it has accepted and refuses a second presentation
/// of one.
///
/// Bounded twice over: a record is forgotten once no verification could still accept the code
/// it names ([`PASS_CODE_REPLAY_WINDOW`]), and the store holds at most
/// [`MAX_SPENT_PASS_CODES`] records, the oldest giving way first — so a caller cannot grow it
/// by presenting codes.
#[derive(Debug, Default)]
pub struct SpentPassCodes {
    /// One entry per `(serial number, pass code)` a mint of this service has validated, and
    /// the instant it was validated at.
    spent: ::std::collections::HashMap<(String, String), SystemTime>,
}

/// How long a validated pass code is remembered for: a code authenticates only while the time
/// step it was emitted in is inside the drift a verification looks over, so a record older than
/// that window names a code nothing would accept anyway.
///
/// Five minutes is wider than that window by enough that no drift allowance a device is given
/// outlives the record of its code; it is this store's own bound and no duration AWS documents.
const PASS_CODE_REPLAY_WINDOW: Duration = Duration::from_secs(5 * 60);

/// The most validated pass codes this account remembers at once. A device emits one code per
/// time step, so the window above covers a handful per device: the cap is what keeps the store
/// bounded however many devices the account holds.
const MAX_SPENT_PASS_CODES: usize = 1_024;

impl SpentPassCodes {
    /// Spend the pass code `token_code` of the device `serial_number`: `true` when this
    /// presentation is the FIRST of that code, and `false` when a mint has already validated
    /// it — the replay a single-use code must not authenticate.
    ///
    /// Records the code, which is the point: the spending is what makes the next presentation
    /// of it fail.
    pub fn spend(&mut self, serial_number: &str, token_code: &str, now: SystemTime) -> bool {
        self.forget_stale(now);
        let key = (serial_number.to_string(), token_code.to_string());
        if self.spent.contains_key(&key) {
            return false;
        }
        self.make_room();
        self.spent.insert(key, now);
        true
    }

    /// Whether `token_code` of `serial_number` is one a mint already validated \u2014 a READ, for a
    /// caller that only needs the answer.
    #[must_use]
    pub fn is_spent(&self, serial_number: &str, token_code: &str) -> bool {
        self.spent
            .contains_key(&(serial_number.to_string(), token_code.to_string()))
    }

    /// Forget every record whose code no verification could still accept: an expiry the clock
    /// has already made due, materialised here.
    fn forget_stale(&mut self, now: SystemTime) {
        self.spent
            .retain(|_, spent_at| now < *spent_at + PASS_CODE_REPLAY_WINDOW);
    }

    /// Make room for one more record once the cap is reached, oldest first.
    fn make_room(&mut self) {
        while self.spent.len() >= MAX_SPENT_PASS_CODES {
            let oldest = self
                .spent
                .iter()
                .min_by_key(|(_, spent_at)| **spent_at)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => {
                    self.spent.remove(&key);
                }
                None => return,
            }
        }
    }
}

/// Spend the pass code a satisfied MFA challenge presented, and answer the refusal a REPLAY of
/// one earns.
///
/// Asked by every mint that has just had an MFA challenge satisfied
/// ([`mfa_challenge_failure`] answering `None` for a request that presented one): the code is
/// marked spent against the device the request named, and a code the account has already
/// accepted is refused — a one-time pass code authenticates once, so a captured code must not
/// mint a second credential.
///
/// The refusal is the sentence AWS words a pass code it will not accept with
/// ([`MfaChallengeFailure::InvalidPassCode`]): a code the device has already spent is not one
/// it emits for this request either, and STS does not disclose which of the two a presented
/// code was.
///
/// `None` for a request that presents no challenge at all, and for the first presentation of a
/// code — the mint goes on in both cases.
pub fn spend_presented_pass_code(
    state: &mut StsState,
    serial_number: Option<&str>,
    token_code: Option<&str>,
    now: SystemTime,
) -> Option<MfaChallengeFailure> {
    let (Some(serial_number), Some(token_code)) = (serial_number, token_code) else {
        return None;
    };
    (!state
        .spent_pass_codes
        .spend(serial_number, token_code, now))
    .then_some(MfaChallengeFailure::InvalidPassCode)
}
