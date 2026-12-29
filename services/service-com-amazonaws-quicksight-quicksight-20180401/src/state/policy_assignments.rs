// SPDX-License-Identifier: CC0-1.0

//! The governance policies an account's principals hold: what a policy-assignment write
//! persists, and what every later read of one answers from.
//!
//! A principal can hold ONE policy of each policy type
//! (`smithy_query(query="doc", shape="PutPolicyAssignment")`), so the record is keyed by
//! `(AwsAccountId, PrincipalArn, PolicyType)` — the three things every operation of this
//! resource addresses an assignment by, whether it takes the type as a query parameter
//! (the read) or derives it from the policy the request names (the writes). Keying it by
//! the policy's ARN instead would let one principal hold two policies of the same type,
//! which is the rule's whole content.
//!
//! The policy type a `PolicyArn` belongs to is read from the ARN itself
//! ([`parse_governance_policy`]): the writes carry no `PolicyType` member, so the ARN is
//! the only thing that says which of the principal's policies a write replaces or removes.
//!
//! Each record carries the REVISION of the assignment and the instant it last changed.
//! The revision is what makes a conditional write safe: it starts at
//! [`FIRST_POLICY_ASSIGNMENT_REVISION`] when a principal is first assigned a policy of a
//! type and goes up by one on every later change to it, so a caller that read revision `n`
//! can tell its write apart from one that raced it. A write that changes nothing — the
//! principal already holds the very policy the request names — leaves both alone, because
//! nothing about the assignment changed.
//!
//! The wording of the refusals these writes raise lives in [`super::refusals`], beside
//! every other refusal template of this crate.

use super::*;

/// The `PolicyType` of a custom permissions profile, as the model's `PolicyType` enum
/// spells it.
/// Source: smithy_query(query="shape", shape="PolicyType").
pub const POLICY_TYPE_CUSTOM_PERMISSIONS: &str = "CUSTOM_PERMISSIONS";

/// The `PolicyType` of a limits profile, as the model's `PolicyType` enum spells it.
/// Source: smithy_query(query="shape", shape="PolicyType").
pub const POLICY_TYPE_LIMITS_PROFILE: &str = "LIMITS_PROFILE";

/// The revision an assignment carries when a principal is first assigned a policy of a
/// type: the smallest value the model's `Revision` admits (`range 1..`).
/// Source: smithy_query(query="shape", shape="Revision").
pub const FIRST_POLICY_ASSIGNMENT_REVISION: i64 = 1;

/// The error code a batch entry reports for a conflict, as the model documents the code
/// list of `BatchPutPolicyAssignmentError$ErrorCode` and
/// `BatchDeletePolicyAssignmentError$ErrorCode`.
/// Source: smithy_query(query="doc", shape="BatchPutPolicyAssignmentError", member="ErrorCode").
pub const BATCH_ENTRY_ERROR_CODE_CONFLICT: &str = "ConflictException";

/// The error code a batch entry reports for an entry that is not valid, from the same
/// documented code list as [`BATCH_ENTRY_ERROR_CODE_CONFLICT`].
pub const BATCH_ENTRY_ERROR_CODE_VALIDATION: &str = "ValidationException";

/// How many policy assignments this emulator holds in all before a write is refused.
///
/// Every part of the store key comes from the request — the account id is an `@httpLabel`
/// the caller chooses and both the principal and the policy are caller-supplied ARNs — so
/// this ceiling is what bounds the process, in the same way the other writes of this crate
/// bound theirs.
pub const MAX_POLICY_ASSIGNMENTS: usize = 10_000;

/// The governance policy one `PolicyArn` names, as [`parse_governance_policy`] read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GovernancePolicy<'a> {
    /// The ARN exactly as the caller wrote it: what the assignment stores and what every
    /// refusal names the policy by.
    pub arn: &'a str,
    /// The policy type the ARN's resource portion addresses, which is the type the
    /// assignment is held under.
    pub policy_type: &'static str,
    /// The policy's own id inside its account: a custom permissions profile's name, or a
    /// limits profile's `ProfileId`.
    pub resource_id: &'a str,
    /// The account the ARN names, which is the account that owns the policy.
    pub aws_account_id: &'a str,
}

