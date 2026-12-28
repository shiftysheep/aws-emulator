// SPDX-License-Identifier: CC0-1.0

//! What an Amazon Web Services managed key carries that the model does not type: the
//! default-key `Description` and the default KEY POLICY KMS gives the key behind a
//! predefined `alias/aws/<service>` alias.
//!
//! One concern of [`super`]'s store, in its own file: the helpers here are reached as
//! `crate::state::…` exactly as they were before, because the parent re-exports them.
//!
//! KMS seeds every Amazon Web Services managed key with one fixed sentence — "Default
//! key that protects my <resources> when no other key is defined" — whose only variable
//! part names the resources the service owning the alias protects with it. The sentence
//! is the same for every service; what differs is that noun phrase, so it is the only
//! thing resolved per alias here.
//!
//! The POLICY such a key carries is the owning service's own rather than the document a
//! key the customer created gets ([`super::default_key_policy`]): a key AWS manages exists
//! because one service needs one, and AWS writes its policy to let that service use the
//! key for the account's resources while leaving the account only the key's metadata. So
//! it states two things, and the service-name segment of the alias is again the only
//! variable part:
//!
//! * every cryptographic use of the key is confined to the requests that reach it THROUGH
//!   that service and come from the account the key belongs to — `kms:ViaService` naming
//!   the service's regional endpoint and `kms:CallerAccount` the account — so no caller
//!   can use the key directly, whatever else is in force on it;
//! * the account may READ the key: describe it, get its policy and rotation status, list
//!   its grants and aliases, and revoke a grant on it.
//!
//! It is what makes the key one only its service can encrypt with, and the reason
//! [`super::authorization::authorize_use`] answers for that via-service value on the one
//! path such a call can arrive on in this emulator.

/// The fixed sentence every Amazon Web Services managed key's description is, with
/// `{resources}` standing for the resources the owning service protects with it.
fn default_key_description(resources: &str) -> String {
    format!("Default key that protects my {resources} when no other key is defined")
}

/// The service-name segments of the predefined Amazon Web Services aliases EVERY account
/// and Region holds, whatever anyone created: "the `ListAliases` response can include …
/// aliases that Amazon Web Services created and associated with Amazon Web Services managed
/// keys in your account. You can recognize Amazon Web Services aliases because their names
/// have the format `aws/<service-name>`, such as `aws/dynamodb`. The response might also
/// include aliases that have no `TargetKeyId` field. These are predefined aliases that
/// Amazon Web Services has created but has not yet associated with a KMS key"
/// (`smithy_query(query="doc",shape="ListAliases")`).
///
/// The catalogue is reference data rather than anything a request makes, so it is listed
/// here: these are the services whose Amazon Web Services managed key the Key Management
/// Service Developer Guide documents a default key and a default key policy for — the same
/// services [`RESOURCES_BY_SERVICE`] records the wording of — and the segments are written
/// in the order that page lists them. A name in the reserved namespace OUTSIDE this
/// catalogue is still a predefined alias ([`super::is_predefined_aws_alias`]) and is still
/// associated on the first call that names it; what the catalogue adds is that these
/// aliases are REPORTED before any call has named them.
pub const PREDEFINED_AWS_ALIAS_SERVICES: [&str; 9] = [
    "dynamodb",
    "ebs",
    "elasticfilesystem",
    "lambda",
    "rds",
    "redshift",
    "s3",
    "secretsmanager",
    "sqs",
];

/// The predefined alias `alias/aws/<service_name>`.
fn predefined_alias_name(service_name: &str) -> String {
    format!("{}{service_name}", super::ALIAS_PREFIX_AWS_MANAGED)
}

/// Whether `alias_name` is one of the catalogue's own names
/// ([`PREDEFINED_AWS_ALIAS_SERVICES`]).
fn is_catalogued_alias(alias_name: &str) -> bool {
    aws_managed_service_name(alias_name)
        .is_some_and(|service_name| PREDEFINED_AWS_ALIAS_SERVICES.contains(&service_name))
}

