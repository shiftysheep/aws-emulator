// SPDX-License-Identifier: CC0-1.0

//! Joining a database to an Active Directory DOMAIN: the one reading of `DomainIAMRoleName`
//! every operation that takes one shares, and the one resolution of the `Domain` a request
//! MOVES a database to.
//!
//! A join names two things, and each is resolved against the plane that OWNS it: the DOMAIN,
//! which is AWS Directory Service's directory ([`check_domain_is_held`]), and the ROLE Amazon
//! RDS makes its calls to that service under ([`check_domain_join_role`]). Neither is
//! taken on trust, because a join that names something no plane holds is a domain membership
//! this emulator could never serve.
//!
//! The ROLE half is taken FIRST, and it is taken for every request that names a directory to
//! join: a join with no `DomainIAMRoleName` at all has nothing to make its Directory Service
//! calls under, so it is refused as the role not being valid before the directory id is
//! resolved at all. Only a request whose role half has passed reaches the directory lookup,
//! which keeps "no role supplied" and "no such directory" two distinguishable answers.
//!
//! `DomainIAMRoleName` is "the name of the IAM role to use when making API calls to the
//! Directory Service", so the role named there is one Amazon RDS has to be able to TAKE ON
//! for the Directory Service integration: the trust policy it carries has to let that
//! integration's service principal assume it ([`DOMAIN_JOIN_SERVICE_PRINCIPAL`], the principal
//! the trust relationship published for a Kerberos domain join grants `sts:AssumeRole` to).
//! A role that trusts some other principal — the Amazon RDS principal an ASSOCIATED role
//! trusts included ([`super::RDS_SERVICE_PRINCIPAL`]) — leaves the join with nothing to act
//! under, so the request that named it is refused and the database's domain membership is
//! left exactly as it was.
//!
//! The question is the same one `AddRoleToDBCluster`'s role is held to
//! ([`super::check_cluster_role_trust`]), asked about the principal THIS integration acts
//! under and about a role named by NAME rather than by ARN; both go to the one reading of a
//! role's trust in [`::service_common::iam_role`], so a role two operations resolve cannot be
//! judged differently.
//!
//! The grounds are [`::service_common::iam_role::held_role_is_unassumable`]'s: only the trust
//! document IAM returned for a role it HOLDS refuses. A domain role is routinely provisioned
//! out of band, so a name this account's IAM holds nothing under is evidence about this store
//! rather than about the role, and an emulator with no IAM beside this one, and an answer this
//! could not read, establish nothing either.
//!
//! What a database RECORDS of a join is [`DomainJoin`]: the directory it is a member of, which
//! is one the account holds because every other value is refused before the record is written,
//! and the instant the join comes into force, which is what its `Status` reports. A request
//! that names no directory records NO membership at all, so the membership list a database
//! reports is exactly the directories it joined.

use super::*;

/// The service principal a `DomainIAMRoleName` role has to let assume it: the Directory
/// Service integration of Amazon RDS, `directoryservice.rds.amazonaws.com`.
///
/// Source: the trust relationship published for the role a Kerberos domain join uses
/// ("Create and configure an IAM role", Kerberos authentication, Amazon Aurora User Guide /
/// Amazon RDS User Guide), which grants `sts:AssumeRole` to that principal — the identity the
/// API calls this role is named for ("the name of the IAM role to use when making API calls
/// to the Directory Service") are made under.
pub const DOMAIN_JOIN_SERVICE_PRINCIPAL: &str = "directoryservice.rds.amazonaws.com";

/// What a request whose `DomainIAMRoleName` names a role the Directory Service integration
/// cannot act under is refused with, the Query API's `InvalidParameterCombination`.
///
/// ONE fixed sentence, with NO variable part: it names neither the role the request carried
/// nor the principal the trust policy is missing. Amazon RDS reports the role half of a join
/// as the value not being a usable one — "please check that the role exists and has the
/// correct policies" — so a role the integration cannot assume and a role that is not there
/// at all are reported the same way, and the cardinality of the text stays at one for a client
/// matching on it.
pub const DOMAIN_IAM_ROLE_NOT_VALID_MESSAGE: &str =
    "IAM role provided is not valid, please check that the role exists and has the correct \
     policies";

