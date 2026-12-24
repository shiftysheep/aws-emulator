// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon S3 destination a load balancer's log attributes name is one the
//! delivery could ever write into — judged BEFORE the attribute write is stored.
//!
//! A load balancer's log destinations are attribute TRIPLES of the one catalog of load
//! balancer attributes ([`crate::state::LOAD_BALANCER_ATTRIBUTES`]): a `<name>.s3.enabled`
//! switch beside the `<name>.s3.bucket` and `<name>.s3.prefix` that say where the delivery
//! goes ("`access_logs.s3.enabled` - Indicates whether access logs are enabled. The value is
//! true or false", "`access_logs.s3.bucket` - The name of the S3 bucket for the access logs",
//! "`access_logs.s3.prefix` - The prefix for the location in the S3 bucket for the access
//! logs", and the same three for the connection and health-check logs). So the families are
//! READ off that catalog rather than listed again here, and a destination family the service
//! models tomorrow is judged by the same rule.
//!
//! # Why a write is judged at all
//!
//! The bucket is not this service's resource: it is Amazon S3's, and so are the policy that
//! says who may put an object in it and the default encryption every object put into it takes.
//! A load balancer told to deliver into a bucket that does not exist, whose policy admits the
//! delivery nowhere near the prefix the attribute names, or whose default encryption the
//! delivery cannot write under, is a load balancer that believes it is logging to a
//! destination that can never receive a log — a misconfiguration discovered only as silently
//! missing objects. So a write that leaves a destination SWITCHED ON resolves it where it
//! lives, and a destination the delivery could not write into is refused as a configuration
//! this load balancer cannot hold.
//!
//! Amazon S3 is asked the way any emulated service reaches another — the in-process callback,
//! through this tree's one construction of the object-store client
//! ([`::service_common::s3_client`]) — so nothing here opens a socket or leaves the process.
//! An emulator with NO object store mounted cannot be asked at all, and silence refuses
//! nothing: the question was never answered, so no refusal is grounded in it.
//!
//! What a destination this service ACCEPTS then receives is the sibling module's
//! ([`super::access_logs`]): the file the delivery verifies the destination with, and the
//! record of every request the load balancer answers.

use ::smithy_server_runtime::OperationContext;

use crate::state::LoadBalancerRecord;

/// The three suffixes the attributes of ONE S3 log destination end in, which is what makes a
/// triple of the catalog's keys one destination.
const ENABLED_SUFFIX: &str = ".s3.enabled";
const BUCKET_SUFFIX: &str = ".s3.bucket";
const PREFIX_SUFFIX: &str = ".s3.prefix";

/// The value a `<name>.s3.enabled` attribute carries when the destination is switched on —
/// "The value is true or false. The default is false".
const SWITCHED_ON: &str = "true";

/// The key segment the DELIVERY itself writes, under whatever prefix the attribute names:
/// `<prefix>/AWSLogs/<account-id>/…`. A caller's own prefix may not BEGIN with it — the
/// segment belongs to the layout, so a prefix opening with it names a folder the delivery
/// would have written itself.
const DELIVERED_LOGS_SEGMENT: &str = "AWSLogs";

/// The action the delivery writes its objects with, and so the permission the destination
/// bucket's policy has to admit for the path the logs land under.
const DELIVERY_WRITE_ACTION: &str = "s3:PutObject";

/// The identities a log-delivery bucket policy grants that write to: the service principal
/// Elastic Load Balancing delivers a load balancer's logs as, the one AWS publishes for log
/// delivery generally, and the service's own principal name.
const LOG_DELIVERY_SERVICE_PRINCIPALS: [&str; 3] = [
    "logdelivery.elasticloadbalancing.amazonaws.com",
    "delivery.logs.amazonaws.com",
    "elasticloadbalancing.amazonaws.com",
];