/// Every alias `ListAliases` reports at `region`'s endpoint, narrowed to the aliases of the
/// key `key_id` names where the request named one.
///
/// Two sets, and the catalogue comes first: the predefined Amazon Web Services aliases every
/// account holds ([`PREDEFINED_AWS_ALIAS_SERVICES`]), each with the Amazon Web Services
/// managed key it names, and then the aliases the store holds, in creation order. Reporting
/// a catalogue name from its own place either way is what keeps the ORDER of the listing —
/// and so every page boundary of it — unchanged by the call that associates one.
///
/// A listing narrowed to one key reports only aliases of that key, so an alias carrying no
/// target key at all is not among them.
pub fn listed_aliases(
    state: &super::ComAmazonawsKmsTrentserviceState,
    region: &str,
    key_id: Option<&str>,
) -> Vec<super::AliasListEntry> {
    let catalogue = PREDEFINED_AWS_ALIAS_SERVICES.iter().map(|service_name| {
        let alias_name = predefined_alias_name(service_name);
        state.alias(region, &alias_name).map_or_else(
            || unassociated_alias_entry(region, &alias_name),
            super::Alias::list_entry,
        )
    });
    let created = state
        .aliases_in(region)
        .into_iter()
        .filter(|alias| !is_catalogued_alias(&alias.alias_name))
        .map(super::Alias::list_entry);
    catalogue
        .chain(created)
        .filter(|entry| {
            key_id.is_none_or(|key_id| entry.target_key_id.as_deref() == Some(key_id))
        })
        .collect()
}

/// Materialise the Amazon Web Services managed key behind every predefined alias of the
/// catalogue at `region`, for the records this endpoint does not hold yet.
///
/// The keys AWS manages are REFERENCE DATA: "aliases that Amazon Web Services created and
/// associated with Amazon Web Services managed keys in your account"
/// (`smithy_query(query="doc",shape="ListAliases")`) are in an account because AWS put them
/// there, so these records are OWED at every instant whether or not anybody calls — the one
/// thing a call supplies is the Region whose endpoint they belong to, which this emulator
/// cannot know before a request names it. Each name is associated exactly as a call naming
/// it associates one
/// ([`super::ComAmazonawsKmsTrentserviceState::associate_predefined_aws_alias`]), so the
/// alias, the key and its policy are the same records either way.
///
/// It settles nothing a caller's request is about: a name already associated keeps the key
/// it has, no key state, quota or counter of the account's own resources moves, and every
/// later caller reads what the first one did. The work it can do is bounded by the catalogue
/// above and by the store's own bounds ([`super::MAX_KEYS`], [`super::MAX_ALIASES`]), which
/// the association respects.
pub fn materialise_aws_managed_catalogue(
    state: &mut super::ComAmazonawsKmsTrentserviceState,
    region: &str,
) {
    for service_name in PREDEFINED_AWS_ALIAS_SERVICES {
        state.associate_predefined_aws_alias(region, &predefined_alias_name(service_name));
    }
}

/// A predefined alias with no key behind it, as `ListAliases` reports it: the name and its
/// ARN, and no target key.
///
/// The one case that reaches this is a store already at its bound
/// ([`super::MAX_KEYS`], [`super::MAX_ALIASES`]), where no record can be made — and the
/// alias is still a name the account holds, reported as what it is: "aliases that have no
/// `TargetKeyId` field … predefined aliases that Amazon Web Services has created but has not
/// yet associated with a KMS key" (`smithy_query(query="doc",shape="ListAliases")`).
///
/// It carries no dates either. The two an alias entry can carry report when the alias was
/// created and when it was last associated with a key
/// (`smithy_query(query="doc",shape="AliasListEntry",member="LastUpdatedDate")`), and
/// neither has happened: no key is behind it, so there is no instant to report — and an
/// instant made up at read time would differ between two reads of one unchanged alias.
fn unassociated_alias_entry(region: &str, alias_name: &str) -> super::AliasListEntry {
    super::AliasListEntry {
        alias_name: Some(alias_name.to_string()),
        alias_arn: Some(super::alias_arn(region, alias_name)),
        target_key_id: None,
        creation_date: None,
        last_updated_date: None,
    }
}

/// The `Description` of the Amazon Web Services managed key behind the predefined
/// alias `alias_name` (`alias/aws/<service-name>`).
///
/// The service-name segment of the alias is what selects the noun phrase: a service
/// whose wording [`RESOURCES_BY_SERVICE`] records gets that wording, and every other
/// service gets the segment's own name followed by `data`, which is how KMS words a
/// managed key whose service has no resource noun of its own (`aws/backup` →
/// "Backup data").
///
/// An alias that is not a predefined Amazon Web Services alias has no managed key, so
/// there is no description for it.
pub fn aws_managed_key_description(alias_name: &str) -> Option<String> {
    Some(default_key_description(&resources_protected_by(
        aws_managed_service_name(alias_name)?,
    )))
}