/// Read `policy_arn` as the ARN of a governance policy of this service.
///
/// The six ARN fields come from [`::service_common::arn::parse_of`], the one parse of a
/// caller-supplied ARN, narrowed to this service's vendor namespace; only the resource
/// PORTION is read here, because its shape is this service's own.
///
/// Which policy type the resource portion addresses is what the writes need and nothing in
/// their input states: a resource portion under the custom permissions segment
/// ([`CUSTOM_PERMISSIONS_ARN_SEGMENT`]) names a custom permissions profile, and one whose
/// id is a limits profile's ([`is_limits_profile_id`]) names a limits profile. `None` for
/// a value that is no ARN of this service, or whose resource portion names neither kind of
/// governance policy — such a value addresses no policy this service can assign, so a
/// caller is told its request is invalid rather than having the policy filed under a type
/// guessed for it.
#[must_use]
pub fn parse_governance_policy(policy_arn: &str) -> Option<GovernancePolicy<'_>> {
    let arn = ::service_common::arn::parse_of(policy_arn, ARN_SERVICE)?;
    let resource_id = arn.resource.rsplit('/').next().unwrap_or(arn.resource);
    let policy_type = if arn.resource_type() == CUSTOM_PERMISSIONS_ARN_SEGMENT {
        POLICY_TYPE_CUSTOM_PERMISSIONS
    } else if is_limits_profile_id(resource_id) {
        POLICY_TYPE_LIMITS_PROFILE
    } else {
        return None;
    };
    Some(GovernancePolicy {
        arn: policy_arn,
        policy_type,
        resource_id,
        aws_account_id: arn.account,
    })
}

/// Whether `candidate` is a limits profile's `ProfileId`: the model's own pattern for one
/// (`^lp-[a-f0-9-]+$`), which is what tells a limits profile's ARN apart from any other
/// resource portion whatever segment it is written under.
/// Source: smithy_query(query="shape", shape="LimitsProfile") — member `profileId`.
#[must_use]
pub fn is_limits_profile_id(candidate: &str) -> bool {
    candidate.strip_prefix("lp-").is_some_and(|rest| {
        !rest.is_empty() && rest.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f' | '-'))
    })
}

/// The ARN segment of a user principal, as this crate's `user_arn` writes it.
const USER_PRINCIPAL_SEGMENT: &str = "user";

/// The ARN segment of a group principal, as this crate's `group_principal_id` writes it.
const GROUP_PRINCIPAL_SEGMENT: &str = "group";

/// The ARN segment of an account principal: the account itself, which a policy can be
/// assigned to the same way a user or a group can.
const ACCOUNT_PRINCIPAL_SEGMENT: &str = "account";

/// The `PrincipalType` a `PrincipalArn` names: the kind of principal its resource portion
/// addresses.
///
/// `None` for an ARN whose resource portion names none of the three kinds the model's
/// enum declares — `PrincipalArn` admits any ARN (`^arn:.+$`), so nothing is reported for
/// one the enum has no member for.
/// Source: smithy_query(query="shape", shape="PrincipalType").
#[must_use]
pub fn principal_type_of(principal_arn: &str) -> Option<&'static str> {
    let arn = ::service_common::arn::parse_of(principal_arn, ARN_SERVICE)?;
    match arn.resource_type() {
        USER_PRINCIPAL_SEGMENT => Some("USER"),
        GROUP_PRINCIPAL_SEGMENT => Some("GROUP"),
        ACCOUNT_PRINCIPAL_SEGMENT => Some("ACCOUNT"),
        _ => None,
    }
}

