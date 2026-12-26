// SPDX-License-Identifier: CC0-1.0

//! What an Amazon S3 bucket has to let Amazon Web Services Private CA do before this service
//! will publish a certificate revocation list into it, and the write-access probe it leaves
//! behind once it may.
//!
//! Private CA does not write into a caller's bucket as the caller: it writes as its OWN
//! service principal ([`PRIVATE_CA_SERVICE_PRINCIPAL`]), so what admits the write is a
//! statement of the BUCKET's own policy naming that principal. "Your S3 bucket policy must give
//! write permission to Amazon Web Services Private CA" (`CrlConfiguration` docs) — so a call
//! that points the service at a bucket to publish CRLs into is refused unless that bucket's
//! policy says so, and so is a call that asks this service to deposit an audit report into one:
//! "To save the audit report to your designated Amazon S3 bucket, you must create a bucket
//! policy that grants Amazon Web Services Private CA permission to access and write to it"
//! (`CreateCertificateAuthorityAuditReport` docs).
//!
//! What is judged is the CALLS the write this service would make is made of, each on the
//! resource it is made on: the bucket-level read on the bucket's own ARN, and the object write
//! on the ARN of the object being written, carrying the canned ACL that write names
//! ([`OBJECT_CANNED_ACL_CONDITION_KEY`]) — the key AWS's own documented policy for this service
//! scopes the write by, so a grant written as AWS documents it admits the write it was written
//! for.
//!
//! Such a grant is written with the confused-deputy conditions AWS documents for it —
//! `aws:SourceAccount` naming the account the authority belongs to and `aws:SourceArn` naming
//! the authority the write is made for — so the decision is taken with those two keys carried
//! as the request's condition context: a grant scoped to ANOTHER authority is a grant about
//! another call and admits nothing here. The reading itself is the tree's one evaluation of a
//! policy document (`service_common::iam_authorization`), so this service decides a bucket
//! policy exactly as every other service does.
//!
//! Only what Amazon S3 ANSWERED establishes anything, the rule [`super::bucket_absent`]
//! already follows: a bucket S3 reports carrying no policy grants the service nothing and the
//! call is refused, while a question that could not be put at all — an emulator with no object
//! store mounted, a read that failed — leaves the permissions unknown and refuses nothing.
//!
//! Nothing here holds this service's store guard: every question is awaited.

use super::*;

/// The service principal Amazon Web Services Private CA makes its own Amazon S3 calls as,
/// which is the principal a bucket policy names to open the bucket to this service.
pub const PRIVATE_CA_SERVICE_PRINCIPAL: &str = "acm-pca.amazonaws.com";

/// The Amazon S3 action Private CA takes on the BUCKET itself before it publishes a CRL into
/// it — the permission its own refusal names ([`CRL_BUCKET_PERMISSION_MESSAGE`]).
pub const BUCKET_LOCATION_ACTION: &str = "s3:GetBucketLocation";

/// The Amazon S3 action Private CA takes on the OBJECT it deposits.
pub const OBJECT_WRITE_ACTION: &str = "s3:PutObject";

/// The Amazon S3 action Private CA takes on the BUCKET itself before it deposits an object
/// into it: reading the bucket's own access control list, which is the "access" half of
/// "permission to access and write to it"
/// (`CreateCertificateAuthorityAuditReport` docs) and the bucket-level action AWS's documented
/// bucket policy for this service grants it.
pub const BUCKET_ACL_READ_ACTION: &str = "s3:GetBucketAcl";

/// The canned ACL Private CA deposits an audit report with: the report is written into a bucket
/// of the caller's for that bucket's owner to read, so the write hands the owner full control of
/// the object. That is also the one canned ACL a bucket whose Object Ownership setting disables
/// ACLs still takes ("Buckets that use this setting only accept PUT requests that don't specify
/// an ACL or PUT requests that specify bucket owner full control ACLs",
/// `PutObjectRequest$ACL`), so the deposit is the same write whatever the destination's
/// ownership setting is.
pub const REPORT_OBJECT_CANNED_ACL: &str = "bucket-owner-full-control";