/// The Elastic Load Balancing LOG-DELIVERY ACCOUNT published for a Region, paired with that
/// Region: in a Region opened before the service principal was introduced, the documented
/// access-logging bucket policy grants the delivery's write to THIS account rather than to a
/// service principal, so a grant to its id — or to its root, which is the same principal —
/// is a grant to the delivery. A Region AWS publishes no such account for is served by the
/// service principals alone ([`LOG_DELIVERY_SERVICE_PRINCIPALS`]).
///
/// Source: the bucket-policy requirement in Elastic Load Balancing's own access-logging
/// documentation (`enable-access-logging`), whose table pairs each of these Regions with the
/// account below. No other account is the delivery: an account named by a bucket policy
/// because it OWNS the bucket, or because it is some other account of the caller's, is a
/// grant to somebody who is not the one writing the logs.
const LOG_DELIVERY_ACCOUNTS: [(&str, &str); 26] = [
    ("us-east-1", "127311923021"),
    ("us-east-2", "033677994240"),
    ("us-west-1", "027434742980"),
    ("us-west-2", "797873946194"),
    ("af-south-1", "098369216593"),
    ("ap-east-1", "754344448648"),
    ("ap-south-1", "718504428378"),
    ("ap-northeast-1", "582318560864"),
    ("ap-northeast-2", "600734575887"),
    ("ap-northeast-3", "383597477331"),
    ("ap-southeast-1", "114774131450"),
    ("ap-southeast-2", "783225319266"),
    ("ap-southeast-3", "589379963580"),
    ("ca-central-1", "985666609251"),
    ("eu-central-1", "054676820928"),
    ("eu-west-1", "156460612806"),
    ("eu-west-2", "652711504416"),
    ("eu-west-3", "009996457667"),
    ("eu-south-1", "635631232127"),
    ("eu-north-1", "897822967062"),
    ("me-south-1", "076674570225"),
    ("sa-east-1", "507241528517"),
    ("us-gov-east-1", "190560391635"),
    ("us-gov-west-1", "048591011584"),
    ("cn-north-1", "638102146993"),
    ("cn-northwest-1", "037604701340"),
];

/// The vendor and resource an AWS account's ROOT is named by, which is the other spelling of
/// the same principal a bucket policy may grant the delivery as: `arn:<partition>:iam::<account
/// id>:root`.
const ACCOUNT_ROOT_ARN_VENDOR: &str = "iam";
const ACCOUNT_ROOT_ARN_RESOURCE: &str = "root";

/// The error code Amazon S3 answers a policy read of a bucket carrying NO policy with, which
/// its own documentation names. For this question it is an answer and not a failure: a bucket
/// with no policy grants the delivery nothing.
const NO_SUCH_BUCKET_POLICY: &str = "NoSuchBucketPolicy";

/// Amazon S3's ARN vendor: `arn:<partition>:s3:::<bucket>` IS the bucket, and an object of it
/// is that followed by `/<key>`.
const S3_ARN_VENDOR: &str = "s3";

/// The `ServerSideEncryption` values that name encryption under an AWS KMS KEY — the two
/// Amazon S3 publishes for it (`smithy_query(query="shape",shape="ServerSideEncryption")`
/// against the object store's model lists `aws:kms` and `aws:kms:dsse` beside `AES256`, which
/// is SSE-S3). A default encryption written under one of them encrypts every object the
/// delivery would put with the key the rule names.
const KMS_SSE_ALGORITHMS: [&str; 2] = ["aws:kms", "aws:kms:dsse"];

/// The ALIAS the AWS managed key for Amazon S3 is named by, which is the only name such a key
/// is named under where AWS KMS itself cannot be asked who manages it
/// ([`names_a_customer_managed_key`]).
const AWS_MANAGED_S3_KEY_ALIAS: &str = "alias/aws/s3";

/// One log destination a write leaves a load balancer configured with: which attributes said
/// so, and where they point.
#[derive(Debug, Clone)]
pub(crate) struct PendingDestination {
    /// The `<name>` of this destination family, as the catalog spells it (`access_logs`).
    family: String,
    /// The `<name>.s3.bucket` attribute of this family, which a refusal of the bucket names.
    bucket_key: String,
    /// The `<name>.s3.prefix` attribute of this family, which a refusal of the prefix names.
    prefix_key: String,
    /// The partition of the load balancer's own ARN, so every ARN this judges stays in it.
    partition: String,
    /// The load balancer the logs are for, which is what the delivery's write names as its
    /// source ([`super::access_logs::delivery_condition_context`]).
    load_balancer_arn: String,
    /// Where the delivery would write: the bucket, the prefix, the Region and the account —
    /// the same reading of a destination the delivery itself uses.
    destination: super::access_logs::Destination,
}