/// One principal that holds a policy, as
/// [`ComAmazonawsQuicksightQuicksight20180401State::principals_for_policy`] reports it.
#[derive(Debug, Clone, Copy)]
pub struct PolicyHolder<'a> {
    /// The principal the assignment is held under, which is the ARN a write carried.
    pub principal_arn: &'a str,
    /// The assignment itself: the policy, its revision and when it last changed.
    pub record: &'a PolicyAssignmentRecord,
}

/// A stored policy assignment: the policy a principal holds of one type, the revision that
/// assignment is at, and when it last changed.
#[derive(Debug, Clone)]
pub struct PolicyAssignmentRecord {
    /// The ARN of the policy the principal holds, as the write that assigned it carried it.
    pub policy_arn: String,
    /// The revision this assignment is at — [`FIRST_POLICY_ASSIGNMENT_REVISION`] for the
    /// first policy of its type, one more than the previous revision on every change after
    /// that.
    pub revision: i64,
    /// The instant the assignment last changed, which is what a read reports as
    /// `UpdatedAt`.
    pub updated_at: SystemTime,
}

/// What a write left behind: the policy the principal had of this type before it, and the
/// revision the assignment is at after it.
#[derive(Debug, Clone)]
pub struct AssignedPolicy {
    /// The policy this write replaced, and `None` when the principal had no policy of this
    /// type before it — which is exactly when the model documents `ReplacedPolicyArn` as
    /// absent.
    /// Source: smithy_query(query="operation", operation="PutPolicyAssignment").
    pub replaced_policy_arn: Option<String>,
    /// The revision the assignment is at after this write.
    pub revision: i64,
}

/// Why a policy-assignment write was refused.
///
/// The service answers every one of them with the same text
/// ([`POLICY_ASSIGNMENT_CONFLICT_MESSAGE`]), so what the variants carry is which condition
/// refused the write — for the code that raises it and the tests that pin it, not for the
/// wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyAssignmentConflict {
    /// The principal does not hold the `ExistingPolicyArn` the request expected of this
    /// policy type.
    ExistingPolicy,
    /// The assignment has changed since the `Revision` the request was conditioned on.
    StaleRevision,
    /// The principal holds a DIFFERENT policy of the type the policy named belongs to, so a
    /// removal would take away an assignment the request did not name.
    OtherPolicyHeld,
}

impl PolicyAssignmentConflict {
    /// The message this conflict carries on the wire: the one sentence the service words
    /// every conflicted policy-assignment write with, whether it was the single write or
    /// one entry of a batch.
    #[must_use]
    pub fn message(self) -> String {
        POLICY_ASSIGNMENT_CONFLICT_MESSAGE.to_string()
    }
}

/// Why a write of a policy assignment was refused: the request's own conditions, or the
/// store already holding as many assignments as it will.
///
/// Both the single write and one entry of a batch are refused through this, so the two
/// paths cannot disagree about when a write is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyAssignmentRefusal {
    /// A condition the request stated does not hold against the assignment found.
    Conflict(PolicyAssignmentConflict),
    /// This emulator already holds [`MAX_POLICY_ASSIGNMENTS`] assignments, and this write
    /// would add one more.
    CeilingReached,
}

impl PolicyAssignmentRefusal {
    /// The message this refusal carries, on the single write's modelled error and in a
    /// batch entry's `ErrorMessage` alike.
    #[must_use]
    pub fn message(self) -> String {
        match self {
            Self::Conflict(conflict) => conflict.message(),
            Self::CeilingReached => policy_assignment_ceiling_message(),
        }
    }

    /// The `ErrorCode` a batch entry refused this way reports, from the list the model
    /// documents for it.
    #[must_use]
    pub fn batch_error_code(self) -> &'static str {
        match self {
            Self::Conflict(_) => BATCH_ENTRY_ERROR_CODE_CONFLICT,
            Self::CeilingReached => BATCH_ENTRY_ERROR_CODE_VALIDATION,
        }
    }
}

