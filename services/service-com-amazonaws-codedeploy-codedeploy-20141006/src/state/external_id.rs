// SPDX-License-Identifier: CC0-1.0

//! The EXTERNAL RESOURCE a record of this store is linked to, and the removal of
//! every record one external id names.
//!
//! An external id is "the unique ID of an external resource (for example, a
//! CloudFormation stack ID) that is linked to one or more CodeDeploy resources"
//! (`smithy_query(query="doc",shape="DeleteResourcesByExternalIdInput",member="externalId")`).
//! The link is made by CloudFormation when it configures a blue/green deployment
//! on a caller's behalf, so no operation of this service's API mints one — and the
//! model exposes the member on ONE record, `DeploymentInfo$externalId` ("The unique
//! ID for an external resource (for example, a CloudFormation stack ID) that is
//! linked to this deployment",
//! `smithy_query(query="doc",shape="DeploymentInfo",member="externalId")`), which is
//! why a deployment is the record this store carries the link on
//! ([`super::Deployment::external_id`]) and `ApplicationInfo` and
//! `DeploymentGroupInfo` carry none.
//!
//! Two rules live here, so the operation that deletes by external id and the
//! operation that lists by it read the member the same way:
//!
//! * [`stated`] — whether a request NAMED an external resource at all. The member
//!   is optional and modelled as a bare string
//!   (`smithy_query(query="shape",shape="ExternalId")`: no length, no pattern), so a
//!   request that leaves it out, or sends nothing but space, names no external
//!   resource and no record can be linked to it — which is what
//!   [`EXTERNAL_ID_REQUIRED`] is the refusal of.
//! * [`super::ComAmazonawsCodedeployCodedeploy20141006State::delete_resources_linked_to`]
//!   — removing every record the id names, and only those.

use super::ComAmazonawsCodedeployCodedeploy20141006State;

/// The sentence the refusal of a call that names no external resource carries,
/// as the recorded service words it: the error states what the call is MISSING and
/// nothing about the request, so every such refusal answers this one text.
pub const EXTERNAL_ID_REQUIRED: &str = "External Id is required.";

/// The sentence the refusal of a call whose external-id FILTER names no external
/// resource carries.
///
/// The operation that deletes by external id is ABOUT the resource the id names,
/// so a call naming none is missing its subject ([`EXTERNAL_ID_REQUIRED`]); an
/// operation that merely FILTERS by it was asked for a filter it cannot build, and
/// says so — fixed text either way, naming neither the member's value nor anything
/// else of the request.
pub const EXTERNAL_ID_FILTER_EMPTY: &str = "External Id can not be empty.";

/// `external_id` when the request NAMED an external resource, `None` when it named
/// none.
///
/// A member the request omitted and one it sent blank are the same thing to this
/// service — no external resource was named — which is the reading every other
/// identifying member of this API gets: the refusal table this service answers a
/// boundary violation from maps an absent name and an empty one to one refusal.
/// The value is answered back
/// UNTRIMMED: an external id is an opaque identifier, so what a record is matched
/// against is the bytes the caller sent.
#[must_use]
pub fn stated(external_id: Option<&str>) -> Option<&str> {
    external_id.filter(|id| !id.trim().is_empty())
}

/// The refusal an external-id FILTER earns, or `None` when the request either
/// names an external resource or filters on none at all.
///
/// A member the request left out asks for no filtering, which is no fault; one it
/// SENT while naming no external resource ([`stated`]) asks for a filter on
/// nothing, which is [`EXTERNAL_ID_FILTER_EMPTY`] rather than an unfiltered
/// listing — a caller must not be answered records it believes were filtered.
#[must_use]
pub fn empty_filter_refusal(external_id: Option<&str>) -> Option<&'static str> {
    match external_id {
        Some(sent) if stated(Some(sent)).is_none() => Some(EXTERNAL_ID_FILTER_EMPTY),
        _ => None,
    }
}

impl ComAmazonawsCodedeployCodedeploy20141006State {
    /// Remove every record this store holds that is linked to `external_id`,
    /// answering the ids of the deployments removed, oldest first.
    ///
    /// A deployment is linked to an external resource when its stored
    /// `external_id` IS that id, so the match is exact and a record linked to
    /// another id — or to none at all — is left exactly where it was. The removal
    /// is complete: the record leaves the deployment index with the map, so no
    /// listing, no deployment group's derived last-deployment members and no
    /// clock pass can report a deployment that is gone.
    ///
    /// Applications and deployment groups are not touched, because no record of
    /// either carries an external id (see this module's documentation): a link
    /// nothing holds names nothing to delete.
    pub fn delete_resources_linked_to(&mut self, external_id: &str) -> Vec<String> {
        let deployments = &self.deployments;
        let linked: Vec<String> = self
            .deployment_order
            .iter()
            .filter(|id| {
                deployments
                    .get(*id)
                    .is_some_and(|deployment| deployment.external_id.as_deref() == Some(external_id))
            })
            .cloned()
            .collect();
        for id in &linked {
            self.deployments.remove(id);
        }
        self.forget_deployments(&linked);
        linked
    }