/// Every destination family the load balancer attribute catalog carries, as the `<name>` of
/// its `<name>.s3.enabled` switch.
fn destination_families() -> Vec<&'static str> {
    crate::state::LOAD_BALANCER_ATTRIBUTES
        .iter()
        .filter_map(|spec| spec.key.strip_suffix(ENABLED_SUFFIX))
        .collect()
}

/// The destinations `writes` leaves `record` configured with, for every family the write
/// NAMES an attribute of: a family the request said nothing about is left exactly as it was
/// and is not judged again.
///
/// A family whose switch is off after the write has no destination to judge — nothing is
/// delivered — so it yields none.
pub(crate) fn pending_destinations(
    record: &LoadBalancerRecord,
    writes: &[(String, String)],
) -> Vec<PendingDestination> {
    let Some(parsed) = ::service_common::arn::parse(&record.arn) else {
        return Vec::new();
    };
    destination_families()
        .into_iter()
        .filter_map(|family| {
            let enabled_key = format!("{family}{ENABLED_SUFFIX}");
            let bucket_key = format!("{family}{BUCKET_SUFFIX}");
            let prefix_key = format!("{family}{PREFIX_SUFFIX}");
            let named = [&enabled_key, &bucket_key, &prefix_key]
                .into_iter()
                .any(|key| writes.iter().any(|(written, _)| written == key));
            if !named {
                return None;
            }
            let after = |key: &str| -> Option<String> {
                writes
                    .iter()
                    .find(|(written, _)| written == key)
                    .map(|(_, value)| value.clone())
                    .or_else(|| attribute(record, key))
            };
            if !after(&enabled_key)
                .is_some_and(|value| value.trim().eq_ignore_ascii_case(SWITCHED_ON))
            {
                return None;
            }
            let prefix = after(&prefix_key)
                .map(|prefix| prefix.trim().trim_matches('/').to_string())
                .filter(|prefix| !prefix.is_empty());
            Some(PendingDestination {
                destination: super::access_logs::Destination {
                    bucket: after(&bucket_key).unwrap_or_default().trim().to_string(),
                    prefix,
                    region: record.region.clone(),
                    account_id: parsed.account.to_string(),
                },
                bucket_key,
                prefix_key,
                family: family.to_string(),
                partition: parsed.partition.to_string(),
                load_balancer_arn: record.arn.clone(),
            })
        })
        .collect()
}

/// What `key` holds for `record` before this write: a caller's own earlier write, else the
/// value the attribute is carried at — the sibling module's one reading of an attribute of a
/// load balancer ([`super::access_logs::attribute`]), so what is judged here and what is
/// delivered cannot drift.
fn attribute(record: &LoadBalancerRecord, key: &str) -> Option<String> {
    super::access_logs::attribute(record, key)
}

impl PendingDestination {
    /// Why this destination cannot receive the load balancer's logs, or `None` for one the
    /// delivery could write into.
    ///
    /// Call it with NO store guard held — it awaits. Three clauses, in the order a caller can
    /// act on them, and in the CLASS Elastic Load Balancing answers each with: the prefix and
    /// the bucket name are the request's own values, so a prefix opening with the reserved
    /// segment, a write that names no bucket and a name Amazon S3 holds no bucket under are
    /// each the request to fix ([`crate::state::Refusal::Validation`]); the bucket's POLICY
    /// and its DEFAULT ENCRYPTION are facts about resources that cannot hold the configuration
    /// together, which is the modelled "the requested configuration is not valid"
    /// ([`crate::state::Refusal::Configuration`]) — and both are the same answer to the caller,
    /// because under either the delivery's own write into that bucket cannot succeed.
    pub(crate) async fn refusal(
        &self,
        ctx: &OperationContext<'_>,
    ) -> Option<crate::state::Refusal> {
        if let Some(prefix) = self.destination.prefix.as_deref() {
            if prefix.starts_with(DELIVERED_LOGS_SEGMENT) {
                return Some(crate::state::Refusal::Validation(reserved_prefix_message(
                    &self.prefix_key,
                )));
            }
        }
        let bucket = self.destination.bucket.as_str();
        if bucket.is_empty() {
            // A write that switches the delivery on without naming a bucket leaves the
            // destination incomplete: the switch alone says to deliver, and there is nowhere
            // to deliver to.
            return Some(crate::state::Refusal::Validation(missing_bucket_message(
                &self.bucket_key,
                &self.family,
            )));
        }
        match self.resolve(ctx).await {
            Resolution::Admitted | Resolution::Unknown => None,
            Resolution::NotFound => {
                Some(crate::state::Refusal::Validation(absent_bucket_message(bucket)))
            }
            Resolution::NotGranted | Resolution::EncryptionUnsupported => Some(
                crate::state::Refusal::Configuration(ungranted_bucket_message(bucket)),
            ),
        }
    }

