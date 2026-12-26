// SPDX-License-Identifier: CC0-1.0

//! WHO may decide a subscription request: the authorization both decision operations take
//! before they write anything.
//!
//! A subscription request is an ASK made by one side and decided by the OTHER: the access is
//! asked for by the principal the request names and granted or refused by the project that
//! PUBLISHED the listing it is against. The model says as much about the record it keeps —
//! the decision carries a `reviewerId` distinct from the request's `createdBy`
//! (smithy_query operation="AcceptSubscriptionRequest,RejectSubscriptionRequest") — and
//! RECORDED behaviour is that a caller on the asking side is refused the decision outright,
//! with the 403 `AccessDeniedException` both operations model, however permissive the IAM
//! policy in front of the service is.
//!
//! So a decision is admitted only from a member of the project that published every
//! subscribed listing ([`super::Project::admits_reviewer`]) — the project whose own data the
//! access is over — and refused from everybody else, the asker included, before the request's
//! status is touched. Asked in ONE place so `AcceptSubscriptionRequest` and
//! `RejectSubscriptionRequest` cannot decide the question differently.

use super::{
    listing_revision_publisher, requester, ComAmazonawsDatazoneDatazoneState, MemberKind, Project,
    Requester,
};

impl ComAmazonawsDatazoneDatazoneState {
    /// Whether the principal `principal_arn` is refused a DECISION on the subscription
    /// request `request_identifier` of the domain `domain_identifier`.
    ///
    /// The caller must be on the PUBLISHING side of what the request asks for: a member of
    /// the project that published each subscribed listing. A caller that is not — the
    /// principal that made the ask, and any third party — is refused, and nothing about the
    /// request is written.
    ///
    /// A domain this store does not hold, and a request the domain does not hold, are
    /// refused NOTHING here: that is the addressed resource's own miss, which the operation
    /// reports itself.
    #[must_use]
    pub fn subscription_decision_denied(
        &self,
        domain_identifier: &str,
        request_identifier: &str,
        principal_arn: &str,
    ) -> bool {
        let Some(domain) = self.domains.get(domain_identifier) else {
            return false;
        };
        let Some(request) = domain.subscription_requests.get(request_identifier) else {
            return false;
        };
        let asking = requester(domain, principal_arn);
        // `subscribedListings` is 1..1, so this walk decides one listing in practice; it is
        // written over the stored list so a request recording more than one is admitted only
        // by a caller publishing them all.
        !request.listings.iter().all(|reference| {
            listing_revision_publisher(domain, reference)
                .and_then(|project_id| domain.projects.get(project_id))
                .is_some_and(|project| project.admits_reviewer(&asking))
        })
    }
}

impl Project {
    /// Whether `requester` may REVIEW what this project publishes.
    ///
    /// A decision over a project's own data belongs to that project: its owner may take one
    /// ([`Project::is_owned_by`]) and so may any other DataZone user the project holds a
    /// membership for, which is what a membership in a project grants a user over the
    /// project's catalog. A user the project holds no membership for holds nothing in it and
    /// takes no decision for it.
    ///
    /// A membership names its user by whatever `UserIdentifier` the request carried, so
    /// every spelling of the requester is compared against it ([`Requester::names`]) and one
    /// member is recognised however it was added. A GROUP membership names no DataZone user,
    /// so it is not a spelling of this requester.
    #[must_use]
    pub fn admits_reviewer(&self, requester: &Requester) -> bool {
        self.is_owned_by(requester)
            || self.memberships.values().any(|membership| {
                membership.kind == MemberKind::User && requester.names(&membership.identifier)
            })
    }
}