/// The condition key an Amazon S3 write carries the canned ACL it names in, which is what a
/// bucket policy scopes a grant of the write to one ACL by ("you can use the `s3:x-amz-acl`
/// condition key to … require the `bucket-owner-full-control` canned ACL", Amazon S3 User
/// Guide, *Controlling ownership of uploaded objects*).
pub const OBJECT_CANNED_ACL_CONDITION_KEY: &str = "s3:x-amz-acl";

/// What Amazon Web Services Private CA answers a CRL configuration whose bucket does not open
/// itself to this service.
///
/// Fixed text for the class: the service principal and the permission it names are part of the
/// sentence, and nothing of the request — no bucket, authority or account — is interpolated.
pub const CRL_BUCKET_PERMISSION_MESSAGE: &str = "The ACM Private CA Service Principal \
                                                 'acm-pca.amazonaws.com' requires \
                                                 's3:GetBucketLocation' permissions for your \
                                                 S3 bucket. Check your S3 bucket permissions \
                                                 and try again.";

/// What Amazon Web Services Private CA answers when the bucket a request names will not take
/// the object this service would write into it: the sentence that sends a caller to the whole
/// of what decides such a write.
///
/// Fixed text, naming nothing of the request.
pub const BUCKET_PERMISSION_ERROR_MESSAGE: &str = "Permission error with your S3 bucket. Check \
                                                   that your bucket policy, encryption \
                                                   settings, S3 Block Public Access settings, \
                                                   and global account permissions are \
                                                   configured correctly. For more information, \
                                                   check the service documentation.";

/// The key of the object Private CA writes into a CRL bucket to prove its write access when
/// the CRLs are to be privately held (`S3ObjectAcl` `BUCKET_OWNER_FULL_CONTROL`).
pub const PERMISSION_PROBE_KEY_PRIVATE: &str = "acm-pca-permission-test-key-private";

/// The same probe for a publicly readable CRL (`S3ObjectAcl` `PUBLIC_READ`, the default).
pub const PERMISSION_PROBE_KEY_PUBLIC: &str = "acm-pca-permission-test-key";

/// Which probe key a configuration's `S3ObjectAcl` writes: the private one for
/// `BUCKET_OWNER_FULL_CONTROL`, the public one for the publicly readable form a configuration
/// naming no value takes ([`DEFAULT_S3_OBJECT_ACL`]).
#[must_use]
pub fn permission_probe_key(s3_object_acl: Option<&str>) -> &'static str {
    match s3_object_acl.unwrap_or(DEFAULT_S3_OBJECT_ACL) {
        "BUCKET_OWNER_FULL_CONTROL" => PERMISSION_PROBE_KEY_PRIVATE,
        _ => PERMISSION_PROBE_KEY_PUBLIC,
    }
}

/// The ARN of the Amazon S3 bucket `bucket`: `arn:aws:s3:::<bucket>`, the form a bucket
/// policy's `Resource` names the bucket itself by (a bucket name is globally unique, so the
/// Region and account fields of such an ARN are empty).
#[must_use]
pub fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The ARN of the object `key` of `bucket`, which is that bucket's ARN with the key under it.
#[must_use]
pub fn bucket_object_arn(bucket: &str, key: &str) -> String {
    format!("{}/{key}", bucket_arn(bucket))
}

/// The write-access probe a CA leaves in the bucket its CRLs go to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionProbe {
    /// The bucket `CrlConfiguration$S3BucketName` names.
    pub bucket: String,
    /// The probe's own key ([`permission_probe_key`]).
    pub key: &'static str,
    /// The canned object ACL the probe is written with — the one the CRLs themselves are
    /// written with ([`crl_object_canned_acl`]), since proving the write means proving the
    /// write that is going to be made.
    pub canned_acl: &'static str,
}

/// The probe an ACCEPTED revocation configuration owes its bucket, when it names one at all.
///
/// A configuration whose CRLs are disabled, or that names no bucket, publishes nothing, so
/// there is no write access to prove.
#[must_use]
pub fn due_permission_probe(revocation: Option<&RevocationConfiguration>) -> Option<PermissionProbe> {
    let crl = revocation
        .and_then(|revocation| revocation.crl_configuration.as_ref())
        .filter(|crl| crl.enabled)?;
    Some(PermissionProbe {
        bucket: crl.s3_bucket_name.clone()?,
        key: permission_probe_key(crl.s3_object_acl.as_deref()),
        canned_acl: crl_object_canned_acl(crl.s3_object_acl.as_deref()),
    })
}