    /// What Amazon S3 says about this destination: whether it holds the bucket, whether that
    /// bucket's default encryption is one the delivery can write under, and whether its policy
    /// admits the delivery's write under the path the attributes name.
    async fn resolve(&self, ctx: &OperationContext<'_>) -> Resolution {
        let bucket = self.destination.bucket.as_str();
        let region = self.destination.region.as_str();
        let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
        // Narrowed to the name, since "all bucket names in the response begin with the
        // specified bucket name prefix".
        match client.list_buckets().prefix(bucket).send().await {
            Ok(answer) => {
                if !answer
                    .buckets()
                    .iter()
                    .any(|held| held.name() == Some(bucket))
                {
                    return Resolution::NotFound;
                }
            }
            Err(error) => {
                self.unresolved(&error);
                return Resolution::Unknown;
            }
        }
        if self.encrypted_under_a_customer_managed_key(ctx, &client).await {
            return Resolution::EncryptionUnsupported;
        }
        match client.get_bucket_policy().bucket(bucket).send().await {
            Ok(answer) => match answer.policy() {
                Some(policy) if self.policy_admits_delivery(policy) => Resolution::Admitted,
                _ => Resolution::NotGranted,
            },
            Err(error)
                if ::aws_sdk_s3::error::ProvideErrorMetadata::code(&error)
                    == Some(NO_SUCH_BUCKET_POLICY) =>
            {
                Resolution::NotGranted
            }
            Err(error) => {
                self.unresolved(&error);
                Resolution::Unknown
            }
        }
    }

    /// Whether the bucket's DEFAULT ENCRYPTION encrypts what lands in it under a customer
    /// managed AWS KMS key, which is the one destination encryption the log delivery cannot
    /// write under: the delivery's objects are encrypted with whatever the bucket's default
    /// encryption names, and Elastic Load Balancing's log delivery writes only into a bucket
    /// encrypted with Amazon S3 managed keys (SSE-S3).
    ///
    /// Read where the configuration lives — Amazon S3's own `GetBucketEncryption`, over the
    /// same in-process client the rest of this module asks with. A bucket Amazon S3 could not
    /// be asked about establishes nothing, as everywhere else here.
    async fn encrypted_under_a_customer_managed_key(
        &self,
        ctx: &OperationContext<'_>,
        client: &::aws_sdk_s3::Client,
    ) -> bool {
        let answer = match client
            .get_bucket_encryption()
            .bucket(&self.destination.bucket)
            .send()
            .await
        {
            Ok(answer) => answer,
            Err(error) => {
                self.unresolved(&error);
                return false;
            }
        };
        let rules = answer
            .server_side_encryption_configuration()
            .map(::aws_sdk_s3::types::ServerSideEncryptionConfiguration::rules)
            .unwrap_or_default();
        for rule in rules {
            let Some(by_default) = rule.apply_server_side_encryption_by_default() else {
                continue;
            };
            if !KMS_SSE_ALGORITHMS.contains(&by_default.sse_algorithm().as_str()) {
                continue;
            }
            // A rule under a KMS algorithm that names NO key is encryption under the AWS
            // managed key for Amazon S3, which is not a key of the caller's to manage.
            let Some(identifier) = by_default.kms_master_key_id() else {
                continue;
            };
            if names_a_customer_managed_key(ctx, &self.destination.region, identifier).await {
                return true;
            }
        }
        false
    }

