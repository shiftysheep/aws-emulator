// SPDX-License-Identifier: CC0-1.0

//! The codes this service PUBLISHES for the AWS resources that back a customer's
//! Lightsail resources: the support code every record reports, and the handle the
//! object-storage plane holds a bucket's store under.
//!
//! A support code is the pair of values the service's own support team looks a
//! record up by — the account the service holds the backing resource in and the
//! identifier the service that runs that resource knows it by — and the store
//! handle is an opaque token. What identifies a Lightsail record to a CALLER — the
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

/// Domain separation for the digest behind a bucket's store handle
/// ([`backing_bucket_store_id`]), so a bucket's store handle and the id its
/// support code names are two values rather than one.
const BUCKET_STORE_LABEL: &[u8] = b"lightsail-bucket-store";

/// How many decimal digits an AWS account number carries: 12.
const ACCOUNT_DIGITS: usize = 12;

/// How many hexadecimal characters an AWS resource id carries after its type
/// prefix: 17, the long-id form (`vol-0123456789abcdef0`).
const BACKING_RESOURCE_ID_HEX: usize = 17;

/// The hexadecimal characters an opaque code carries, and where its fields are
/// cut: 32, in fields of 8, 4, 4, 4 and 12 — the form every identifier this
/// service mints for a resource of its own is written in (the id an ARN carries,
/// as the modelled `Instance$arn` documentation shows it).
const OPAQUE_CODE_HEX: usize = 32;
/// See [`OPAQUE_CODE_HEX`].
const OPAQUE_CODE_FIELDS: [usize; 5] = [8, 4, 4, 4, 12];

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

/// An opaque code for `seed`, under the domain `label`: [`OPAQUE_CODE_HEX`]
/// hexadecimal characters of a one-way digest, cut into [`OPAQUE_CODE_FIELDS`].
///
/// One `seed` gives one code, every time: the value a record publishes is stable
/// across reads and across this store's own restarts of the same record, which is
/// what lets a caller quote it later.
fn opaque_code(label: &[u8], seed: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(label);
    hasher.update(seed.as_bytes());
    let hex = hex::encode(hasher.finalize());
    let mut code = String::with_capacity(OPAQUE_CODE_HEX + OPAQUE_CODE_FIELDS.len() - 1);
    let mut cut = 0;
    for (position, field) in OPAQUE_CODE_FIELDS.iter().enumerate() {
        if position > 0 {
            code.push('-');
        }
        code.push_str(&hex[cut..cut + field]);
        cut += field;
    }
    code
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

/// The handle the object-storage plane holds a Lightsail bucket's store under, in
/// the service's own account.
///
/// A bucket's store is NOT addressed by the name the caller gave the bucket: that
/// name is the bucket's address in the Lightsail control plane and in the object
/// endpoint a client signs its object requests to, while the store behind it is
/// one the service holds under a handle of its own. An object store is not an
/// AWS resource with a type-prefixed resource id ([`backing_resource_id`]) — the
/// plane that serves it holds it under an opaque handle.
///
/// That handle is what the entries of the calls that plane serves DETAIL, and
/// what the bucket's support code names, so neither member publishes the name the
/// caller gave the bucket.
pub fn backing_bucket_store_id(id: &str) -> String {
    opaque_code(BUCKET_STORE_LABEL, id)
}
