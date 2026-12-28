// SPDX-License-Identifier: CC0-1.0

//! The codes this service PUBLISHES for the AWS resources that back a customer's
//! Lightsail resources: the support code every record reports, and the handle the
//! object-storage plane holds a bucket's store under.
//!
//! A support code is the pair of values the service's own support team looks a
//! record up by — the account the service holds the backing resource in and the
//! identifier the service that runs that resource knows it by — and the store
//! handle is the name that plane holds the store under. What identifies a
//! Lightsail record to a CALLER — the
//! account the call was signed for, the record's own id in its ARN — is reported
//! by the members that carry those, and never composed into one of these codes.

use super::*;

/// Domain separation for the digest an AWS resource id is cut from
/// ([`backing_resource_id`]), so the id of the resource behind a record and any
/// other value this store digests from the same identifier cannot coincide.
const BACKING_RESOURCE_LABEL: &[u8] = b"lightsail-support-code";

/// Domain separation for the digest the account a support code names is cut from
/// ([`backing_account_id`]).
const BACKING_ACCOUNT_LABEL: &[u8] = b"lightsail-backing-account";

/// How many decimal digits an AWS account number carries: 12.
const ACCOUNT_DIGITS: usize = 12;

/// How many hexadecimal characters an AWS resource id carries after its type
/// prefix: 17, the long-id form (`vol-0123456789abcdef0`).
const BACKING_RESOURCE_ID_HEX: usize = 17;

/// The type prefix the object-storage plane's own name for a store carries
/// ([`backing_bucket_store_id`]).
const BUCKET_STORE_PREFIX: &str = "bucket";

/// The support code a resource reports: "The support code. Include this code in
/// your email to support when you have questions about an instance or another
/// resource in Lightsail. This code enables our support team to look up your
/// Lightsail information" (`Disk$supportCode`, and the same sentence on every
/// resource that carries one).
///
/// What the support team looks the resource up by is the AWS resource that BACKS
/// the Lightsail record, so the code is that resource's ADDRESS in the service
/// that runs it: the account the Lightsail service holds it in
/// ([`backing_account_id`]), a `/`, and the identifier that service knows the
/// resource by — `000000000000/vol-0123456789abcdef0` for the block storage
/// volume a Lightsail disk is. It is therefore neither the account the call was
/// signed for nor the Lightsail record's own id: both of those belong to the
/// record's ARN, and a code composed of them names nothing the support team can
/// look up.
///
/// `backing` is that identifier: an AWS resource id where the backing resource
/// has one ([`backing_volume_id`] and its siblings), the handle the
/// object-storage plane holds a bucket's store under
/// ([`backing_bucket_store_id`]), and otherwise the value the backing service
/// addresses the resource BY — the key pair's name for an EC2 key pair, the
/// address itself for a reserved public address, the name a managed resource is
/// held under. One resource therefore reports one code for its whole lifetime and
/// no two resources share one.
///
/// Whichever of those it is, it is an address in the service that RUNS the
/// resource, and so a value of that service's own form — a type-prefixed resource
/// id, a name, an address. It is never an identifier of THIS service's record
/// keeping: a code is therefore written in none of the forms a digest or a minted
/// record id takes (hexadecimal cut into fields of 8, 4, 4, 4 and 12, or an
/// unbroken run of the 32, 40 or 64 characters a digest is published in), because
/// a value of one of those names the record a caller already reads in the ARN
/// rather than anything the support team can look up.
///
/// The ONE owner of that form, so every resource of this service that carries a
/// support code reports one built the same way.
pub fn support_code(backing: &str) -> String {
    format!("{}/{backing}", backing_account_id())
}

/// The AWS account the Lightsail service holds a customer's backing resources in:
/// the first field of every support code.
///
/// It is the SERVICE's own account rather than the account the call was signed
/// for — a customer never holds the volumes, machines and images behind their
/// Lightsail resources in their own account, which is why those resources are
/// reached through support rather than through EC2 — so it is one number for this
/// service, cut from a digest of a fixed label rather than read off the request.
fn backing_account_id() -> String {
    let mut hasher = Sha256::new();
    hasher.update(BACKING_ACCOUNT_LABEL);
    hasher
        .finalize()
        .iter()
        .take(ACCOUNT_DIGITS)
        .map(|byte| char::from(b'0' + byte % 10))
        .collect()
}

