// SPDX-License-Identifier: CC0-1.0

//! The ROLE Amazon EKS itself authenticates as.
//!
//! Amazon EKS reaches the Kubernetes API of a cluster it manages as an
//! authenticated principal of its own: the service-linked role it assumes in the
//! account, filed under the IAM path reserved for one
//! (`role/aws-service-role/<service principal>/<role name>`).
//!
//! That access does NOT travel through an access entry of the cluster: the
//! access-entry slice holds only what the account's own calls put there — the
//! bootstrap grant `CreateCluster` materialises for the principal that called it
//! ([`super::cluster_creator_access`]) and whatever `CreateAccessEntry` writes
//! later — so no reader of the slice reports an entry for this role.
//!
//! Nothing here mints an IAM role: the role belongs to the account.

use super::*;

/// The name IAM holds Amazon EKS's service-linked role under.
pub const EKS_SERVICE_LINKED_ROLE_NAME: &str = "AWSServiceRoleForAmazonEKS";

/// The ARN of Amazon EKS's service-linked role in this account:
/// `arn:<partition>:iam::<account>:role/aws-service-role/<service
/// principal>/<role name>`.
///
/// IAM files a service-linked role under the service principal of the service it
/// is linked to, which is this service's own [`EKS_SERVICE_PRINCIPAL`]. IAM is
/// global, which is what the empty region renders, and the account is the one
/// this emulator serves — the same account every ARN it mints carries.
pub fn eks_service_linked_role_arn() -> String {
    ::engine::emulator_arn(
        "iam",
        "",
        &format!("role/aws-service-role/{EKS_SERVICE_PRINCIPAL}/{EKS_SERVICE_LINKED_ROLE_NAME}"),
    )
}