impl ComAmazonawsQuicksightQuicksight20180401State {
    /// The policy `principal_arn` holds of `policy_type` in `aws_account_id`, or `None`
    /// when it holds none — the record every read of that assignment answers from.
    pub fn policy_assignment(
        &self,
        aws_account_id: &str,
        principal_arn: &str,
        policy_type: &str,
    ) -> Option<&PolicyAssignmentRecord> {
        self.policy_assignments.get(&(
            aws_account_id.to_string(),
            principal_arn.to_string(),
            policy_type.to_string(),
        ))
    }

    /// Assign `policy` to `principal_arn`, replacing whatever policy of the same type the
    /// principal held.
    ///
    /// The write is conditional on what the caller read: `existing_policy_arn` requires the
    /// principal to hold that very policy of this type, and `revision` requires the
    /// assignment to still be at that revision. A condition that does not hold refuses the
    /// write and changes nothing. With both conditions met — or neither stated — a
    /// principal that already holds the very policy named keeps its revision, because
    /// nothing about the assignment changed.
    ///
    /// A write that would ADD an assignment is refused once this emulator holds
    /// [`MAX_POLICY_ASSIGNMENTS`] of them: every part of the key is caller-supplied, so the
    /// bound lives here, where every path that inserts one passes through it. Replacing an
    /// assignment the store already holds adds no record and is never refused for it.
    pub fn assign_policy(
        &mut self,
        aws_account_id: &str,
        principal_arn: &str,
        policy: &GovernancePolicy<'_>,
        existing_policy_arn: Option<&str>,
        revision: Option<i64>,
        now: SystemTime,
    ) -> Result<AssignedPolicy, PolicyAssignmentRefusal> {
        let held = self
            .policy_assignment(aws_account_id, principal_arn, policy.policy_type)
            .cloned();
        check_conditions(held.as_ref(), existing_policy_arn, revision)
            .map_err(PolicyAssignmentRefusal::Conflict)?;

        let replaced_policy_arn = held.as_ref().map(|record| record.policy_arn.clone());
        // The principal already holds the very policy named: the request succeeds and
        // makes no change, so the revision it reports is the one the assignment is
        // already at.
        if let Some(record) = held
            .as_ref()
            .filter(|record| record.policy_arn == policy.arn)
        {
            return Ok(AssignedPolicy {
                replaced_policy_arn,
                revision: record.revision,
            });
        }

        let revision = held.as_ref().map_or(FIRST_POLICY_ASSIGNMENT_REVISION, |record| {
            record.revision.saturating_add(1)
        });
        // Every part of the key comes from the request — the account id is an `@httpLabel`
        // the caller chooses and both the principal and the policy are caller-written ARNs
        // — so a write that ADDS an assignment is what the total-records ceiling bounds. A
        // replacement writes over a key the store already holds, so it adds none.
        if held.is_none() && self.policy_assignments.len() >= MAX_POLICY_ASSIGNMENTS {
            return Err(PolicyAssignmentRefusal::CeilingReached);
        }
        self.policy_assignments.insert(
            (
                aws_account_id.to_string(),
                principal_arn.to_string(),
                policy.policy_type.to_string(),
            ),
            PolicyAssignmentRecord {
                policy_arn: policy.arn.to_string(),
                revision,
                updated_at: now,
            },
        );
        Ok(AssignedPolicy {
            replaced_policy_arn,
            revision,
        })
    }

    /// Remove `policy` from `principal_arn`.
    ///
    /// The removal happens only if the principal currently holds that very policy: a
    /// principal holding no policy of the type is already in the state the request asks
    /// for, so the call succeeds and changes nothing, while a principal holding a
    /// DIFFERENT policy of the same type is a conflict — removing it would take away an
    /// assignment the caller did not name. `revision` conditions the removal the same way
    /// it conditions an assignment.
    pub fn unassign_policy(
        &mut self,
        aws_account_id: &str,
        principal_arn: &str,
        policy: &GovernancePolicy<'_>,
        revision: Option<i64>,
    ) -> Result<(), PolicyAssignmentConflict> {
        let held = self
            .policy_assignment(aws_account_id, principal_arn, policy.policy_type)
            .cloned();
        let Some(record) = held else {
            return Ok(());
        };
        if record.policy_arn != policy.arn {
            return Err(PolicyAssignmentConflict::OtherPolicyHeld);
        }
        if revision.is_some_and(|expected| expected != record.revision) {
            return Err(PolicyAssignmentConflict::StaleRevision);
        }
        self.policy_assignments.remove(&(
            aws_account_id.to_string(),
            principal_arn.to_string(),
            policy.policy_type.to_string(),
        ));
        Ok(())
    }

