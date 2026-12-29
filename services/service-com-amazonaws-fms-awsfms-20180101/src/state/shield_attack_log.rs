// SPDX-License-Identifier: CC0-1.0

//! The Shield Advanced ATTACK LOG this service reports from.
//!
//! Firewall Manager does not detect DDoS attacks and keeps no log of them:
//! Shield Advanced detects them and owns the log its own attack readers answer
//! from, and `GetProtectionStatus` "returns policy-level attack summary
//! information in the event of a potential DDoS attack" for one Shield Advanced
//! policy. So the page that operation serves is READ from Shield Advanced's
//! store through the one shared engine ([`shield_attacks`]) and projected into
//! the documented `ProtectionData` entries ([`ShieldAttackRecord`]) — the same
//! cross-service read [`super::discovered_resources`] makes of the services that
//! own the organisation's resources, and never a second copy kept here, which
//! nothing would write and which would disagree with the owning service the
//! moment an attack was recorded.

use super::*;

/// One DDoS attack Shield Advanced recorded against a resource that a Firewall
/// Manager Shield Advanced policy protects — what `GetProtectionStatus`
/// projects into its `ProtectionData` document.
///
/// It is a PROJECTION of a record Shield Advanced's own attack log holds, built
/// by the cross-service read [`shield_attacks`] for the one policy a request
/// names, and never a stored copy of that log: Shield Advanced detects the
/// attacks and owns the log every attack reader of that service answers from, so
/// an attack it recorded is reported here with no propagation step and one it
/// never recorded is reported nowhere.
///
/// The members are the ones Firewall Manager documents the `ProtectionData`
/// document to carry ("Attack type / Account ID / ARN of the resource attacked /
/// Start time of the attack / End time of the attack (ongoing attacks will not
/// have an end time)", `GetProtectionStatusResponse$Data`), named as Shield
/// Advanced's own `AttackSummary` names them, plus the attack's id.
///
/// `ended_at` is `None` for an ONGOING attack, which is exactly what the
/// documented "ongoing attacks will not have an end time" means: the projection
/// leaves the end out and the attack is never excluded by the queried period's
/// lower bound.
#[derive(Debug, Clone)]
pub struct ShieldAttackRecord {
    /// The `PolicyId` of the Shield Advanced policy the attack was recorded
    /// under. Also the first segment of the record's key, so one policy's
    /// attacks are a contiguous range.
    pub policy_id: String,
    /// Shield Advanced's own id for the attack (`AttackSummary$AttackId`).
    pub attack_id: String,
    /// The organisation account that owns the attacked resource.
    pub account_id: String,
    /// The ARN of the resource that was attacked.
    pub resource_arn: String,
    /// The attack's vector types (`AttackSummary$AttackVectors`) — the
    /// documented "attack type".
    pub attack_vectors: Vec<String>,
    /// When the attack started. Also the second segment of the record's key, so
    /// the keys of one policy's attacks sort chronologically.
    pub started_at: SystemTime,
    /// When the attack ended, or `None` while it is still ongoing.
    pub ended_at: Option<SystemTime>,
}

impl ShieldAttackRecord {
    /// The key this record is held under in the per-policy inventory
    /// [`shield_attacks`] projects.
    pub fn key(&self) -> String {
        shield_attack_key(&self.policy_id, self.started_at, &self.attack_id)
    }

    /// Whether this attack falls in the period a request queried, where either
    /// bound may be absent (an absent bound does not constrain that side).
    ///
    /// An attack is IN the period when it OVERLAPS it: it started no later than
    /// the period's end, and it had not already ended when the period began. An
    /// ongoing attack ([`Self::ended_at`] is `None`) has not ended at all, so no
    /// lower bound excludes it.
    ///
    /// The bounds arrive as modelled `TimeStamp`s, so both sides are compared in
    /// [`epoch_nanos`] rather than converted to a `SystemTime` — the comparison
    /// is then exact and total for every instant a `TimeStamp` can carry,
    /// including one before the Unix epoch.
    pub fn overlaps(
        &self,
        start: Option<::aws_smithy_types::DateTime>,
        end: Option<::aws_smithy_types::DateTime>,
    ) -> bool {
        let started = epoch_nanos(::aws_smithy_types::DateTime::from(self.started_at));
        end.is_none_or(|end| started <= epoch_nanos(end))
            && start.is_none_or(|start| {
                self.ended_at.is_none_or(|ended| {
                    epoch_nanos(::aws_smithy_types::DateTime::from(ended)) >= epoch_nanos(start)
                })
            })
    }