/// Write the probe `probe` into object storage, through the same in-process client every other
/// Amazon S3 call of this service takes ([`super::publish_crl`]).
///
/// A write object storage refuses is reported to the emulator's own log and nothing else: the
/// configuration the CA was given stands, exactly as it does when a CRL write is refused.
pub async fn write_permission_probe(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    probe: &PermissionProbe,
) {
    let answer = s3_client(ctx, region)
        .put_object()
        .bucket(&probe.bucket)
        .key(probe.key)
        .acl(::aws_sdk_s3::types::ObjectCannedAcl::from(probe.canned_acl))
        .body(::aws_sdk_s3::primitives::ByteStream::from(
            ::std::vec::Vec::new(),
        ))
        .send()
        .await;
    if let Err(error) = answer {
        ::tracing::warn!(
            bucket = %probe.bucket,
            key = %probe.key,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the write-access probe could not be written to object storage"
        );
    }
}

/// What Amazon S3 answered about the policy a bucket carries, in the two cases a decision has
/// to tell apart.
#[derive(Debug, Clone, PartialEq, Eq)]
enum CarriedPolicy {
    /// Amazon S3 STATED the bucket's policy: the document it reported, which is the empty
    /// document for a bucket carrying none at all. What it says decides.
    Stated(String),
    /// Amazon S3 did not say — nothing is established, so nothing is refused.
    Unknown,
}

/// Whether the bucket `bucket` WITHHOLDS the call `action` on `resource` that Private CA
/// makes for the authority `source_arn` of account `source_account`.
///
/// `true` only when Amazon S3 answered and its answer does not admit the call; a question that
/// could not be put establishes nothing and withholds nothing (see the module docs).
pub async fn bucket_withholds_from_private_ca(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    action: &str,
    resource: &str,
    source_arn: &str,
    source_account: &str,
) -> bool {
    let CarriedPolicy::Stated(document) = carried_policy(ctx, region, bucket).await else {
        return false;
    };
    !admits(
        &document,
        action,
        resource,
        &confused_deputy_context(source_arn, source_account),
    )
}

/// Whether the bucket `bucket` WITHHOLDS the deposit of the object `key` that Private CA makes
/// for the authority `source_arn` of account `source_account` — which is what a call asking for
/// that deposit is refused for ([`BUCKET_PERMISSION_ERROR_MESSAGE`]).
///
/// The deposit is made of the calls this service makes to perform it, so what admits it is a
/// policy admitting ALL of them: the bucket-level read on the bucket's own ARN
/// ([`BUCKET_ACL_READ_ACTION`]) and the object write on the object's
/// ([`OBJECT_WRITE_ACTION`]), the write carrying the canned ACL it names. AWS's documented
/// policy for this service grants exactly those calls, so a bucket prepared as AWS documents it
/// takes the deposit, while a bucket that names this principal in no statement, or scopes its
/// grant to another authority, takes none.
///
/// `true` only when Amazon S3 answered and its answer does not admit the deposit; a question
/// that could not be put establishes nothing and withholds nothing (see the module docs).
pub async fn bucket_withholds_deposit(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    key: &str,
    source_arn: &str,
    source_account: &str,
) -> bool {
    let CarriedPolicy::Stated(document) = carried_policy(ctx, region, bucket).await else {
        return false;
    };
    !document_admits_deposit(&document, bucket, key, source_arn, source_account)
}

/// Whether the policy document `document` ADMITS that deposit — the reading itself, taken apart
/// from how the document was obtained, so the rule is decided in one place whatever asked.
fn document_admits_deposit(
    document: &str,
    bucket: &str,
    key: &str,
    source_arn: &str,
    source_account: &str,
) -> bool {
    let context = deposit_context(source_arn, source_account);
    let calls = [
        (BUCKET_ACL_READ_ACTION, bucket_arn(bucket)),
        (OBJECT_WRITE_ACTION, bucket_object_arn(bucket, key)),
    ];
    calls
        .iter()
        .all(|(action, resource)| admits(document, action, resource, &context))
}