    /// Whether `policy` allows the delivery's own write ([`DELIVERY_WRITE_ACTION`]) under the
    /// path these attributes send the logs to.
    ///
    /// The decision is the shared IAM evaluator's
    /// ([`::service_common::iam_authorization::resource_decision`]), the one every service in
    /// this workspace decides a resource policy with — so `Principal`, `Resource`,
    /// `Condition` and an explicit `Deny` count here exactly as they count everywhere else.
    /// What this supplies is who is asking and what for: the log-delivery identities
    /// ([`Self::delivery_principals`]), and the destination's own ROOT
    /// (`super::access_logs::delivery_prefix`, `<prefix>/AWSLogs/<account>/`) — the first key
    /// the delivery writes there is the file that verifies the destination
    /// ([`super::access_logs::test_file_key`]), so the grant is judged at the shallowest path
    /// the delivery actually puts an object at, and a grant scoped to ANOTHER prefix of the
    /// same bucket does not admit this destination.
    ///
    /// The request also carries the CONDITION CONTEXT that write is made under
    /// ([`super::access_logs::delivery_condition_context`]) — the canned ACL the delivery
    /// names, the account and the load balancer the logs are for, and the transport it writes
    /// over — because a clause the request carries no value for leaves its statement undecided,
    /// and the log-delivery policy AWS publishes conditions its grant on exactly those facts.
    fn policy_admits_delivery(&self, policy: &str) -> bool {
        use ::service_common::iam_authorization::{resource_decision, Decision, Request};

        let resource = format!(
            "arn:{}:{S3_ARN_VENDOR}:::{}/{}",
            self.partition,
            self.destination.bucket,
            super::access_logs::delivery_prefix(&self.destination)
        );
        let principals = self.delivery_principals();
        let context = super::access_logs::delivery_condition_context(
            &self.destination,
            &self.load_balancer_arn,
        );
        let request = Request::new(DELIVERY_WRITE_ACTION, &resource, &principals)
            .with_context(&context)
            .with_published_keys(super::access_logs::DELIVERY_CONDITION_KEYS);
        resource_decision(policy, &request) == Decision::Allowed
    }

    /// Every spelling of the log-delivery IDENTITY a bucket policy may grant that write to:
    /// the service principals AWS publishes for it, and — where the destination's Region has
    /// one — the Elastic Load Balancing log-delivery account published for that Region
    /// ([`log_delivery_account`]), in both spellings of that principal, its bare id and its
    /// root ARN in the load balancer's own partition.
    ///
    /// Nothing else is the delivery. A policy naming some OTHER account — the account that
    /// owns the bucket, say — grants that account, not the identity that writes the logs; and
    /// an identity INSIDE the delivery account, one of its users or roles, is not the account.
    fn delivery_principals(&self) -> Vec<String> {
        let mut principals: Vec<String> = LOG_DELIVERY_SERVICE_PRINCIPALS
            .iter()
            .map(|principal| (*principal).to_string())
            .collect();
        if let Some(account) = log_delivery_account(&self.destination.region) {
            principals.push(account.to_string());
            principals.push(format!(
                "arn:{}:{ACCOUNT_ROOT_ARN_VENDOR}::{account}:{ACCOUNT_ROOT_ARN_RESOURCE}",
                self.partition
            ));
        }
        principals
    }

    /// Verify this destination the way Elastic Load Balancing verifies one it accepted: by
    /// writing the file it names for exactly that delivery
    /// ([`super::access_logs::test_file_name`]) into the destination's own folder. EVERY
    /// destination family is verified that way — the file is how a client confirms that the
    /// delivery it just switched on is permitted and lands where the attributes configured it,
    /// so a family that wrote none would leave a working configuration indistinguishable from
    /// a broken one.
    pub(crate) async fn verify(&self, ctx: &OperationContext<'_>) {
        super::access_logs::deliver_test_file(
            ctx,
            &self.destination,
            &self.family,
            &self.load_balancer_arn,
        )
        .await;
    }

    /// Trace a destination Amazon S3 could not be asked about, which is a deployment with no
    /// object store mounted rather than a bucket reported missing. The bucket name is the
    /// caller's own text, rendered in its escaped `Debug` form so a value carrying a newline
    /// cannot forge a log line.
    fn unresolved<E: ::std::error::Error + 'static>(&self, error: &E) {
        ::tracing::warn!(
            bucket = ?self.destination.bucket,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "the log destination a load balancer's attributes name could not be resolved \
             against Amazon S3"
        );
    }
}

