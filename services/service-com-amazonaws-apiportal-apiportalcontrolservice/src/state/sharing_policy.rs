// SPDX-License-Identifier: CC0-1.0

//! The sharing policy of a product: the sub-resource `PutProductSharingPolicy` writes,
//! `GetProductSharingPolicy` reads and `DeleteProductSharingPolicy` removes.
//!
//! The policy "controls which other accounts can read the product"
//! (`smithy_query(query="doc", shape="PutProductSharingPolicy")`), and it is addressed
//! under the product that owns it (`/products/{productId}/sharingpolicy`), so the record
//! lives in that product's [`super::Product`]: deleting the product takes its policy with
//! it, and a product that was never given one holds none.

use std::collections::BTreeMap;
use std::collections::HashMap;

/// The `ResourceNotFoundException` message for a product that holds no sharing policy.
///
/// The whole sentence is fixed text: the sub-resource the request addressed is the one
/// thing missing, and the product it belongs to is named by the URI the caller already
/// wrote.
pub const SHARING_POLICY_NOT_FOUND_MESSAGE: &str = "Sharing policy does not exist";

/// The `BadRequestException` message for a `policyDocument` that is not a resource policy.
///
/// `BadRequestException` is documented as "The request is not valid. The message
/// identifies the field or value that failed validation."
/// (`smithy_query(query="shape", shape="BadRequestException")`), and this control plane
/// states that refusal as one fixed sentence naming the sub-resource the document was
/// submitted as, with no part of the document echoed into it.
pub const INVALID_POLICY_DOCUMENT_MESSAGE: &str = "Sharing policy is invalid";

/// The segment that names a product's sharing policy inside an API Portal ARN's
/// resource portion, the same one the operation URIs address it by
/// (`/products/{productId}/sharingpolicy`).
const SHARING_POLICY_SEGMENT: &str = "sharingpolicy";

/// The `productId` whose sharing policy `arn` names, or `None` when `arn` is not an API
/// Portal ARN of this account naming a sharing policy.
///
/// The policy is a sub-resource of its product, so its ARN is the product's with the
/// sub-resource appended — the form the ARN-addressed tagging surface resolves it by,
/// read here the one way the other resource ARNs of this service are read
/// ([`super::parse_product_arn`], [`super::parse_product_page_arn`]).
pub fn parse_sharing_policy_arn(arn: &str) -> Option<&str> {
    let resource = super::parse_apiportal_resource(arn)?;
    let (product_id, rest) = resource.strip_prefix("products/")?.split_once('/')?;
    (!product_id.is_empty() && rest == SHARING_POLICY_SEGMENT).then_some(product_id)
}

/// Refuse a `policyDocument` that is not a resource-based policy, naming what it failed
/// to be; `Ok(())` for one the IAM policy language admits.
///
/// `policyDocument` is "the sharing policy as a JSON resource policy document"
/// (`smithy_query(query="doc", shape="PutProductSharingPolicyRequest",
/// member="policyDocument")`), so the document has to be a document in the IAM JSON
/// policy language — the reading every service in this tree shares — and not merely text
/// that parses as JSON. Nothing about its SIZE is judged here: `PolicyDocument` carries
/// the modelled length bound, which the boundary validator enforces before the handler
/// runs.
pub fn validate_policy_document(policy_document: &str) -> Result<(), String> {
    match ::service_common::iam_policy::resource_policy_defect(policy_document) {
        Some(_) => Err(INVALID_POLICY_DOCUMENT_MESSAGE.to_string()),
        None => Ok(()),
    }
}

/// The document the store keeps for a policy a put accepted: the service's own rendering
/// of the policy, not the bytes the caller submitted.
///
/// A member carrying a policy document is parsed and written out again, so the whitespace
/// BETWEEN its JSON tokens is gone and an element the policy language types as "String or
/// Array of strings" that arrived as a one-element array is reported as that string, while
/// every value the document declares — its version, effects, principals, actions and
/// resources, member order included — is the caller's own. That rendering is the tree's one
/// ([`::service_common::iam_policy_rendering::rendered`]), applied where the document is
/// STORED so the read and every later put cannot disagree about it; it is a fixed point, so
/// a caller that puts back the document it read sees the same bytes again.
///
/// Nothing about SIZE happens here: `PolicyDocument`'s `@length` bound is judged against the
/// document as SUBMITTED, by the boundary validator that runs before the handler, so a
/// document on the ceiling is accepted and then reported in this shorter form.
pub fn stored_policy_document(policy_document: &str) -> String {
    ::service_common::iam_policy_rendering::rendered(policy_document)
}

/// One product's sharing policy, as the store holds it.
#[derive(Debug, Clone, Default)]
pub struct SharingPolicy {
    /// The `PolicyDocument` the last put carried, in the service's own rendering of it
    /// ([`stored_policy_document`]): `policyDocument` is `@required` on the read, so
    /// whatever a read reports is what some put stored.
    pub policy_document: String,
    /// The tags this sub-resource carries. `GetProductSharingPolicy` reports them, so
    /// they belong to the policy rather than to the product that owns it.
    pub tags: BTreeMap<String, String>,
}