/// What Amazon S3 says the bucket `bucket` carries as its policy, as the reading the decisions
/// above are taken from.
async fn carried_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> CarriedPolicy {
    match s3_client(ctx, region)
        .get_bucket_policy()
        .bucket(bucket)
        .send()
        .await
    {
        // A bucket whose policy Amazon S3 reports, or reports as empty: what it says decides.
        Ok(answer) => CarriedPolicy::Stated(answer.policy().unwrap_or_default().to_string()),
        Err(error) => {
            // A bucket Amazon S3 reports carrying no policy grants this service nothing, which
            // is a decided answer — the empty document says exactly that; anything else leaves
            // the permissions unknown.
            if ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error)
                == Some(NO_SUCH_BUCKET_POLICY_CODE)
            {
                return CarriedPolicy::Stated(String::new());
            }
            ::tracing::warn!(
                bucket = %bucket,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the bucket's own policy could not be read from object storage"
            );
            CarriedPolicy::Unknown
        }
    }
}

/// Whether `document` ALLOWS this service's principal the call `action` on `resource` with
/// `context` carried as the request's condition context.
///
/// The tree's one evaluation of a policy document (`service_common::iam_authorization`), so this
/// service decides a bucket policy exactly as every other service does: anything that is not an
/// allow — a document stating nothing about this principal, a grant whose conditions this call
/// does not satisfy, an explicit deny — admits nothing.
fn admits(document: &str, action: &str, resource: &str, context: &[(String, String)]) -> bool {
    let principals = [PRIVATE_CA_SERVICE_PRINCIPAL.to_string()];
    let request = ::service_common::iam_authorization::Request::new(action, resource, &principals)
        .with_context(context);
    ::service_common::iam_authorization::resource_decision(document, &request)
        == ::service_common::iam_authorization::Decision::Allowed
}

/// The two confused-deputy keys AWS documents a grant to this service being scoped by, carrying
/// the authority the call is made for and the account it belongs to, so a statement narrowed to
/// one authority or one account is decided against THIS call's own.
fn confused_deputy_context(source_arn: &str, source_account: &str) -> [(String, String); 2] {
    [
        (SOURCE_ARN_CONDITION_KEY.to_string(), source_arn.to_string()),
        (
            SOURCE_ACCOUNT_CONDITION_KEY.to_string(),
            source_account.to_string(),
        ),
    ]
}

/// The same context for the OBJECT WRITE a deposit performs, which carries one thing more: the
/// canned ACL that write names ([`REPORT_OBJECT_CANNED_ACL`]), the value a grant written as AWS
/// documents it conditions the write on.
fn deposit_context(source_arn: &str, source_account: &str) -> [(String, String); 3] {
    let [arn, account] = confused_deputy_context(source_arn, source_account);
    [
        arn,
        account,
        (
            OBJECT_CANNED_ACL_CONDITION_KEY.to_string(),
            REPORT_OBJECT_CANNED_ACL.to_string(),
        ),
    ]
}

/// IAM's global condition key naming the RESOURCE a service is acting for, which is the
/// authority a Private CA write is made on behalf of.
pub const SOURCE_ARN_CONDITION_KEY: &str = "aws:SourceArn";

/// IAM's global condition key naming the ACCOUNT that resource belongs to.
pub const SOURCE_ACCOUNT_CONDITION_KEY: &str = "aws:SourceAccount";

/// The error code Amazon S3 answers a read of the policy of a bucket that carries none with,
/// which says the bucket has no policy rather than that the read failed.
const NO_SUCH_BUCKET_POLICY_CODE: &str = "NoSuchBucketPolicy";

/// The error code Amazon S3 answers a read of the Block Public Access configuration of a bucket
/// that carries none with.
const NO_SUCH_PUBLIC_ACCESS_BLOCK_CODE: &str = "NoSuchPublicAccessBlockConfiguration";