/// The service-name segment of the predefined alias `alias_name`
/// (`alias/aws/<service-name>`), which is the one variable part of everything KMS seeds
/// that service's managed key with; `None` for a name that is not such an alias.
fn aws_managed_service_name(alias_name: &str) -> Option<&str> {
    if !super::is_predefined_aws_alias(alias_name) {
        return None;
    }
    alias_name.strip_prefix(super::ALIAS_PREFIX_AWS_MANAGED)
}

/// The regional endpoint name a request reaches the managed key behind `alias_name`
/// THROUGH, in `region`: the value of `kms:ViaService` for a cryptographic operation the
/// service owning that alias performs on a caller's behalf,
/// `<service-name>.<region>.amazonaws.com`.
///
/// It is the value the key's own policy ([`aws_managed_key_policy`]) confines the key to,
/// and it is derived from the alias for both, so the document and the decision cannot name
/// different endpoints.
pub fn aws_managed_key_via_service(alias_name: &str, region: &str) -> Option<String> {
    Some(format!(
        "{}.{region}.amazonaws.com",
        aws_managed_service_name(alias_name)?
    ))
}

/// The default key policy of the Amazon Web Services managed key behind `alias_name`, in
/// `region` — the document AWS attaches to a key it manages, which this module's header
/// states in full.
///
/// Written out and then rendered ([`super::attached_key_policy`]) for the same reason
/// [`super::default_key_policy`] is: a parsed value's members would be re-ordered by
/// whatever map `serde_json` was built with, and this document's elements are written in the
/// order AWS's own managed-key policy declares them.
pub fn aws_managed_key_policy(alias_name: &str, region: &str) -> Option<String> {
    let service_name = aws_managed_service_name(alias_name)?;
    let via_service = aws_managed_key_via_service(alias_name, region)?;
    let service = service_display_name(service_name);
    let account = ::engine::emulator_account_id();
    // `arn:aws:iam::<account>:root` — IAM is global, so the Region segment of the
    // principal's ARN is empty. Written as a JSON string literal, so a principal needing an
    // escape carries one.
    let root = ::serde_json::Value::String(::engine::emulator_arn("iam", "", "root"));
    // The current policy language version, the first of the two the IAM policy reference
    // documents (`::service_common::iam_policy::POLICY_VERSIONS`).
    let version = ::service_common::iam_policy::POLICY_VERSIONS[0];
    let through_service = quoted(&SERVICE_USE_ACTIONS);
    let metadata = quoted(&ACCOUNT_METADATA_ACTIONS);
    Some(super::attached_key_policy(&format!(
        "{{\"Version\":\"{version}\",\"Id\":\"{POLICY_ID_PREFIX}{service_name}\
         {POLICY_ID_SUFFIX}\",\"Statement\":[\
         {{\"Sid\":\"Allow access through {service} for all principals in the account \
         that are authorized to use {service}\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"AWS\":\"*\"}},\"Action\":[{through_service}],\"Resource\":\"*\",\
         \"Condition\":{{\"StringEquals\":{{\"{VIA_SERVICE_CONDITION_KEY}\":\
         \"{via_service}\",\"{CALLER_ACCOUNT_CONDITION_KEY}\":\"{account}\"}}}}}},\
         {{\"Sid\":\"{METADATA_STATEMENT_SID}\",\"Effect\":\"Allow\",\
         \"Principal\":{{\"AWS\":{root}}},\"Action\":[{metadata}],\"Resource\":\"*\"}}]}}"
    )))
}

/// `actions` as the elements of a JSON array of strings.
fn quoted(actions: &[&str]) -> String {
    actions
        .iter()
        .map(|action| format!("\"{action}\""))
        .collect::<Vec<_>>()
        .join(",")
}

/// How the `Id` of a managed key's policy is built: `auto-<service-name>-1`, the form AWS's
/// own managed-key documents carry.
const POLICY_ID_PREFIX: &str = "auto-";
const POLICY_ID_SUFFIX: &str = "-1";