/// The ARN of the role a `DomainIAMRoleName` names.
///
/// The member carries the NAME of a role of the account whose request it is — there is no
/// account field in it to read — so the ARN is that account's
/// ([`::emulator_server::emulator_account_id`]) with the name as its `role/` resource. A value
/// that is already the ARN of a role of this account stands as it is, so a client that sends
/// the role's ARN resolves the same role as one that sends its name.
#[must_use]
pub fn domain_iam_role_arn(domain_iam_role_name: &str) -> String {
    if ::service_common::iam_role::role_name(domain_iam_role_name).is_some() {
        return domain_iam_role_name.to_string();
    }
    format!(
        "arn:aws:iam::{}:role/{}",
        ::emulator_server::emulator_account_id(),
        domain_iam_role_name.trim_start_matches('/')
    )
}

/// Hold the ROLE half of the domain join a request asks for: `Ok` for a request that joins no
/// domain and names no role, and for a join whose role the Directory Service integration can
/// assume, and otherwise the sentence the request is refused with
/// ([`DOMAIN_IAM_ROLE_NOT_VALID_MESSAGE`]).
///
/// A join is only PERFORMABLE under a role, because every call it takes is made under one
/// ("the name of the IAM role to use when making API calls to the Directory Service"), so a
/// request that names a directory to join ([`domain_names_a_directory`]) and no role at all is
/// as unusable as one naming a role the integration cannot act under — Amazon RDS reports both
/// as the role not being a valid one, the single sentence
/// [`DOMAIN_IAM_ROLE_NOT_VALID_MESSAGE`] carries.
///
/// Asked BEFORE anything is written, so a join Amazon RDS could never perform leaves the
/// database's domain membership exactly as it was — and BEFORE the domain itself is resolved
/// ([`check_domain_is_held`]), the order Amazon RDS takes the two halves of a join in: a
/// request missing the role half never reaches the directory lookup, so a caller can tell an
/// incomplete join apart from a directory the account holds none of.
pub async fn check_domain_join_role(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    domain: Option<&str>,
    domain_iam_role_name: Option<&str>,
) -> Result<(), &'static str> {
    // An empty value names no role to ask IAM about, exactly as an absent member does.
    let Some(named) = domain_iam_role_name.filter(|name| !name.is_empty()) else {
        // Nothing names a role — which is a complete request only where nothing asks for a
        // join either. A `Domain` that NAMES a directory does ask for one.
        if domain_names_a_directory(domain) {
            return Err(DOMAIN_IAM_ROLE_NOT_VALID_MESSAGE);
        }
        return Ok(());
    };
    if ::service_common::iam_role::held_role_is_unassumable(
        ctx,
        region,
        &domain_iam_role_arn(named),
        DOMAIN_JOIN_SERVICE_PRINCIPAL,
    )
    .await
    {
        return Err(DOMAIN_IAM_ROLE_NOT_VALID_MESSAGE);
    }
    Ok(())
}

/// The value a `Domain` carries to take the database OUT of its current domain rather than to
/// name one: "Specify `none` to remove the cluster from its current domain"
/// (`ModifyDBClusterMessage$Domain`, `ModifyDBInstanceMessage$Domain`).
///
/// It names no directory, so it is not resolved against the account's directories.
pub const DOMAIN_REMOVAL_VALUE: &str = "none";

/// Whether the `Domain` a request carries NAMES a directory to join, which is what makes the
/// request ask for a domain join at all.
///
/// An absent or empty member asks for nothing, and the removal value
/// ([`DOMAIN_REMOVAL_VALUE`]) asks for the database to be taken OUT of its domain rather than
/// put into one — neither names a directory, so neither is a join, and the one reading is
/// shared by both halves a join is held to ([`check_domain_join_role`],
/// [`check_domain_is_held`]).
#[must_use]
pub fn domain_names_a_directory(domain: Option<&str>) -> bool {
    domain.is_some_and(|value| !value.is_empty() && value != DOMAIN_REMOVAL_VALUE)
}

/// What a request naming a `Domain` the account holds no directory for is refused with: the
/// modelled `DomainNotFoundFault`, which is "Domain doesn't refer to an existing Active
/// Directory domain".
///
/// The fixed text is "Requested domain " and " does not exist"; the VARIABLE part is the
/// directory id the request carried, copied verbatim, so a caller matching the sentence
/// against what it sent finds it there.
#[must_use]
pub fn requested_domain_not_found_message(domain: &str) -> String {
    format!("Requested domain {domain} does not exist")
}