/// Whether the bucket `bucket` blocks the publicly readable objects a CRL configuration taking
/// the default `S3ObjectAcl` would write.
///
/// "If you have have enabled the Block Public Access (BPA) feature in your S3 account, then you
/// must specify the value of this parameter as `BUCKET_OWNER_FULL_CONTROL`, and not doing so
/// results in an error." (`CrlConfiguration$S3ObjectAcl`.) The switch that decides is the one
/// Amazon S3 documents for a write carrying a public ACL (`BlockPublicAcls`: "PUT Object calls
/// fail if the request includes a public ACL"), read off the bucket itself.
///
/// `false` for every answer that is not Amazon S3 reporting that switch on — a bucket carrying
/// no configuration at all, and any failure to ask — since a refusal has to be grounded in what
/// object storage answered.
pub async fn bucket_blocks_public_objects(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
) -> bool {
    match s3_client(ctx, region)
        .get_public_access_block()
        .bucket(bucket)
        .send()
        .await
    {
        Ok(answer) => answer
            .public_access_block_configuration()
            .and_then(::aws_sdk_s3::types::PublicAccessBlockConfiguration::block_public_acls)
            .unwrap_or(false),
        Err(error) => {
            if ::aws_smithy_types::error::metadata::ProvideErrorMetadata::code(&error)
                != Some(NO_SUCH_PUBLIC_ACCESS_BLOCK_CODE)
            {
                ::tracing::warn!(
                    bucket = %bucket,
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the bucket's Block Public Access settings could not be read from object \
                     storage"
                );
            }
            false
        }
    }
}