/// What asking Amazon S3 about a destination answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Resolution {
    /// S3 holds the bucket and its policy admits the delivery's write under this path.
    Admitted,
    /// S3 answered, and it holds no bucket under that name.
    NotFound,
    /// S3 holds the bucket, and nothing in its policy admits the delivery's write here.
    NotGranted,
    /// S3 holds the bucket, and its default encryption encrypts what lands in it under a
    /// customer managed AWS KMS key — an encryption the delivery cannot write under, so its
    /// objects could never land however the policy reads.
    EncryptionUnsupported,
    /// S3 could not be ASKED at all, so nothing is known about the destination.
    Unknown,
}

/// Whether `identifier` names an AWS KMS key the CALLER manages, which is every key but the
/// AWS managed one Amazon S3 encrypts under.
///
/// Asked of AWS KMS, through the tree's one reading of a key identifier
/// ([`::service_common::kms_key`]), because the identifier may be a key id, a key ARN, an
/// alias or an alias ARN and only KMS knows which key each resolves to and who manages it
/// (`KeyMetadata$KeyManager`). Where KMS states nothing about the key, the identifier itself
/// is what is read: the AWS managed key for Amazon S3 is named by its own alias, so anything
/// else names a key of the caller's.
async fn names_a_customer_managed_key(
    ctx: &OperationContext<'_>,
    region: &str,
    identifier: &str,
) -> bool {
    match ::service_common::kms_key::described_key(ctx, region, identifier).await {
        ::service_common::kms_key::KeyAnswer::Described(key) => !key.is_aws_managed(),
        _ => !names_the_aws_managed_s3_key(identifier),
    }
}

/// Whether `identifier` is the AWS managed key for Amazon S3 by name: the alias itself, or an
/// alias ARN naming it.
fn names_the_aws_managed_s3_key(identifier: &str) -> bool {
    let named = ::service_common::arn::parse(identifier)
        .map_or(identifier, |arn| arn.resource)
        .to_string();
    named == AWS_MANAGED_S3_KEY_ALIAS
}

/// The Elastic Load Balancing log-delivery account published for `region`, or `None` for a
/// Region AWS publishes none for — one served by the log-delivery service principal instead.
///
/// Read off the one published pairing ([`LOG_DELIVERY_ACCOUNTS`]), so a Region the table does
/// not carry adds no account principal rather than admitting any account a policy names.
fn log_delivery_account(region: &str) -> Option<&'static str> {
    LOG_DELIVERY_ACCOUNTS
        .iter()
        .find(|(published, _)| *published == region)
        .map(|(_, account)| *account)
}

/// Why a bucket Amazon S3 holds nothing under is refused, naming the bucket the attributes
/// sent the logs to: the caller has to recognise which bucket it asked for.
///
/// Recorded Elastic Load Balancing wording: the fixed text is `S3Bucket: ` and ` does not
/// exist`, and the only variable part is the name the request carried — the member is named as
/// the log bucket whichever of the destination families named it, because what is missing is
/// the BUCKET rather than the attribute.
pub(crate) fn absent_bucket_message(bucket: &str) -> String {
    format!("S3Bucket: {bucket} does not exist")
}

/// Why a write that switches a destination on without naming a bucket is refused: the switch
/// alone says to deliver and leaves nowhere to deliver to, so the key the request has to
/// carry is named, beside the delivery it was switching on — the family's own name written as
/// words ([`super::access_logs::delivery_label`]).
pub(crate) fn missing_bucket_message(bucket_key: &str, family: &str) -> String {
    format!(
        "The key '{bucket_key}' must set in order to enable {}",
        super::access_logs::delivery_label(family)
    )
}

/// Why a bucket whose policy admits the delivery's write nowhere under this destination's own
/// path is refused, naming the bucket: what the caller has to go and fix is that bucket's
/// policy.
pub(crate) fn ungranted_bucket_message(bucket: &str) -> String {
    format!("Access Denied for bucket: {bucket}. Please check S3bucket permission")
}