impl SharingPolicy {
    /// `tags`, or `None` when the policy carries none: `Tags` is `@length(min: 1, max:
    /// 50)`, so an empty map is not a value the shape admits.
    pub fn tags(&self) -> Option<HashMap<String, String>> {
        if self.tags.is_empty() {
            return None;
        }
        Some(
            self.tags
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{parse_product_arn, parse_product_page_arn, product_arn};

    /// An account that is not the one this emulator presents, so a row differing only in
    /// the account segment names a resource of another account.
    const OTHER_ACCOUNT: &str = "123456789012";

    /// A product's sharing-policy ARN is that product's ARN with the sub-resource
    /// segment appended, and it names the product that owns the policy — never the
    /// product itself and never a page of it.
    ///
    /// The rows span the regions and id lengths a minted product ARN admits
    /// (`ProductId` is `@length(min: 10, max: 30)` over `^[a-z0-9]+$`,
    /// `smithy_query(query="shape", shape="ProductId")`).
    #[test]
    fn a_sharing_policy_arn_names_the_product_that_owns_the_policy() {
        for (region, product_id) in [
            ("us-west-2", "p000000001".to_string()),
            ("eu-central-1", "a".repeat(30)),
            ("us-gov-east-1", "p00000000a".to_string()),
        ] {
            let owner = product_arn(region, &product_id);
            let arn = format!("{owner}/{SHARING_POLICY_SEGMENT}");
            assert_eq!(
                parse_sharing_policy_arn(&arn),
                Some(product_id.as_str()),
                "case {arn:?}: must name {product_id}, got {:?}",
                parse_sharing_policy_arn(&arn)
            );
            // The same value is not the product's own ARN, nor a page's: one ARN names
            // exactly one resource.
            assert_eq!(
                parse_product_arn(&arn),
                None,
                "case {arn:?}: a sharing-policy ARN is not a product ARN"
            );
            assert_eq!(
                parse_product_page_arn(&arn),
                None,
                "case {arn:?}: a sharing-policy ARN is not a product-page ARN"
            );
            // The product's own ARN is not a sharing-policy ARN either.
            assert_eq!(
                parse_sharing_policy_arn(&owner),
                None,
                "case {owner:?}: a product ARN names no sharing policy"
            );
        }
    }

    /// The account segment is optional in the modelled `ResourceArn` pattern
    /// (`^arn:aws[a-z\-]*:[a-z0-9\-]+:[a-z0-9\-]*:([0-9]{12})?:.+$`,
    /// `smithy_query(query="shape", shape="ResourceArn")`), so an ARN that omits it
    /// still names this account's policy.
    #[test]
    fn a_sharing_policy_arn_may_omit_the_account_segment() {
        let arn = "arn:aws:apiportal:us-west-2::products/p000000001/sharingpolicy";
        assert_eq!(
            parse_sharing_policy_arn(arn),
            Some("p000000001"),
            "case {arn:?}: an account-less ARN must name the product, got {:?}",
            parse_sharing_policy_arn(arn)
        );
    }

    /// An ARN outside the one form this sub-resource is addressed by names no sharing
    /// policy: the rows differ in the segment that leaves that form — the service, the
    /// account, the resource type, the product id, the sub-resource spelling and what
    /// follows it.
    #[test]
    fn an_arn_outside_the_sub_resources_form_names_no_sharing_policy() {
        let account = ::engine::emulator_account_id();
        let malformed = [
            format!("arn:aws:apigateway:us-west-2:{account}:products/p000000001/sharingpolicy"),
            format!("arn:aws:apiportal:us-west-2:{OTHER_ACCOUNT}:products/p000000001/sharingpolicy"),
            format!("arn:aws:apiportal:us-west-2:{account}:portals/p000000001/sharingpolicy"),
            format!("arn:aws:apiportal:us-west-2:{account}:products//sharingpolicy"),
            format!("arn:aws:apiportal:us-west-2:{account}:products/p000000001/SHARINGPOLICY"),
            format!("arn:aws:apiportal:us-west-2:{account}:products/p000000001/sharingpolicies"),
            format!("arn:aws:apiportal:us-west-2:{account}:products/p000000001/sharingpolicy/x"),
            format!("arn:aws:apiportal:us-west-2:{account}:products/p000000001/productpages/pg00000001"),
            "not-an-arn".to_string(),
            String::new(),
        ];
        for arn in malformed {
            assert_eq!(
                parse_sharing_policy_arn(&arn),
                None,
                "case {arn:?}: must name no sharing policy, got {:?}",
                parse_sharing_policy_arn(&arn)
            );
        }
    }
}