/// Why the CRL configuration `revocation` is one this service will not publish to the bucket
/// it names, or `None` when it is one it will.
///
/// The ONE place `CreateCertificateAuthority` and `UpdateCertificateAuthority` read these two
/// rules out of, so the same configuration is admitted or refused the same way whichever call
/// carries it, in the same sentence:
///
/// 1. the bucket's own policy has to open the bucket to this service's principal
///    ([`bucket_withholds_from_private_ca`]), which is the permission
///    [`CRL_BUCKET_PERMISSION_MESSAGE`] names;
/// 2. a configuration that leaves `S3ObjectAcl` at its publicly readable default cannot be
///    served by a bucket that blocks public objects ([`bucket_blocks_public_objects`]), which
///    is the conflict [`BUCKET_PERMISSION_ERROR_MESSAGE`] sends a caller to.
///
/// `source_arn` is the authority the CRLs are published for — the one a grant's `aws:SourceArn`
/// is judged against — and `source_account` the account it belongs to.
///
/// Call it with NO store guard held: it awaits.
pub async fn crl_bucket_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    revocation: Option<&RevocationConfiguration>,
    source_arn: &str,
    source_account: &str,
) -> Option<&'static str> {
    let crl = revocation
        .and_then(|revocation| revocation.crl_configuration.as_ref())
        .filter(|crl| crl.enabled)?;
    let bucket = crl.s3_bucket_name.as_deref()?;
    if bucket_withholds_from_private_ca(
        ctx,
        region,
        bucket,
        BUCKET_LOCATION_ACTION,
        &bucket_arn(bucket),
        source_arn,
        source_account,
    )
    .await
    {
        return Some(CRL_BUCKET_PERMISSION_MESSAGE);
    }
    if crl.s3_object_acl.as_deref().unwrap_or(DEFAULT_S3_OBJECT_ACL) == DEFAULT_S3_OBJECT_ACL
        && bucket_blocks_public_objects(ctx, region, bucket).await
    {
        return Some(BUCKET_PERMISSION_ERROR_MESSAGE);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the probe a CRL configuration leaves in its bucket is the one its `S3ObjectAcl`
    /// names — the private key for the privately held form, the public one for the publicly
    /// readable form a configuration naming no value takes — and it is written with the same
    /// canned ACL the CRLs themselves are.
    #[test]
    fn the_probe_follows_the_object_acl_the_configuration_names() {
        // (case, the configured S3ObjectAcl, the probe key, the canned ACL)
        let rows = [
            (
                "privately held CRLs",
                Some("BUCKET_OWNER_FULL_CONTROL"),
                PERMISSION_PROBE_KEY_PRIVATE,
                "bucket-owner-full-control",
            ),
            (
                "publicly readable CRLs",
                Some("PUBLIC_READ"),
                PERMISSION_PROBE_KEY_PUBLIC,
                "public-read",
            ),
            (
                "no value, which takes the publicly readable default",
                None,
                PERMISSION_PROBE_KEY_PUBLIC,
                "public-read",
            ),
        ];
        for (case, acl, key, canned) in rows {
            let revocation = RevocationConfiguration {
                crl_configuration: Some(CrlConfiguration {
                    enabled: true,
                    expiration_in_days: Some(7),
                    s3_bucket_name: Some("revocation".to_string()),
                    s3_object_acl: acl.map(str::to_string),
                    ..CrlConfiguration::default()
                }),
                ocsp_configuration: None,
            };
            let probe = due_permission_probe(Some(&revocation));
            assert_eq!(
                probe,
                Some(PermissionProbe {
                    bucket: "revocation".to_string(),
                    key,
                    canned_acl: canned,
                }),
                "case {case:?}: expected the probe {key:?} written {canned:?}, got {probe:?}"
            );
        }
    }

    /// RULE: a configuration that publishes no CRL at all owes its bucket no probe — there is
    /// no write access to prove.
    #[test]
    fn a_configuration_that_publishes_nothing_owes_no_probe() {
        // (case, the revocation configuration)
        let rows: [(&str, Option<RevocationConfiguration>); 4] = [
            ("no revocation configuration at all", None),
            (
                "an empty revocation configuration",
                Some(RevocationConfiguration::default()),
            ),
            (
                "CRLs disabled",
                Some(RevocationConfiguration {
                    crl_configuration: Some(CrlConfiguration::default()),
                    ocsp_configuration: None,
                }),
            ),
            (
                "CRLs enabled with no bucket named",
                Some(RevocationConfiguration {
                    crl_configuration: Some(CrlConfiguration {
                        enabled: true,
                        ..CrlConfiguration::default()
                    }),
                    ocsp_configuration: None,
                }),
            ),
        ];
        for (case, revocation) in rows {
            let probe = due_permission_probe(revocation.as_ref());
            assert!(
                probe.is_none(),
                "case {case:?}: expected no probe, got {probe:?}"
            );
        }
    }

    /// RULE: the ARNs a bucket policy's `Resource` names are built from the bucket and the key
    /// alone — a bucket name is globally unique, so neither carries a Region or an account.
    #[test]
    fn the_bucket_and_object_arns_carry_no_region_or_account() {
        // (case, bucket, key, the object ARN)
        let rows = [
            (
                "a report under its authority's folder",
                "pca-audit",
                "audit-report/11111111-2222-3333-4444-555555555555/report.csv",
                "arn:aws:s3:::pca-audit/audit-report/11111111-2222-3333-4444-555555555555/\
                 report.csv",
            ),
            (
                "a probe at the bucket's root",
                "pca.revocation-01",
                PERMISSION_PROBE_KEY_PRIVATE,
                "arn:aws:s3:::pca.revocation-01/acm-pca-permission-test-key-private",
            ),
        ];
        for (case, bucket, key, expected) in rows {
            let bucket_only = bucket_arn(bucket);
            assert_eq!(
                bucket_only,
                format!("arn:aws:s3:::{bucket}"),
                "case {case:?}: expected the bucket's own ARN, got {bucket_only:?}"
            );
            let object = bucket_object_arn(bucket, key);
            assert_eq!(
                object, expected,
                "case {case:?}: expected {expected:?}, got {object:?}"
            );
        }
    }

    /// The bucket a deposit is judged for, and the object the report would be written at.
    const DESTINATION: &str = "pca-audit-reports";
    const DEPOSIT_KEY: &str =
        "audit-report/0f9e3a21-4b5c-4d6e-8f70-1a2b3c4d5e6f/9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d.json";

    /// The authority the report is about, and the account it belongs to.
    const SUBJECT_AUTHORITY: &str = "arn:aws:acm-pca:eu-west-1:000000000000:certificate-authority/\
                                     0f9e3a21-4b5c-4d6e-8f70-1a2b3c4d5e6f";
    const SUBJECT_ACCOUNT: &str = "000000000000";

    /// ANOTHER authority of the same account and Region — what a grant scoped to a different
    /// certificate authority names. It is only ever a value a statement is written against.
    const OTHER_AUTHORITY: &str = "arn:aws:acm-pca:eu-west-1:000000000000:certificate-authority/\
                                   99999999-9999-4999-8999-999999999999";

    /// AWS's documented bucket policy for an audit-report destination, with the
    /// `aws:SourceArn` clause written under `operator` with `arn` as its value: the
    /// bucket-level reads on the bucket itself and the object write on the objects under it,
    /// the write scoped by the canned ACL it carries.
    fn documented_policy(operator: &str, arn: &str) -> String {
        ::serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Effect": "Allow",
                    "Principal": {"Service": PRIVATE_CA_SERVICE_PRINCIPAL},
                    "Action": [BUCKET_ACL_READ_ACTION, BUCKET_LOCATION_ACTION],
                    "Resource": bucket_arn(DESTINATION),
                    "Condition": {
                        "StringEquals": {SOURCE_ACCOUNT_CONDITION_KEY: SUBJECT_ACCOUNT},
                        operator: {SOURCE_ARN_CONDITION_KEY: arn},
                    },
                },
                {
                    "Effect": "Allow",
                    "Principal": {"Service": PRIVATE_CA_SERVICE_PRINCIPAL},
                    "Action": [OBJECT_WRITE_ACTION, "s3:PutObjectAcl"],
                    "Resource": format!("{}/*", bucket_arn(DESTINATION)),
                    "Condition": {
                        "StringEquals": {
                            SOURCE_ACCOUNT_CONDITION_KEY: SUBJECT_ACCOUNT,
                            OBJECT_CANNED_ACL_CONDITION_KEY: REPORT_OBJECT_CANNED_ACL,
                        },
                        operator: {SOURCE_ARN_CONDITION_KEY: arn},
                    },
                },
            ],
        })
        .to_string()
    }

    /// A single statement granting this service `actions` on the bucket and its objects, under
    /// `condition` when a row names one.
    fn grant(actions: &[&str], condition: Option<::serde_json::Value>) -> String {
        let mut statement = ::serde_json::json!({
            "Effect": "Allow",
            "Principal": {"Service": PRIVATE_CA_SERVICE_PRINCIPAL},
            "Action": actions,
            "Resource": [
                bucket_arn(DESTINATION),
                format!("{}/*", bucket_arn(DESTINATION)),
            ],
        });
        if let Some(condition) = condition {
            statement["Condition"] = condition;
        }
        ::serde_json::json!({"Version": "2012-10-17", "Statement": [statement]}).to_string()
    }

    /// RULE: the deposit this service makes is the object write it performs, so the request the
    /// destination's policy is judged against carries what that write carries — the canned ACL
    /// the object is written with ([`OBJECT_CANNED_ACL_CONDITION_KEY`]) beside the
    /// confused-deputy keys naming the authority the report is about and its account — and the
    /// deposit is admitted only by a document admitting EVERY call it is made of, under
    /// whichever of IAM's ARN comparisons the grant's `aws:SourceArn` clause is written with.
    ///
    /// The rows differ along what the rule generalises over: the operator the `aws:SourceArn`
    /// clause is written with (`StringEquals`, `ArnEquals`, `ArnLike`, the last with a wildcard
    /// — the three spellings AWS's documented policy for this service is published in), the
    /// authority that clause names, the canned ACL the write is conditioned on, which calls of
    /// the deposit are granted, and an explicit refusal.
    #[test]
    fn the_deposit_is_admitted_only_by_a_policy_admitting_the_write_it_carries() {
        // (case, the bucket's policy document, whether it admits the deposit)
        let rows = [
            (
                "AWS's documented policy, its source ARN under StringEquals",
                documented_policy("StringEquals", SUBJECT_AUTHORITY),
                true,
            ),
            (
                "AWS's documented policy, its source ARN under ArnEquals",
                documented_policy("ArnEquals", SUBJECT_AUTHORITY),
                true,
            ),
            (
                "AWS's documented policy, its source ARN under ArnLike",
                documented_policy("ArnLike", SUBJECT_AUTHORITY),
                true,
            ),
            (
                "AWS's documented policy, its source ARN an ArnLike wildcard over the account's \
                 authorities",
                documented_policy(
                    "ArnLike",
                    "arn:aws:acm-pca:eu-west-1:000000000000:certificate-authority/*",
                ),
                true,
            ),
            (
                "the same policy scoped by StringEquals to another authority",
                documented_policy("StringEquals", OTHER_AUTHORITY),
                false,
            ),
            (
                "the same policy scoped by ArnEquals to another authority",
                documented_policy("ArnEquals", OTHER_AUTHORITY),
                false,
            ),
            (
                "the same policy scoped by ArnLike to another authority",
                documented_policy("ArnLike", OTHER_AUTHORITY),
                false,
            ),
            (
                "the same policy scoped by an ArnLike wildcard over another Region's authorities",
                documented_policy(
                    "ArnLike",
                    "arn:aws:acm-pca:us-east-1:000000000000:certificate-authority/*",
                ),
                false,
            ),
            (
                "a grant of every call, unconditioned",
                grant(&[BUCKET_ACL_READ_ACTION, OBJECT_WRITE_ACTION], None),
                true,
            ),
            (
                "a grant conditioned on the canned ACL this write carries",
                grant(
                    &[BUCKET_ACL_READ_ACTION, OBJECT_WRITE_ACTION],
                    Some(::serde_json::json!({
                        "StringEquals": {
                            OBJECT_CANNED_ACL_CONDITION_KEY: REPORT_OBJECT_CANNED_ACL,
                        },
                    })),
                ),
                true,
            ),
            (
                "a grant conditioned on another canned ACL",
                grant(
                    &[BUCKET_ACL_READ_ACTION, OBJECT_WRITE_ACTION],
                    Some(::serde_json::json!({
                        "StringEquals": {OBJECT_CANNED_ACL_CONDITION_KEY: "public-read"},
                    })),
                ),
                false,
            ),
            (
                "a grant of the object write alone",
                grant(&[OBJECT_WRITE_ACTION], None),
                false,
            ),
            (
                "a grant of the bucket-level read alone",
                grant(&[BUCKET_ACL_READ_ACTION], None),
                false,
            ),
            (
                "a grant naming neither call",
                grant(&[BUCKET_LOCATION_ACTION], None),
                false,
            ),
            (
                "a bucket carrying no policy at all",
                String::new(),
                false,
            ),
        ];

        for (case, document, admitted) in rows {
            let reached = document_admits_deposit(
                &document,
                DESTINATION,
                DEPOSIT_KEY,
                SUBJECT_AUTHORITY,
                SUBJECT_ACCOUNT,
            );
            assert_eq!(
                reached, admitted,
                "case {case:?}: expected the deposit to be admitted={admitted}, got {reached} \
                 (document {document})"
            );
        }
    }

    /// RULE: the condition context that decision is taken with carries the two confused-deputy
    /// keys AWS documents such a grant being scoped by AND the canned ACL the object write
    /// names, so a grant written as AWS documents it is satisfied by the write it was written
    /// for.
    #[test]
    fn the_deposit_context_carries_the_canned_acl_beside_the_confused_deputy_keys() {
        let context = deposit_context(SUBJECT_AUTHORITY, SUBJECT_ACCOUNT);
        // (case, the condition key, the value the request carries for it)
        let rows = [
            (
                "the authority the report is about",
                SOURCE_ARN_CONDITION_KEY,
                SUBJECT_AUTHORITY,
            ),
            (
                "the account it belongs to",
                SOURCE_ACCOUNT_CONDITION_KEY,
                SUBJECT_ACCOUNT,
            ),
            (
                "the canned ACL the deposit is written with",
                OBJECT_CANNED_ACL_CONDITION_KEY,
                REPORT_OBJECT_CANNED_ACL,
            ),
        ];
        for (case, key, value) in rows {
            let carried = context
                .iter()
                .find(|(carried_key, _)| carried_key == key)
                .map(|(_, carried_value)| carried_value.as_str());
            assert_eq!(
                carried,
                Some(value),
                "case {case:?}: expected the context to carry {key:?}={value:?}, got {carried:?} \
                 ({context:?})"
            );
        }
    }
}