    /// Drop `ids` from every index this store keeps over its deployments, so none
    /// of them names a record the store no longer holds.
    ///
    /// Shared with [`super::application_deletion`], the other place deployment
    /// records leave this store: there is ONE reading of which indexes a removed
    /// deployment has to leave, so no removal can forget one of them.
    pub(crate) fn forget_deployments(&mut self, ids: &[String]) {
        let dropped = |id: &String| ids.contains(id);
        self.deployment_order.retain(|id| !dropped(id));
        self.pending_deployments.retain(|id| !dropped(id));
        self.notifying_deployments.retain(|id| !dropped(id));
    }
}

#[cfg(test)]
mod tests {
    //! Which values NAME an external resource. What removing the records one names
    //! does is asserted end to end, through the operations a client calls, in
    //! `tests/all/delete_resources_by_external_id.rs`.

    use super::*;

    #[test]
    fn only_a_value_with_content_names_an_external_resource() {
        // Rows differ along the FORM of the value — `ExternalId` is a bare string,
        // so a CloudFormation stack ARN, a bare id, one of punctuation and a long
        // one are all acceptable — and along every way a request can name nothing:
        // the member absent, empty, or nothing but space (a tab, a newline and
        // blanks included).
        let cases: &[(&str, Option<&str>, Option<&str>)] = &[
            (
                "a CloudFormation stack ARN",
                Some("arn:aws:cloudformation:us-west-2:123456789012:stack/blue-green/0123abcd"),
                Some("arn:aws:cloudformation:us-west-2:123456789012:stack/blue-green/0123abcd"),
            ),
            ("a bare stack id", Some("stack/blue-green"), Some("stack/blue-green")),
            ("one character", Some("x"), Some("x")),
            ("punctuation", Some("+=,.@_-:/"), Some("+=,.@_-:/")),
            (
                "an id surrounded by space, kept as it was sent",
                Some(" padded-id "),
                Some(" padded-id "),
            ),
            ("the member absent", None, None),
            ("the member empty", Some(""), None),
            ("the member all blanks", Some("   "), None),
            ("the member a tab and a newline", Some("\t\n"), None),
        ];

        for (case, sent, expected) in cases {
            let answered = stated(*sent);
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?} from {sent:?}, got {answered:?}"
            );
        }
    }

    #[test]
    fn a_filter_naming_no_external_resource_is_refused_rather_than_ignored() {
        // Rows differ along WHAT the filter member carries: an id with content
        // (every form [`stated`] accepts), the member absent, and every way a
        // present member can name nothing.
        let cases: &[(&str, Option<&str>, Option<&str>)] = &[
            ("the member absent, so nothing is filtered", None, None),
            (
                "a CloudFormation stack ARN",
                Some("arn:aws:cloudformation:us-west-2:123456789012:stack/blue-green/0123abcd"),
                None,
            ),
            ("a bare stack id", Some("stack/blue-green"), None),
            ("one character", Some("x"), None),
            (
                "an id surrounded by space",
                Some(" padded-id "),
                None,
            ),
            ("the member empty", Some(""), Some(EXTERNAL_ID_FILTER_EMPTY)),
            (
                "the member all blanks",
                Some("   "),
                Some(EXTERNAL_ID_FILTER_EMPTY),
            ),
            (
                "the member a tab and a newline",
                Some("\t\n"),
                Some(EXTERNAL_ID_FILTER_EMPTY),
            ),
        ];

        for (case, sent, expected) in cases {
            let answered = empty_filter_refusal(*sent);
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?} from {sent:?}, got {answered:?}"
            );
        }
    }

    #[test]
    fn a_long_id_names_an_external_resource() {
        // No modelled length bounds the member
        // (`smithy_query(query="shape",shape="ExternalId")`), so a long id is as
        // acceptable as a short one.
        let long = "s".repeat(1_024);
        let answered = stated(Some(long.as_str()));
        assert_eq!(
            answered,
            Some(long.as_str()),
            "case a 1024-character id: expected it to name an external resource, got {answered:?}"
        );
    }
}