/// The SHARED AD directory inventory in the engine this service is mounted on: call it with a
/// handler's `&*self.engine`.
///
/// A directory is AWS Directory Service's resource — that plane creates one
/// (`ds:CreateDirectory`, `ds:CreateMicrosoftAD`, `ds:ConnectDirectory`) and deletes it
/// (`ds:DeleteDirectory`) — and the record it publishes for every other service of this
/// emulator to read is this inventory, so a directory a client created a moment ago is one a
/// join can name and one it deleted stops being one at once. Nothing is cached here and this
/// service keeps no copy of another plane's resources.
///
/// `None` for an engine that carries none, which is an engine no directory can have been
/// created on either.
#[must_use]
pub fn ad_directory_inventory<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<::service_common::ad_directories::AdDirectoryInventory>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(
            ::engine::InMemoryEngine::state::<
                ::service_common::ad_directories::AdDirectoryInventory,
            >,
        )
}

/// Whether the account holds the directory `domain` names, as the plane that creates
/// directories recorded it ([`ad_directory_inventory`]).
///
/// HELD, not yet in service: the fault this answers is "Domain doesn't refer to an existing
/// Active Directory domain", so a directory whose build is still running exists, while one
/// `ds:DeleteDirectory` has taken away does not.
#[must_use]
pub fn account_holds_directory<Eng: Send + Sync + 'static>(engine: &Eng, domain: &str) -> bool {
    ad_directory_inventory(engine).is_some_and(|inventory| inventory.lock().holds(domain))
}

/// Hold the `Domain` a request MOVES the database to against the directories the account has:
/// `Ok` for a request that names none, for the value that takes it out of its domain
/// ([`DOMAIN_REMOVAL_VALUE`]) and for a directory the account holds, and otherwise the
/// sentence the request is refused with ([`requested_domain_not_found_message`]).
///
/// "The domain must be created prior to this operation" (`ModifyDBClusterMessage$Domain`) /
/// "You must create the domain before this operation" (`ModifyDBInstanceMessage$Domain`): the
/// member that MOVES a database to a domain states the precondition, so the directory is
/// resolved against the plane that owns directories before the membership is written —
/// otherwise the database would report a domain nothing can ever serve.
///
/// LOCK ORDER: the inventory is taken and released here, with no store of this service held.
pub fn check_domain_is_held<Eng: Send + Sync + 'static>(
    engine: &Eng,
    domain: Option<&str>,
) -> Result<(), String> {
    if !domain_names_a_directory(domain) {
        return Ok(());
    }
    let named = domain.unwrap_or_default();
    if account_holds_directory(engine, named) {
        return Ok(());
    }
    Err(requested_domain_not_found_message(named))
}

/// The `DomainMembership$Status` of a join that is IN FORCE: the database is a member of the
/// directory.
///
/// Source: `DomainMembership$Status` — "The status of the Active Directory Domain membership
/// for the DB instance or cluster. Values include `joined`, `pending-join`, `failed`, and so
/// on."
pub const DOMAIN_MEMBERSHIP_JOINED: &str = "joined";

/// The `DomainMembership$Status` of a join this service has ACCEPTED and its clock has not
/// brought into force yet — the transitional value of the same published list.
pub const DOMAIN_MEMBERSHIP_PENDING_JOIN: &str = "pending-join";

/// What a database records of the domain it JOINED: the directory it is a member of, and the
/// instant that membership comes into force.
///
/// A record of this kind exists only where a request named a directory to join: the value that
/// names none — an absent member, an empty one, and the value that takes the database OUT of
/// its domain — records nothing ([`Self::requested`]), and a directory the account holds none
/// of never reaches a record at all, because the request naming it is refused first
/// ([`check_domain_is_held`]). So the memberships a database reports are exactly the
/// directories it joined, and a client polling `DomainMemberships` to learn whether a database
/// is Kerberos-joined is answered from the join rather than from the string a request carried.
#[derive(Debug, Clone)]
pub struct DomainJoin {
    /// The `DirectoryId` of the directory the database is a member of.
    directory_id: String,
    /// When the join comes into force, the span this service owes every transition
    /// ([`STATUS_TRANSITION_DELAY`]) after the call that asked for it. Nothing sleeps for it:
    /// the instant is stored and [`Self::status`] reads it, so a caller that reads straight
    /// after the call sees the join still outstanding.
    in_force_at: Instant,
}

impl DomainJoin {
    /// The join a request carrying `domain` records, and `None` where that value names no
    /// directory to join ([`domain_names_a_directory`]).
    #[must_use]
    pub fn requested(domain: Option<&str>) -> Option<Self> {
        if !domain_names_a_directory(domain) {
            return None;
        }
        Some(Self {
            directory_id: domain.unwrap_or_default().to_string(),
            in_force_at: Instant::now() + STATUS_TRANSITION_DELAY,
        })
    }

    /// The directory this membership is OF, as the request named it.
    #[must_use]
    pub fn directory_id(&self) -> &str {
        &self.directory_id
    }