/// The `Sid` of the statement that leaves the ACCOUNT the key's metadata, which names no
/// service and so is the same for every managed key.
const METADATA_STATEMENT_SID: &str = "Allow direct access to key metadata to the account";

/// The condition keys the first statement is scoped by: the service a request reached the
/// key through, and the account it came from (KMS's own condition keys), which together are
/// what confines a managed key to its service's use of it for its own account.
const VIA_SERVICE_CONDITION_KEY: &str = "kms:ViaService";
const CALLER_ACCOUNT_CONDITION_KEY: &str = "kms:CallerAccount";

/// The actions the owning service may perform on its managed key, through its own path to
/// it: the cryptographic operations that encrypt and decrypt a resource's data, the grant it
/// takes for a resource that needs one, and the metadata read every one of those starts
/// from.
///
/// AWS writes each managed key's policy with the actions ITS service performs, so the lists
/// differ between services by which of these they use; this is the set they are drawn from,
/// stated once, because which of them a service calls is that service's business and not
/// something KMS records per alias. `kms:ReEncrypt*` and `kms:GenerateDataKey*` carry the
/// wildcards AWS's own documents carry, each covering both halves of its operation pair.
const SERVICE_USE_ACTIONS: [&str; 6] = [
    "kms:Encrypt",
    "kms:Decrypt",
    "kms:ReEncrypt*",
    "kms:GenerateDataKey*",
    "kms:CreateGrant",
    "kms:DescribeKey",
];

/// The actions the ACCOUNT holds on a key AWS manages: reading what the key is and what is
/// in force on it, and revoking a grant on it. Nothing here changes the key — the manager of
/// a key is who administers it ([`super::authorization::authorize_key_administration`]) — and
/// nothing here uses it.
const ACCOUNT_METADATA_ACTIONS: [&str; 4] = [
    "kms:Describe*",
    "kms:Get*",
    "kms:List*",
    "kms:RevokeGrant",
];

/// The name the first statement of a managed key's policy calls the owning service by.
///
/// A service whose own name [`RESOURCES_BY_SERVICE`] records gets that name, and every other
/// one gets the alias's service-name segment with its first character upper-cased, which is
/// the fallback the description uses too.
fn service_display_name(service_name: &str) -> String {
    RESOURCES_BY_SERVICE
        .iter()
        .find(|(service, _, _)| *service == service_name)
        .map_or_else(
            || capitalized(service_name),
            |(_, _, display)| (*display).to_string(),
        )
}

/// The noun phrase naming what the service behind `alias/aws/<service_name>` protects
/// with its managed key.
fn resources_protected_by(service_name: &str) -> String {
    if let Some((_, resources, _)) = RESOURCES_BY_SERVICE
        .iter()
        .find(|(service, _, _)| *service == service_name)
    {
        return (*resources).to_string();
    }
    format!("{} data", capitalized(service_name))
}

/// `service_name` with its first character upper-cased, which is how the fallback
/// renders a service that names no resource of its own.
fn capitalized(service_name: &str) -> String {
    let mut chars = service_name.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

/// The services whose managed key names a resource of its own rather than the
/// service's `data`, and whose own name a key policy calls them by, keyed by the
/// service-name segment of its predefined alias.
///
/// The Smithy model types `KeyMetadata.Description` and documents no value for it
/// (`smithy_query(query="doc",shape="KeyMetadata",member="Description")`), so this is
/// the wording KMS is observed to seed each managed key with, as the Key Management
/// Service Developer Guide's default-key descriptions and default key policies show it. A
/// service absent here falls back to the `<Service> data` form and to that same
/// `<Service>` as its name.
const RESOURCES_BY_SERVICE: &[(&str, &str, &str)] = &[
    ("dynamodb", "DynamoDB tables", "DynamoDB"),
    ("ebs", "EBS volumes", "EBS"),
    ("elasticfilesystem", "EFS filesystems", "EFS"),
    ("lambda", "Lambda functions", "Lambda"),
    ("rds", "RDS database volumes", "RDS"),
    ("redshift", "Redshift clusters", "Redshift"),
    ("s3", "S3 objects", "S3"),
    (
        "secretsmanager",
        "Secrets Manager secrets",
        "AWS Secrets Manager",
    ),
    ("sqs", "SQS queues", "SQS"),
];