/// The id of the AWS resource of type `prefix` that backs the Lightsail record
/// `id`: `<prefix>-<17 hexadecimal characters>`, the long-id form AWS issues
/// ids in.
///
/// Cut from a ONE-WAY digest of the record's own id, so the backing resource
/// keeps one id for the Lightsail resource's lifetime — every read reports the
/// same support code — while the record's internal identifier cannot be read
/// back out of what that id is keyed to.
fn backing_resource_id(prefix: &str, id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(BACKING_RESOURCE_LABEL);
    hasher.update(prefix.as_bytes());
    hasher.update(id.as_bytes());
    let hex = hex::encode(hasher.finalize());
    format!("{prefix}-{}", &hex[..BACKING_RESOURCE_ID_HEX])
}

/// The id of the block storage volume a Lightsail disk IS — the disk a Lightsail
/// block storage disk is, as the service's own account holds it.
pub fn backing_volume_id(id: &str) -> String {
    backing_resource_id("vol", id)
}

/// The id of the volume snapshot a Lightsail disk snapshot IS.
pub fn backing_snapshot_id(id: &str) -> String {
    backing_resource_id("snap", id)
}

/// The id of the virtual machine a Lightsail instance RUNS as.
pub fn backing_instance_id(id: &str) -> String {
    backing_resource_id("i", id)
}

/// The id of the machine image a Lightsail instance snapshot IS: an instance
/// snapshot is the image an instance is recreated from, so the backing resource
/// is an image rather than a volume snapshot.
pub fn backing_image_id(id: &str) -> String {
    backing_resource_id("ami", id)
}

/// The identifier the relational database service holds a Lightsail managed
/// database's DB INSTANCE under, in the service's own account:
/// `ls-<[`MANAGED_RESOURCE_ID_HEX`] hexadecimal characters>`.
///
/// A Lightsail managed database is a DB instance the Lightsail service runs for
/// the account in an account of its own, so the database's backing resource is
/// addressed there the way that service addresses a DB instance: by the
/// identifier it was created under, which the Lightsail service assigns rather
/// than taking from the name the caller gave the Lightsail database. It is
/// therefore the same identifier the FIRST LABEL of the endpoint host this
/// service publishes for the database carries
/// ([`super::relational_database_endpoint_address`]) — one database, one backing DB
/// instance, named once — and it is the identifier its support code names.
///
/// Cut from a one-way digest of the record's own id, for the reason
/// [`backing_resource_id`] is: the identifier is stable for the database's
/// lifetime, and the record's internal id cannot be read back out of it.
pub fn backing_database_id(id: &str) -> String {
    managed_resource_id(DATABASE_SERVICE_NAMESPACE, id)
}

/// The name the DNS service holds a Lightsail DNS zone under, in the service's
/// own account: a managed-resource identifier of this service's own
/// ([`managed_resource_id`]).
///
/// A Lightsail DNS zone is a hosted zone the Lightsail service holds for the
/// account in an account of its own — which is why a domain of this service
/// reports the state of the Route 53 delegation TO it
/// (`Domain$registeredDomainDelegationInfo`, "an object that describes the state
/// of the Route 53 domain delegation to a Lightsail DNS zone") rather than
/// reporting a zone of the caller's own — so the zone behind the record is
/// addressed there by the identifier the Lightsail service gave it, and not by
/// the domain name the zone is for: one name can be held as more than one zone,
/// so the name identifies no single zone to look up.
pub fn backing_dns_zone_id(id: &str) -> String {
    managed_resource_id(DNS_SERVICE_NAMESPACE, id)
}

/// The Amazon Resource Name the certificate manager holds the certificate behind
/// a Lightsail SSL/TLS certificate record under, in the service's own account.
///
/// A Lightsail certificate is issued, renewed and revoked by the certificate
/// manager of the Region the Lightsail resource is in, and that service addresses
/// a certificate by its ARN alone: it issues no other identifier for one, and the
/// name the caller gave the Lightsail record is the Lightsail control plane's
/// name for it rather than anything that service holds. So the certificate's
/// support code names that ARN, whose own resource id is cut from a one-way
/// digest of the record's id exactly as every other backing identifier here is.
pub fn backing_certificate_arn(region: &str, id: &str) -> String {
    let hex = managed_resource_digest_hex(CERTIFICATE_MANAGER_NAMESPACE, id, UUID_HEX_CHARACTERS);
    format!(
        "arn:aws:{CERTIFICATE_MANAGER_NAMESPACE}:{region}:{}:certificate/{}",
        backing_account_id(),
        hyphenated_uuid(&hex)
    )
}