    /// This attack as one entry of the `ProtectionData` JSON document
    /// `GetProtectionStatus` reports.
    ///
    /// Timestamps are Unix time in SECONDS, which is the form Firewall Manager's
    /// own `TimeStamp` members document as their default ("the default used by
    /// Firewall Manager is Unix time in seconds"). An ongoing attack carries no
    /// `EndTime` member at all rather than a null one.
    pub fn protection_data_entry(&self) -> ::serde_json::Value {
        let mut entry = ::serde_json::Map::new();
        entry.insert(
            "AttackId".to_string(),
            ::serde_json::Value::from(self.attack_id.clone()),
        );
        entry.insert(
            "AccountId".to_string(),
            ::serde_json::Value::from(self.account_id.clone()),
        );
        entry.insert(
            "ResourceArn".to_string(),
            ::serde_json::Value::from(self.resource_arn.clone()),
        );
        entry.insert(
            "AttackVectors".to_string(),
            ::serde_json::Value::from(self.attack_vectors.clone()),
        );
        entry.insert(
            "StartTime".to_string(),
            ::serde_json::Value::from(epoch_seconds(self.started_at)),
        );
        if let Some(ended_at) = self.ended_at {
            entry.insert(
                "EndTime".to_string(),
                ::serde_json::Value::from(epoch_seconds(ended_at)),
            );
        }
        ::serde_json::Value::Object(entry)
    }
}

/// `when` as Unix time in whole seconds.
///
/// `::aws_smithy_types::DateTime` is what does the conversion, so an instant
/// reported in a JSON document and one serialized into a modelled `TimeStamp`
/// member cannot disagree.
pub fn epoch_seconds(when: SystemTime) -> i64 {
    ::aws_smithy_types::DateTime::from(when).secs()
}

/// `when` as nanoseconds since the Unix epoch: the total order instants are
/// compared in, exact for every instant a modelled `TimeStamp` can carry (an
/// `i128` cannot overflow on the `i64` seconds a `DateTime` holds) and
/// infallible for one before the epoch, which converting to a `SystemTime`
/// is not.
pub fn epoch_nanos(when: ::aws_smithy_types::DateTime) -> i128 {
    i128::from(when.secs()) * 1_000_000_000 + i128::from(when.subsec_nanos())
}

/// The key one reported attack is held under in the per-policy inventory
/// [`shield_attacks`] projects: the policy it is reported under, then the
/// instant it started, then its own id.
///
/// The segments are joined by `#`, which no `PolicyId` can contain (the model's
/// `com.amazonaws.fms#PolicyId` is `^[a-z0-9A-Z-]{36}$`), so
/// `<policy id>#` is an unambiguous prefix of exactly that policy's attacks.
/// The start instant is zero-padded Unix time, so the lexicographic order of the
/// keys within one policy IS chronological order — which makes a page boundary a
/// key, the way every other paginated read of this service resumes.
///
/// An instant before the Unix epoch sorts as the epoch itself: Shield Advanced
/// did not exist then, and ordering is the only thing the key decides (the
/// record keeps the real instant).
pub fn shield_attack_key(policy_id: &str, started_at: SystemTime, attack_id: &str) -> String {
    let since_epoch = started_at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    format!(
        "{policy_id}#{:020}.{:09}#{attack_id}",
        since_epoch.as_secs(),
        since_epoch.subsec_nanos()
    )
}

/// The prefix every key of `policy_id`'s attacks starts with — the lower bound
/// of that policy's contiguous range in the inventory [`shield_attacks`]
/// projects. See [`shield_attack_key`].
pub fn shield_attack_key_prefix(policy_id: &str) -> String {
    format!("{policy_id}#")
}