    /// `DomainMembership$Status` as it stands: [`DOMAIN_MEMBERSHIP_PENDING_JOIN`] until this
    /// service's clock brings the join into force, and [`DOMAIN_MEMBERSHIP_JOINED`] from then
    /// on — where this join stands, never a constant.
    #[must_use]
    pub fn status(&self) -> &'static str {
        if Instant::now() >= self.in_force_at {
            DOMAIN_MEMBERSHIP_JOINED
        } else {
            DOMAIN_MEMBERSHIP_PENDING_JOIN
        }
    }

    /// The `DomainMembership` the database reports for this join, with the role its calls to
    /// the Directory Service are made under where the record holds one.
    #[must_use]
    pub fn to_wire(&self, iam_role_name: Option<String>) -> DomainMembership {
        DomainMembership {
            domain: Some(self.directory_id.clone()),
            status: Some(self.status().to_string()),
            iam_role_name,
            ..DomainMembership::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One case: where the clock stands relative to the instant a join comes into force, and
    /// the status the membership reports there.
    #[derive(Debug)]
    struct StatusCase {
        case: &'static str,
        /// Seconds from the instant the join is in force, negative for a read before it.
        from_in_force: i64,
        expected: &'static str,
    }

    /// RULE: a membership's `Status` is WHERE ITS JOIN STANDS — the published transitional value
    /// until the instant the join comes into force, and `joined` from that instant on — never a
    /// constant. Driven by placing the in-force instant around a fixed read, which is what makes
    /// the assertion independent of how fast the host runs.
    #[test]
    fn a_memberships_status_follows_the_joins_progress() {
        let cases = [
            StatusCase {
                case: "a read long before the join comes into force",
                from_in_force: -3600,
                expected: DOMAIN_MEMBERSHIP_PENDING_JOIN,
            },
            StatusCase {
                case: "a read a second before it",
                from_in_force: -1,
                expected: DOMAIN_MEMBERSHIP_PENDING_JOIN,
            },
            StatusCase {
                case: "a read at the instant itself",
                from_in_force: 0,
                expected: DOMAIN_MEMBERSHIP_JOINED,
            },
            StatusCase {
                case: "a read a second after it",
                from_in_force: 1,
                expected: DOMAIN_MEMBERSHIP_JOINED,
            },
            StatusCase {
                case: "a read long after it",
                from_in_force: 3600,
                expected: DOMAIN_MEMBERSHIP_JOINED,
            },
        ];
        for case in &cases {
            let now = Instant::now();
            let in_force_at = if case.from_in_force < 0 {
                now + Duration::from_secs(case.from_in_force.unsigned_abs())
            } else {
                now - Duration::from_secs(case.from_in_force.unsigned_abs())
            };
            let join = DomainJoin {
                directory_id: "d-1234567890".to_string(),
                in_force_at,
            };
            let status = join.status();
            assert_eq!(
                status, case.expected,
                "case {:?}: expected the status {:?}, got {status:?}",
                case.case, case.expected
            );
            // And the membership the database reports carries that same status, beside the
            // directory the join is OF.
            let membership = join.to_wire(Some("emu-domain-role".to_string()));
            assert_eq!(
                membership.status.as_deref(),
                Some(case.expected),
                "case {:?}: the reported membership must carry the join's status, got \
                 {membership:?}",
                case.case
            );
            assert_eq!(
                membership.domain.as_deref(),
                Some(join.directory_id()),
                "case {:?}: the reported membership must name the directory joined, got \
                 {membership:?}",
                case.case
            );
        }
    }

    /// RULE: a membership exists only where the request named a DIRECTORY to join — the value
    /// that takes a database out of its domain, an empty member and an absent one record none.
    #[test]
    fn only_a_value_naming_a_directory_records_a_membership() {
        for (case, domain, expected) in [
            ("a directory id", Some("d-1234567890"), true),
            ("another directory id", Some("d-abcdefabcd"), true),
            ("the removal value", Some(DOMAIN_REMOVAL_VALUE), false),
            ("an empty member", Some(""), false),
            ("no member at all", None, false),
        ] {
            let recorded = DomainJoin::requested(domain);
            assert_eq!(
                recorded.is_some(),
                expected,
                "case {case:?}: expected a recorded membership = {expected}, got {recorded:?}"
            );
            if let Some(join) = recorded {
                assert_eq!(
                    Some(join.directory_id()),
                    domain,
                    "case {case:?}: the record must name the directory the request did"
                );
            }
        }
    }
}