/// Why a prefix that opens with the segment the layout owns is refused, naming the attribute:
/// the segment is written by the delivery itself, so a prefix beginning with it names a folder
/// no caller supplies.
pub(crate) fn reserved_prefix_message(prefix_key: &str) -> String {
    format!("The value of '{prefix_key}' cannot start with '{DELIVERED_LOGS_SEGMENT}'")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the destination families are read off the one catalog of load balancer
    /// attributes, so every `<name>.s3.enabled` switch it carries is a family this judges.
    #[test]
    fn every_log_destination_family_of_the_catalog_is_judged() {
        let families = destination_families();
        for family in &families {
            for suffix in [ENABLED_SUFFIX, BUCKET_SUFFIX, PREFIX_SUFFIX] {
                let key = format!("{family}{suffix}");
                assert!(
                    crate::state::load_balancer_attribute(&key).is_some(),
                    "case {family:?}: the catalog must carry {key:?} beside the switch"
                );
            }
        }
        assert!(
            families.contains(&"access_logs"),
            "the access-log family must be among the destinations judged, got {families:?}"
        );
    }

    /// RULE: the AWS managed key Amazon S3 encrypts under is named by its own alias, so every
    /// other identifier names a key of the caller's where AWS KMS states no manager.
    #[test]
    fn only_the_aws_managed_s3_alias_names_the_key_aws_manages() {
        // (case, the identifier a bucket's default encryption rule names, whether it is the
        // AWS managed key for Amazon S3). The forms span what a key identifier takes: an
        // alias, an alias ARN, a key id and a key ARN.
        let rows: [(&str, &str, bool); 5] = [
            ("the alias itself", "alias/aws/s3", true),
            (
                "that alias by its ARN",
                "arn:aws:kms:us-west-2:000000000000:alias/aws/s3",
                true,
            ),
            ("another service's AWS managed alias", "alias/aws/ebs", false),
            (
                "a key id",
                "1234abcd-12ab-34cd-56ef-1234567890ab",
                false,
            ),
            (
                "a key ARN",
                "arn:aws:kms:us-west-2:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab",
                false,
            ),
        ];
        for (case, identifier, expected) in rows {
            let named = names_the_aws_managed_s3_key(identifier);
            assert_eq!(
                named, expected,
                "case {case:?}: expected aws-managed={expected}, got {named}"
            );
        }
    }

    /// RULE: the log-delivery account a bucket policy may grant the write to is the one
    /// published for the destination's own Region, and a Region AWS publishes none for has
    /// none — so no account stands in for the delivery where the service principal is what
    /// grants it.
    #[test]
    fn only_the_account_published_for_a_region_is_its_log_delivery_account() {
        // (case, the Region the destination is in, the account published for it). The rows
        // span what the pairing generalises over: Regions of three partitions, a Region
        // published with no account of its own, and text that is no Region at all.
        let rows: [(&str, &str, Option<&str>); 6] = [
            ("a commercial Region", "eu-west-1", Some("156460612806")),
            ("another commercial Region", "ap-southeast-2", Some("783225319266")),
            ("a GovCloud Region", "us-gov-west-1", Some("048591011584")),
            ("a China Region", "cn-northwest-1", Some("037604701340")),
            ("a Region served by the service principal alone", "eu-central-2", None),
            ("text that names no Region", "nowhere", None),
        ];
        for (case, region, expected) in rows {
            let found = log_delivery_account(region);
            assert_eq!(
                found, expected,
                "case {case:?}: expected {expected:?} for {region:?}, got {found:?}"
            );
        }
    }

    /// RULE: every Region the pairing carries is paired with ONE twelve-digit account id, and
    /// no Region is carried twice — the table is read by Region, so a duplicate or a malformed
    /// id would silently decide a grant.
    #[test]
    fn every_published_log_delivery_account_is_one_account_of_one_region() {
        let mut regions: Vec<&str> = LOG_DELIVERY_ACCOUNTS
            .iter()
            .map(|(region, _)| *region)
            .collect();
        regions.sort_unstable();
        let published = regions.len();
        regions.dedup();
        assert_eq!(
            regions.len(),
            published,
            "every Region must be published once, got {regions:?}"
        );
        for (region, account) in LOG_DELIVERY_ACCOUNTS {
            assert!(
                ::service_common::arn::is_account_id(account),
                "case {region:?}: expected an account id, got {account:?}"
            );
        }
    }
}