/// Whether `key` is a key [`shield_attack_key`] writes for an attack recorded
/// under `policy_id`.
///
/// The key's own FORM is what decides, so the value is taken apart into the
/// instant and the attack id it names and then written back through that same
/// function — nothing else is a key of this policy's range, and the check cannot
/// drift from the writer. The split is at the FIRST separator after the instant,
/// which leaves any further one with the attack id; the round trip is what
/// decides, so a key of this policy's range is accepted however its id reads.
fn is_shield_attack_key(policy_id: &str, key: &str) -> bool {
    let Some((instant, attack_id)) = key
        .strip_prefix(&shield_attack_key_prefix(policy_id))
        .and_then(|rest| rest.split_once('#'))
    else {
        return false;
    };
    let Some((seconds, nanos)) = instant.split_once('.') else {
        return false;
    };
    let started_at = seconds
        .parse()
        .ok()
        .and_then(|seconds| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds)))
        .zip(nanos.parse().ok())
        .and_then(|(seconds, nanos)| seconds.checked_add(Duration::from_nanos(nanos)));
    started_at.is_some_and(|started_at| shield_attack_key(policy_id, started_at, attack_id) == key)
}

/// One bound of the queried period as a page stamp writes it: the instant's
/// exact nanosecond count ([`epoch_nanos`]), so two requests naming the SAME
/// instant in different `TimeStamp` formats select — and stamp — one page. An
/// absent bound, which constrains that side not at all, writes as the empty
/// string, a form no instant writes.
fn period_bound_selector(bound: Option<::aws_smithy_types::DateTime>) -> String {
    bound.map_or_else(String::new, |bound| epoch_nanos(bound).to_string())
}

/// The page scope a boundary of ONE page of a policy's recorded attacks is
/// stamped with: the four request members that SELECT the attacks that page
/// reports — the policy they were recorded under, the member account whose
/// attacked resources are reported, and the two bounds of the queried period.
///
/// All four are needed, and no subset of them identifies the page: a different
/// account's resources were attacked at different instants, and a different
/// period holds a different stretch of the inventory, so an attack of one
/// selection may be absent from another or sort after attacks that other
/// selection does hold. None of the four can contain the separator
/// [`scoped_page_key`] joins with — a `PolicyId` is `^[a-z0-9A-Z-]{36}$`, an
/// `AWSAccountId` is `^[0-9]+$`, and a bound writes as a signed integer — so the
/// stamp is unambiguous. An absent member is the empty string, which none of
/// them can carry.
fn shield_attack_page_scope(
    policy_id: &str,
    member_account_id: Option<&str>,
    start: Option<::aws_smithy_types::DateTime>,
    end: Option<::aws_smithy_types::DateTime>,
) -> String {
    scoped_page_key(
        policy_id,
        &scoped_page_key(
            member_account_id.unwrap_or_default(),
            &scoped_page_key(
                &period_bound_selector(start),
                &period_bound_selector(end),
            ),
        ),
    )
}

/// Encode a page boundary (the store key of the attack the next page resumes at)
/// of the attacks ONE `GetProtectionStatus` request selects, as an opaque
/// `PaginationToken`.
///
/// The stamp is what lets [`decode_shield_attack_page_token`] tell a boundary of
/// THIS selection's page from one minted for another member account or another
/// queried period; the encoding is [`encode_scoped_page_token`]'s, so these
/// tokens stay inside the modelled `PaginationToken` pattern and length and stay
/// opaque to a caller.
pub fn encode_shield_attack_page_token(
    policy_id: &str,
    member_account_id: Option<&str>,
    start: Option<::aws_smithy_types::DateTime>,
    end: Option<::aws_smithy_types::DateTime>,
    key: &str,
) -> String {
    encode_scoped_page_token(
        &shield_attack_page_scope(policy_id, member_account_id, start, end),
        key,
    )
}