    /// The display name of the policy a stored assignment names, or `None` when this store
    /// holds no record of that policy — which is when the model documents
    /// `GetPolicyAssignmentResponse$PolicyName` as absent ("the name can't be retrieved").
    ///
    /// A custom permissions profile's display name is the name it is held under, so it is
    /// read from the profile the ARN addresses rather than from the ARN itself: an
    /// assignment of a policy nothing created reports no name.
    /// Source: smithy_query(query="operation", operation="GetPolicyAssignment").
    pub fn policy_display_name(&self, policy_arn: &str) -> Option<String> {
        let policy = parse_governance_policy(policy_arn)?;
        if policy.policy_type != POLICY_TYPE_CUSTOM_PERMISSIONS {
            return None;
        }
        self.custom_permissions(policy.aws_account_id, policy.resource_id)
            .filter(|profile| profile.arn == policy_arn)
            .map(|profile| profile.custom_permissions_name.clone())
    }

    /// Whether this store holds the policy `policy` names — the question
    /// `ListPrincipalsForPolicy` answers `ResourceNotFoundException` for when the answer is
    /// no.
    /// Source: smithy_query(query="doc", shape="ListPrincipalsForPolicy").
    ///
    /// A policy exists here if this store holds the record the ARN addresses, or if any
    /// principal holds it: a custom permissions profile is held under its name in its
    /// account, so the ARN is resolved against that record and then compared in full, the
    /// way every other ARN-resolving read of this store works — and an assignment of a
    /// policy is itself evidence that the policy is there, which is what keeps this read
    /// and the writes of the same resource from disagreeing about one ARN.
    pub fn governance_policy_exists(&self, policy: &GovernancePolicy<'_>) -> bool {
        let profile_held = policy.policy_type == POLICY_TYPE_CUSTOM_PERMISSIONS
            && self
                .custom_permissions(policy.aws_account_id, policy.resource_id)
                .is_some_and(|profile| profile.arn == policy.arn);
        profile_held
            || self
                .policy_assignments
                .values()
                .any(|record| record.policy_arn == policy.arn)
    }

    /// Every principal of `aws_account_id` that holds `policy`, ordered by principal ARN.
    ///
    /// The order is the principals' own, so it does not depend on how the store is laid
    /// out: that is what lets a page be resumed after the last principal it reported
    /// ([`page_of`]) rather than after an index a later write could shift.
    pub fn principals_for_policy<'a>(
        &'a self,
        aws_account_id: &str,
        policy: &GovernancePolicy<'_>,
    ) -> Vec<PolicyHolder<'a>> {
        let mut holders: Vec<PolicyHolder<'a>> = self
            .policy_assignments
            .iter()
            .filter(|(key, record)| {
                key.0 == aws_account_id
                    && key.2 == policy.policy_type
                    && record.policy_arn == policy.arn
            })
            .map(|(key, record)| PolicyHolder {
                principal_arn: key.1.as_str(),
                record,
            })
            .collect();
        holders.sort_by(|left, right| left.principal_arn.cmp(right.principal_arn));
        holders
    }
}

