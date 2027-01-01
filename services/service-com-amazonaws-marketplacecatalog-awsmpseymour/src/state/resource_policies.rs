// SPDX-License-Identifier: CC0-1.0

//! The resource-based policies this catalog holds: what one attachment is, and
//! the bound the store of them is kept inside.
//!
//! A policy is held per resource ARN rather than on this catalog's own record of
//! the resource ([`ComAmazonawsMarketplacecatalogAwsmpseymourState::policy_key_for`]),
//! so the map grows with the resources callers attach to and no record of this
//! catalog bounds it. That makes the bound this module's concern, on the footing
//! every other store of this state keeps one ([`ASSESSMENT_QUOTA`],
//! [`CHANGE_SET_QUOTA`]).

use super::*;

/// How many resource-based policy attachments the store holds.
///
/// The emulator's OWN bound, as the resource-policy operations publish no quota
/// error to state one with: far above the resources a workflow an emulator
/// serves attaches a policy to, and what stops the store growing without end
/// across calls. At the bound the OLDEST attachment is dropped to make room for
/// the new one, since that is the one a caller is least likely to still be
/// reading.
pub const RESOURCE_POLICY_QUOTA: usize = 1_000;

/// The resource-based policy this catalog holds for one resource.
///
/// Carries the instant the attach happened beside the document, so the store's
/// bound ([`RESOURCE_POLICY_QUOTA`]) drops the oldest attachment rather than an
/// arbitrary one.
#[derive(Debug, Clone)]
pub struct ResourcePolicyRecord {
    /// The policy document exactly as it was attached, which is what a report of
    /// it answers.
    pub document: String,
    /// The instant the document was attached.
    pub attached_at: SystemTime,
}

impl ComAmazonawsMarketplacecatalogAwsmpseymourState {
    /// Attach `document` to the resource `policy_key` names, making room for it
    /// first.
    ///
    /// Attaching replaces whatever policy that resource carried — the operation
    /// sets THE policy of a resource, of which there is one — so replacing one
    /// makes no room necessary.
    pub fn store_resource_policy(
        &mut self,
        policy_key: String,
        document: String,
        attached_at: SystemTime,
    ) {
        while !self.resource_policies.contains_key(&policy_key)
            && self.resource_policies.len() >= RESOURCE_POLICY_QUOTA
        {
            let Some(oldest) = self
                .resource_policies
                .iter()
                .min_by(|(left_key, left), (right_key, right)| {
                    left.attached_at
                        .cmp(&right.attached_at)
                        .then_with(|| left_key.cmp(right_key))
                })
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            self.resource_policies.remove(&oldest);
        }
        self.resource_policies.insert(
            policy_key,
            ResourcePolicyRecord {
                document,
                attached_at,
            },
        );
    }

    /// The policy document the resource `policy_key` names carries, or `None`
    /// when nothing is attached to it.
    pub fn resource_policy_document(&self, policy_key: &str) -> Option<String> {
        self.resource_policies
            .get(policy_key)
            .map(|held| held.document.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A policy key of the form [`CatalogResource::policy_key`] builds, for the
    /// `index`-th resource of a test.
    fn policy_key(index: usize) -> String {
        format!("AmiProduct/prod-{index:012}")
    }

    /// The store holds at most [`RESOURCE_POLICY_QUOTA`] attachments however
    /// many resources are attached to, and what it drops at the bound is the
    /// OLDEST attachment: every newer one is still reported.
    #[test]
    fn the_policy_store_is_bounded_and_drops_the_oldest_attachment() {
        let mut state = ComAmazonawsMarketplacecatalogAwsmpseymourState::default();
        let epoch = SystemTime::UNIX_EPOCH;

        // One past the bound, each attached a second after the one before, so
        // the oldest is unambiguous.
        for index in 0..=RESOURCE_POLICY_QUOTA {
            state.store_resource_policy(
                policy_key(index),
                format!("{{\"Statement\":[{index}]}}"),
                epoch + Duration::from_secs(index as u64),
            );
        }

        assert_eq!(
            state.resource_policies.len(),
            RESOURCE_POLICY_QUOTA,
            "the store must hold at most the quota, got {} attachments",
            state.resource_policies.len()
        );
        assert_eq!(
            state.resource_policy_document(&policy_key(0)),
            None,
            "the oldest attachment must be the one dropped, got {:?}",
            state.resource_policy_document(&policy_key(0))
        );
        for index in 1..=RESOURCE_POLICY_QUOTA {
            assert_eq!(
                state.resource_policy_document(&policy_key(index)),
                Some(format!("{{\"Statement\":[{index}]}}")),
                "the attachment {index} must still be reported, got {:?}",
                state.resource_policy_document(&policy_key(index))
            );
        }
    }

    /// Replacing the policy of a resource the store already holds one for
    /// crowds nothing out: the store does not grow, and the document reported
    /// is the one attached last.
    #[test]
    fn replacing_a_policy_crowds_nothing_out() {
        let mut state = ComAmazonawsMarketplacecatalogAwsmpseymourState::default();
        let epoch = SystemTime::UNIX_EPOCH;

        for index in 0..RESOURCE_POLICY_QUOTA {
            state.store_resource_policy(
                policy_key(index),
                "{\"Statement\":[0]}".to_string(),
                epoch + Duration::from_secs(index as u64),
            );
        }
        state.store_resource_policy(
            policy_key(0),
            "{\"Statement\":[1]}".to_string(),
            epoch + Duration::from_secs(RESOURCE_POLICY_QUOTA as u64),
        );

        assert_eq!(
            state.resource_policies.len(),
            RESOURCE_POLICY_QUOTA,
            "a replacement must not grow the store, got {} attachments",
            state.resource_policies.len()
        );
        assert_eq!(
            state.resource_policy_document(&policy_key(0)),
            Some("{\"Statement\":[1]}".to_string()),
            "the replacement must be the document reported, got {:?}",
            state.resource_policy_document(&policy_key(0))
        );
        assert_eq!(
            state.resource_policy_document(&policy_key(1)),
            Some("{\"Statement\":[0]}".to_string()),
            "a replacement must crowd no other attachment out, got {:?}",
            state.resource_policy_document(&policy_key(1))
        );
    }
}