/// Decode a `PaginationToken` produced by
/// [`encode_shield_attack_page_token`] for the attacks the policy, the member
/// account and the queried period select, yielding the whole store key the next
/// page of that selection resumes at.
///
/// `None` when the token was not produced by this service, or was produced for
/// ANOTHER selection of the inventory: an attack of another selection's page is
/// either absent from this one or sorts past attacks this one does hold, so
/// resuming from it would silently drop them and report a short page — or an
/// empty one — as a complete page. The policy alone does NOT identify this page,
/// and neither would the policy's key prefix: the other listing this service
/// narrows by a `PolicyId` (`ListComplianceStatus`) stamps its boundaries with
/// the very same policy ([`encode_scoped_page_token`]), and the same policy's
/// attacks are a different page under every account and period.
///
/// The decoded boundary must still be a key of this policy's attacks
/// ([`is_shield_attack_key`]), the shape check this page class adds on top of
/// the shared token-to-key step.
pub fn decode_shield_attack_page_token(
    policy_id: &str,
    member_account_id: Option<&str>,
    start: Option<::aws_smithy_types::DateTime>,
    end: Option<::aws_smithy_types::DateTime>,
    token: &str,
) -> Option<String> {
    let decoded = decode_scoped_page_token(
        &shield_attack_page_scope(policy_id, member_account_id, start, end),
        token,
    )?;
    is_shield_attack_key(policy_id, &decoded).then_some(decoded)
}

/// The attacks Shield Advanced recorded against the resources the policy
/// `policy_id` names PROTECTS — those of one of `resource_types` in `region` —
/// keyed by [`shield_attack_key`], the total order that makes one policy's
/// attacks a chronological range a `GetProtectionStatus` page can resume from.
///
/// This is a pure READ of the store of the service that owns the attack log: an
/// attack Shield Advanced recorded is reported with no propagation step and one
/// it no longer holds stops being reported, because nothing is copied here. An
/// account whose resources no attack hit, a policy whose protected resources
/// none hit, and an emulator the owning service is not mounted in all answer an
/// EMPTY inventory — never an invented attack.
///
/// `resource_types` are the types the policy's own document puts in its scope,
/// read the one way this service reads those two members
/// ([`super::policy_resource_types`]) — so the types an attack is classified
/// against are exactly the ones the writer of the document validated.
///
/// A resource is one this policy protects when its ARN names one of the policy's
/// own resource types under the namespace of the service that owns that type
/// ([`names_one_of_resource_types`], the reading the resource-set membership
/// classifier makes of the same two ARN fields) and lies in the policy's Region
/// ([`arn_in_region`], which a global service's region-less ARN satisfies for
/// every Region, so a Shield Advanced policy over distributions reports attacks
/// on them wherever it was created). The attacked resource's OWNER is read off
/// that same ARN ([`arn_owner_account`]), so the `AccountId` reported for an
/// attack and the `AccountId` the discovery inventory reports for the very same
/// resource name one account; an attack whose resource URI can name no account
/// at all belongs to no account of the organisation and is reported for none of
/// them. Which of those accounts a page serves is the CALLER's selection, which
/// the handler resolves against the policy's scope.
///
/// LOCK ORDER: this takes the Shield Advanced store's lock, holds no other while
/// it does, and hands back owned values rather than a guard — so it is called
/// with NO Firewall Manager store guard held, exactly as
/// [`super::discovered_resources`] is. Keeping the cross-service read
/// one-directional and guard-free is what makes a lock cycle unreachable.
pub fn shield_attacks<Eng: Send + Sync + 'static>(
    engine: &Eng,
    policy_id: &str,
    resource_types: &[String],
    region: &str,
) -> BTreeMap<String, ShieldAttackRecord> {
    let Some(state) =
        ::service_com_amazonaws_shield_awsshield_20160616::state::service_state(engine)
    else {
        return BTreeMap::new();
    };
    let store = state.lock();
    store
        .attacks
        .iter()
        .filter_map(|attack| {
            let arn = parse_arn(&attack.resource_arn)?;
            if !arn_in_region(&arn, region)
                || !arn_names_one_of_resource_types(&arn, resource_types)
            {
                return None;
            }
            let record = ShieldAttackRecord {
                policy_id: policy_id.to_string(),
                attack_id: attack.attack_id.clone(),
                account_id: arn_owner_account(&attack.resource_arn)?,
                resource_arn: attack.resource_arn.clone(),
                attack_vectors: attack.attack_vectors.clone(),
                started_at: attack.start_time,
                ended_at: attack.end_time,
            };
            Some((record.key(), record))
        })
        .collect()
}