/// The conditions a conditional write states, checked against the assignment the principal
/// currently holds — the one place the `ExistingPolicyArn` and `Revision` members of every
/// policy-assignment write are read, so a batch entry is conditioned exactly as the
/// single-principal call is.
fn check_conditions(
    held: Option<&PolicyAssignmentRecord>,
    existing_policy_arn: Option<&str>,
    revision: Option<i64>,
) -> Result<(), PolicyAssignmentConflict> {
    if let Some(expected) = existing_policy_arn {
        if !held.is_some_and(|record| record.policy_arn == expected) {
            return Err(PolicyAssignmentConflict::ExistingPolicy);
        }
    }
    if let Some(expected) = revision {
        if !held.is_some_and(|record| record.revision == expected) {
            return Err(PolicyAssignmentConflict::StaleRevision);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Which policy type a `PolicyArn` names is read from the ARN itself, because no write
    /// of this resource carries a `PolicyType`. The rows span what that reading
    /// generalises over: the custom permissions segment this crate writes, a limits
    /// profile's id under the segments such an ARN can be written with, and the values
    /// that name no governance policy at all.
    #[test]
    fn a_policy_arn_names_the_type_its_resource_portion_addresses() {
        let rows: [(&str, &str, Option<&str>); 9] = [
            (
                "the custom permissions profile this crate's ARN builder writes",
                "arn:aws:quicksight:us-west-2:000000000000:custompermissions/analyst-profile",
                Some(POLICY_TYPE_CUSTOM_PERMISSIONS),
            ),
            (
                "a custom permissions name carrying the separators its pattern admits",
                "arn:aws:quicksight:eu-central-1:210987654321:custompermissions/ops+team=east,v1.2@dept_a-b",
                Some(POLICY_TYPE_CUSTOM_PERMISSIONS),
            ),
            (
                "a limits profile under a hyphenated segment",
                "arn:aws:quicksight:us-west-2:000000000000:limits-profile/lp-0a1b2c3d",
                Some(POLICY_TYPE_LIMITS_PROFILE),
            ),
            (
                "a limits profile whose id carries every character its pattern admits",
                "arn:aws:quicksight:us-west-2:000000000000:limitsprofile/lp-0123456789abcdef-0",
                Some(POLICY_TYPE_LIMITS_PROFILE),
            ),
            (
                "a limits profile in another partition",
                "arn:aws-cn:quicksight:cn-north-1:000000000000:limits-profile/lp-1",
                Some(POLICY_TYPE_LIMITS_PROFILE),
            ),
            (
                "a value that is no ARN",
                "analyst-profile",
                None,
            ),
            (
                "an ARN of another vendor",
                "arn:aws:iam::000000000000:policy/ReadOnlyAccess",
                None,
            ),
            (
                "another kind of resource of this service",
                "arn:aws:quicksight:us-west-2:000000000000:dashboard/sales",
                None,
            ),
            (
                "an id one character past the limits profile prefix",
                "arn:aws:quicksight:us-west-2:000000000000:limits-profile/lp-",
                None,
            ),
        ];

        for (case, policy_arn, expected) in rows {
            let parsed = parse_governance_policy(policy_arn);
            let policy_type = parsed.map(|policy| policy.policy_type);
            assert_eq!(
                policy_type, expected,
                "case {case:?}: expected {expected:?} for {policy_arn:?}, got {policy_type:?}"
            );
            if let Some(policy) = parsed {
                assert_eq!(
                    policy.arn, policy_arn,
                    "case {case:?}: the policy keeps the ARN as the caller wrote it, got \
                     {:?}",
                    policy.arn
                );
                assert!(
                    !policy.resource_id.is_empty(),
                    "case {case:?}: expected the policy's own id, got an empty one"
                );
            }
        }
    }

    /// The first assignment of a type starts at revision 1, a replacement raises it by
    /// one, and a write that assigns the policy already held changes neither the policy nor
    /// the revision — the arithmetic every conditional write is checked against.
    #[test]
    fn a_replacement_raises_the_revision_and_an_unchanged_assignment_keeps_it() {
        let mut state = ComAmazonawsQuicksightQuicksight20180401State::default();
        let first = "arn:aws:quicksight:us-west-2:000000000000:custompermissions/first";
        let second = "arn:aws:quicksight:us-west-2:000000000000:custompermissions/second";
        let principal = "arn:aws:quicksight:us-west-2:000000000000:user/default/analyst";
        let policies = [first, second, second];
        let expected_revisions = [1, 2, 2];
        let now = SystemTime::UNIX_EPOCH;

        for (step, (policy_arn, expected)) in policies.iter().zip(expected_revisions).enumerate() {
            let policy = parse_governance_policy(policy_arn)
                .unwrap_or_else(|| panic!("step {step}: {policy_arn} names a governance policy"));
            let assigned = state
                .assign_policy("000000000000", principal, &policy, None, None, now)
                .unwrap_or_else(|conflict| {
                    panic!("step {step}: an unconditional write is never refused: {conflict:?}")
                });
            assert_eq!(
                assigned.revision, expected,
                "step {step}: expected revision {expected}, got {}",
                assigned.revision
            );
            let held = state
                .policy_assignment("000000000000", principal, POLICY_TYPE_CUSTOM_PERMISSIONS)
                .map(|record| record.policy_arn.clone());
            assert_eq!(
                held.as_deref(),
                Some(*policy_arn),
                "step {step}: expected {policy_arn} to be held, got {held:?}"
            );
        }
    }

    /// The store is bounded: once it holds as many assignments as it will, a write that
    /// would ADD one is refused, while a write that replaces an assignment it already holds
    /// still lands — the ceiling bounds records, not revisions.
    #[test]
    fn the_store_refuses_a_write_that_would_add_one_assignment_too_many() {
        let mut state = ComAmazonawsQuicksightQuicksight20180401State::default();
        let account = "000000000000";
        let policy_arn = "arn:aws:quicksight:us-west-2:000000000000:custompermissions/first";
        let replacement_arn = "arn:aws:quicksight:us-west-2:000000000000:custompermissions/second";
        let policy = parse_governance_policy(policy_arn).expect("a governance policy ARN");
        let replacement =
            parse_governance_policy(replacement_arn).expect("a governance policy ARN");
        let principal_of = |index: usize| {
            format!("arn:aws:quicksight:us-west-2:000000000000:user/default/u{index}")
        };

        // Fill the store to its ceiling through the write itself, so what is pinned is the
        // bound that write enforces.
        for index in 0..MAX_POLICY_ASSIGNMENTS {
            let principal = principal_of(index);
            let assigned = state.assign_policy(
                account,
                &principal,
                &policy,
                None,
                None,
                SystemTime::UNIX_EPOCH,
            );
            assert!(
                assigned.is_ok(),
                "write {index} of {MAX_POLICY_ASSIGNMENTS} must be admitted, got {assigned:?}"
            );
        }
        assert_eq!(
            state.policy_assignments.len(),
            MAX_POLICY_ASSIGNMENTS,
            "the store holds exactly its ceiling, got {}",
            state.policy_assignments.len()
        );

        // One principal past the ceiling adds a record, so it is refused and stores
        // nothing.
        let past_the_ceiling = principal_of(MAX_POLICY_ASSIGNMENTS);
        let refused = state.assign_policy(
            account,
            &past_the_ceiling,
            &policy,
            None,
            None,
            SystemTime::UNIX_EPOCH,
        );
        assert_eq!(
            refused.err(),
            Some(PolicyAssignmentRefusal::CeilingReached),
            "a write past the ceiling is refused for it"
        );
        assert_eq!(
            state.policy_assignments.len(),
            MAX_POLICY_ASSIGNMENTS,
            "the refused write stored nothing, got {}",
            state.policy_assignments.len()
        );

        // A replacement of an assignment the store already holds adds no record, so the
        // ceiling does not refuse it.
        let replaced = state
            .assign_policy(
                account,
                &principal_of(0),
                &replacement,
                None,
                None,
                SystemTime::UNIX_EPOCH,
            )
            .expect("a replacement adds no record, so the ceiling admits it");
        assert_eq!(
            (replaced.revision, replaced.replaced_policy_arn.as_deref()),
            (2, Some(policy_arn)),
            "the replacement is at revision 2 and reports what it replaced, got {replaced:?}"
        );
    }
}