/// The identifier the Lightsail service holds a resource it RUNS FOR an account
/// in an account of its OWN under: [`MANAGED_RESOURCE_PREFIX`], a `-`, and
/// [`MANAGED_RESOURCE_ID_HEX`] hexadecimal characters.
///
/// Where a Lightsail resource is served by another AWS service rather than being
/// an AWS resource of a type that service issues ids for — the DB instance a
/// managed database runs as, the hosted zone a domain's recordsets live in —
/// that service holds it under a name the LIGHTSAIL service gave it, in this
/// service's own form, rather than under the name the caller gave the Lightsail
/// record. So that identifier is what the record's support code names; the
/// caller's name stays the Lightsail control plane's name for the resource.
///
/// `namespace` separates the digests of one kind of backing resource from
/// another's, so a database and a zone of one record are two identifiers.
///
/// Cut from a one-way digest of the record's own id, for the reason
/// [`backing_resource_id`] is: the identifier is stable for the resource's
/// lifetime, and the record's internal id cannot be read back out of it.
pub fn managed_resource_id(namespace: &str, id: &str) -> String {
    format!(
        "{MANAGED_RESOURCE_PREFIX}-{}",
        managed_resource_digest_hex(namespace, id, MANAGED_RESOURCE_ID_HEX)
    )
}

/// The type prefix the identifier of a resource the Lightsail service runs for an
/// account in an account of its own carries: `ls`, the service's own.
const MANAGED_RESOURCE_PREFIX: &str = "ls";

/// How many hexadecimal characters such an identifier carries after that prefix:
/// 40, the width the service writes them in.
const MANAGED_RESOURCE_ID_HEX: usize = 40;

/// The namespace of the service that runs a managed relational database.
const DATABASE_SERVICE_NAMESPACE: &str = "rds";

/// The namespace of the service that holds a DNS zone.
const DNS_SERVICE_NAMESPACE: &str = "route53";

/// The namespace of the service that issues a certificate, which is both the
/// service name inside its ARNs and the domain separation of the digest its
/// resource ids are cut from.
const CERTIFICATE_MANAGER_NAMESPACE: &str = "acm";

/// How many hexadecimal characters a UUID carries, across its five fields.
const UUID_HEX_CHARACTERS: usize = 32;

/// The widths of a UUID's five fields, in characters.
const UUID_FIELD_WIDTHS: [usize; 5] = [8, 4, 4, 4, 12];

/// `hex` written as a UUID: its first [`UUID_HEX_CHARACTERS`] characters cut into
/// the five fields [`UUID_FIELD_WIDTHS`] gives, joined by `-`.
///
/// The ONE owner of that rendering, so the record ids this store mints
/// ([`ComAmazonawsLightsailLightsail20161128State::mint_uuid`]) and the resource
/// ids of another service's ARNs ([`backing_certificate_arn`]) are written the
/// same way.
pub fn hyphenated_uuid(hex: &str) -> String {
    let mut rest = hex;
    let mut fields: Vec<&str> = Vec::with_capacity(UUID_FIELD_WIDTHS.len());
    for width in UUID_FIELD_WIDTHS {
        let (field, remainder) = rest.split_at(width.min(rest.len()));
        fields.push(field);
        rest = remainder;
    }
    fields.join("-")
}

/// `characters` hexadecimal characters cut from a one-way digest of the record id
/// `id`, under the domain separation `namespace`.
///
/// The ONE owner of that cut, so every identifier of a resource this service
/// holds in another service's account is derived the same way: from the record
/// alone, so one record keeps one backing identifier for its whole lifetime,
/// and one-way, so the record's internal id cannot be read back out of it.
fn managed_resource_digest_hex(namespace: &str, id: &str, characters: usize) -> String {
    let mut hasher = Sha256::new();
    hasher.update(BACKING_RESOURCE_LABEL);
    hasher.update(namespace.as_bytes());
    hasher.update(id.as_bytes());
    let hex = hex::encode(hasher.finalize());
    hex.chars().take(characters).collect()
}

/// The handle the object-storage plane holds a Lightsail bucket's store under, in
/// the service's own account.
///
/// A bucket's store is NOT addressed by the name the caller gave the bucket: that
/// name is the bucket's address in the Lightsail control plane and in the object
/// endpoint a client signs its object requests to, while the store behind it is
/// one the service holds under a name of its own — one the plane keyed to the
/// bucket when it provisioned the store, in the same type-prefixed form every
/// other backing resource of this service is addressed by
/// ([`backing_resource_id`]) and in none of the forms a digest or a minted record
/// id is written in.
///
/// That handle is what the entries of the calls that plane serves DETAIL, and
/// what the bucket's support code names, so neither member publishes the name the
/// caller gave the bucket.
pub fn backing_bucket_store_id(id: &str) -> String {
    backing_resource_id(BUCKET_STORE_PREFIX, id)
}
