// SPDX-License-Identifier: CC0-1.0

//! The Amazon Web Services resources associated with an instance: the record
//! `CreateIntegrationAssociation` writes onto an instance, the modelled summary a reader
//! projects it to, and the rules a request to associate a resource is held to.
//!
//! One concern, so one file: an integration association is a resource of its own that
//! hangs off an instance, and the projection, the ARN it carries and the per-type
//! requirements of its request are needed by every operation of that resource — the
//! create, the list and the delete — so they are written once here rather than in one
//! operation's file.
//!
//! What this module does NOT decide is whether the resource an association POINTS AT
//! exists, or what associating it takes in the service that owns it: that is the
//! integration TARGET, and it lives in [`super::integration_target`] beside the hop into
//! that service.

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::IntegrationAssociationSummary;

use super::{tags_out, to_date_time, InstanceRecord};

/// How many integration associations one instance holds before `CreateIntegrationAssociation`
/// refuses another. The emulator's own bound on its store, for the reason
/// [`super::INSTANCE_QUOTA`] gives: a record is kept for the life of the process unless a
/// caller deletes it, so an unbounded create would let any caller that reaches this
/// operation grow the map until the host ran out of memory.
pub const INTEGRATION_ASSOCIATIONS_PER_INSTANCE_QUOTA: usize = 1_000;

/// The page size `ListIntegrationAssociations` uses when the caller sends no `MaxResults`:
/// its page-size member documents no default
/// (`smithy_query(query="doc",shape="ListIntegrationAssociationsRequest",member="MaxResults")`
/// -> "The maximum number of results to return per page."), so the modelled maximum of the
/// shape it targets stands in (`MaxResult100` -> range 1..100), for the reason
/// [`super::LIST_INSTANCES_DEFAULT_PAGE_SIZE`] gives: an unpaginated caller sees as much as
/// one page can legally hold.
pub const LIST_INTEGRATION_ASSOCIATIONS_DEFAULT_PAGE_SIZE: usize = 100;

/// The `IntegrationType` whose request carries the external application's own members, from
/// `com.amazonaws.connect#IntegrationType`
/// (`smithy_query(query="shape",shape="IntegrationType")`).
pub const EVENT_INTEGRATION_TYPE: &str = "EVENT";

/// The member names this operation publishes for the integration's own members, spelled as
/// the model spells them
/// (`smithy_query(query="operation",operation="CreateIntegrationAssociation")`), for a
/// refusal that names the member it is about.
///
/// Only a VALUE outside a member's own catalog earns such a refusal. The three members of an
/// external application are each OPTIONAL in the model, and their documentation ("only
/// required for the EVENT integration type") says where a member APPLIES rather than stating
/// a constraint — an `EVENT` association that identifies its source by `SourceType` alone,
/// or names an event integration that is no external application at all, carries none of the
/// other two — so none of them is required of a request under any integration type, and each
/// that did arrive is stored as it arrived ([`IntegrationAssociationRecord`]).
pub const INTEGRATION_TYPE_PARAMETER: &str = "IntegrationType";
/// See [`INTEGRATION_TYPE_PARAMETER`].
pub const SOURCE_TYPE_PARAMETER: &str = "SourceType";
/// See [`INTEGRATION_TYPE_PARAMETER`].
pub const SOURCE_APPLICATION_NAME_PARAMETER: &str = "SourceApplicationName";
/// See [`INTEGRATION_TYPE_PARAMETER`].
pub const SOURCE_APPLICATION_URL_PARAMETER: &str = "SourceApplicationUrl";

/// The resource-type segment the ARN of an integration association carries, as Amazon
/// Connect writes it: the instance's own ARN, then this segment and the association's id.
const INTEGRATION_ASSOCIATION_SEGMENT: &str = "integration-association";

/// `<instance ARN>/integration-association/<id>`: the ARN an association carries, derived
/// from the instance it hangs off and its own identifier, the way every other resource
/// inside an instance derives its own.
pub fn integration_association_arn(instance_arn: &str, association_id: &str) -> String {
    format!("{instance_arn}/{INTEGRATION_ASSOCIATION_SEGMENT}/{association_id}")
}

/// One stored integration association: exactly what the create described, plus the
/// identifier and ARN this service minted for it and when and where it was last written.
#[derive(Debug, Clone)]
pub struct IntegrationAssociationRecord {
    /// The `IntegrationAssociationId` this service minted, which the record is keyed by.
    pub id: String,
    /// The association's own ARN ([`integration_association_arn`]).
    pub arn: String,
    /// The instance the association hangs off, as the summary reports it.
    pub instance_id: String,
    /// A member of the modelled `IntegrationType` catalog.
    pub integration_type: String,
    /// The ARN of the resource that was associated.
    pub integration_arn: String,
    /// The external application's name, for the type that carries one.
    pub source_application_name: Option<String>,
    /// The external application's URL, for the type that carries one.
    pub source_application_url: Option<String>,
    /// The data source's type, for the type that carries one.
    pub source_type: Option<String>,
    /// The identifier Amazon AppIntegrations minted for the association of the EVENT
    /// integration this association points at, when it is one that service holds
    /// ([`super::associate_event_integration`]) — the handle the delete takes that
    /// association, and the EventBridge rule it runs on, back out with. `None` for an
    /// association whose target is of any other kind, and for an event integration this
    /// emulator's AppIntegrations holds no record of.
    pub event_integration_association_id: Option<String>,
    /// The identifier Amazon AppIntegrations minted for the association of the APPLICATION
    /// this association points at ([`super::associate_application`]) — the handle the delete
    /// takes that association back out with. `None` for an association whose target is of any
    /// other kind; an association whose target IS an application and that service holds none
    /// of is never stored at all, because the ARN is resolved there before anything is minted
    /// here.
    pub application_association_id: Option<String>,
    /// The tags the create stored on the association, which the tagging plane reads and
    /// writes through the association's ARN (`super::tagging`).
    pub tags: BTreeMap<String, String>,
    /// When the record was last written.
    pub last_modified_time: SystemTime,
    /// The Region the call that last wrote it was signed for.
    pub last_modified_region: String,
}

impl IntegrationAssociationRecord {
    /// The modelled `IntegrationAssociationSummary` shape `ListIntegrationAssociations`
    /// reports, projected from the stored record.
    pub fn to_summary(&self) -> IntegrationAssociationSummary {
        IntegrationAssociationSummary {
            integration_association_id: Some(self.id.clone()),
            integration_association_arn: Some(self.arn.clone()),
            instance_id: Some(self.instance_id.clone()),
            integration_type: Some(self.integration_type.clone()),
            integration_arn: Some(self.integration_arn.clone()),
            source_application_url: self.source_application_url.clone(),
            source_application_name: self.source_application_name.clone(),
            source_type: self.source_type.clone(),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
        }
    }

    /// The tags this association carries, in the form a reader reports them
    /// ([`tags_out`]).
    pub fn reported_tags(&self) -> Option<::std::collections::HashMap<String, String>> {
        tags_out(&self.tags)
    }
}

/// The filters a listing of integration associations narrows an instance's records by, as the
/// request carried them.
///
/// Both members are optional and each is applied independently, so a request that carries
/// neither pages over every association of the instance. Each is compared for equality with
/// the stored member of the same name, which is what makes a filter a narrowing of the set
/// the instance holds rather than a lookup of its own.
#[derive(Debug, Default, Clone, Copy)]
pub struct IntegrationAssociationFilters<'a> {
    /// `IntegrationArn`: keep only the associations of that resource.
    pub integration_arn: Option<&'a str>,
    /// `IntegrationType`: keep only the associations made under that type.
    pub integration_type: Option<&'a str>,
}

impl InstanceRecord {
    /// This instance's integration associations that `filters` keeps, each projected to the
    /// modelled summary and paired with its association id as the pagination key, in
    /// ascending id order.
    ///
    /// A pure read of the store: the page a listing reports is cut out of this by
    /// [`super::paginate`], and nothing here changes what a later caller sees.
    #[must_use]
    pub fn integration_association_entries(
        &self,
        filters: IntegrationAssociationFilters<'_>,
    ) -> Vec<(String, IntegrationAssociationSummary)> {
        self.integration_associations
            .iter()
            .filter(|(_, association)| {
                filters
                    .integration_arn
                    .is_none_or(|wanted| association.integration_arn == wanted)
                    && filters
                        .integration_type
                        .is_none_or(|wanted| association.integration_type == wanted)
            })
            .map(|(id, association)| (id.clone(), association.to_summary()))
            .collect()
    }

    /// This instance's association of the resource `integration_arn` under
    /// `integration_type`, if it has one.
    ///
    /// One resource is associated to an instance once per integration type, which is what
    /// makes a second create of the same pair a duplicate rather than a second
    /// association.
    pub fn integration_association_of(
        &self,
        integration_type: &str,
        integration_arn: &str,
    ) -> Option<&IntegrationAssociationRecord> {
        self.integration_associations.values().find(|association| {
            association.integration_type == integration_type
                && association.integration_arn == integration_arn
        })
    }

    /// This instance's integration association carrying the ARN `association_arn`, if it
    /// has one — the lookup the tagging plane resolves an association's ARN through.
    pub fn integration_association_by_arn(
        &self,
        association_arn: &str,
    ) -> Option<&IntegrationAssociationRecord> {
        self.integration_associations
            .values()
            .find(|association| association.arn == association_arn)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARN of an association is its instance's ARN plus the association segment and
    /// the association's own identifier, whatever Region or instance the ARN names.
    #[test]
    fn an_association_arn_hangs_off_its_instances_arn() {
        for (region, instance, id) in [
            ("us-east-1", "11111111-2222-3333-4444-555555555555", "a1"),
            ("eu-west-2", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee", "b2"),
        ] {
            let instance_arn = super::super::instance_arn(region, instance);
            let expected = format!("{instance_arn}/integration-association/{id}");
            let actual = integration_association_arn(&instance_arn, id);
            assert_eq!(
                actual, expected,
                "case {region}/{instance}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One request's integration type and the three members of an external application it
    /// carries, each either sent or left out.
    #[derive(Debug, Clone, Copy)]
    struct Row {
        case: &'static str,
        integration_type: &'static str,
        url: Option<&'static str>,
        name: Option<&'static str>,
        source_type: Option<&'static str>,
    }

    /// RULE: the three members of an external application are OPTIONAL for every integration
    /// type, the `EVENT` type included, so an association stores and reports exactly the
    /// subset of them its request carried — a member nothing sent is reported as absent
    /// rather than as a value this service made up for it.
    ///
    /// The rows span the subsets the rule generalises over: all three, each one alone, and
    /// none of them, under `EVENT` and under another type.
    #[test]
    fn an_association_reports_the_external_application_members_its_request_carried() {
        const URL: Option<&str> = Some("https://example.com/app");
        const NAME: Option<&str> = Some("app");
        const SOURCE: Option<&str> = Some("SALESFORCE");
        let rows = [
            Row {
                case: "EVENT, all three",
                integration_type: EVENT_INTEGRATION_TYPE,
                url: URL,
                name: NAME,
                source_type: SOURCE,
            },
            Row {
                case: "EVENT, the source type alone",
                integration_type: EVENT_INTEGRATION_TYPE,
                url: None,
                name: None,
                source_type: Some("CASES"),
            },
            Row {
                case: "EVENT, the external application's name alone",
                integration_type: EVENT_INTEGRATION_TYPE,
                url: None,
                name: NAME,
                source_type: None,
            },
            Row {
                case: "EVENT, the external application's URL alone",
                integration_type: EVENT_INTEGRATION_TYPE,
                url: URL,
                name: None,
                source_type: None,
            },
            Row {
                case: "EVENT, none of them",
                integration_type: EVENT_INTEGRATION_TYPE,
                url: None,
                name: None,
                source_type: None,
            },
            Row {
                case: "VOICE_ID, none of them",
                integration_type: "VOICE_ID",
                url: None,
                name: None,
                source_type: None,
            },
            Row {
                case: "CASES_DOMAIN, all three",
                integration_type: "CASES_DOMAIN",
                url: URL,
                name: NAME,
                source_type: SOURCE,
            },
        ];
        for row in rows {
            let record = IntegrationAssociationRecord {
                id: "11111111-2222-3333-4444-555555555555".to_string(),
                arn: "arn:aws:connect:us-east-1:000000000000:instance/i/integration-association/a"
                    .to_string(),
                instance_id: "i".to_string(),
                integration_type: row.integration_type.to_string(),
                integration_arn: "arn:aws:app-integrations:us-east-1:000000000000:\
                                  event-integration/orders"
                    .to_string(),
                source_application_name: row.name.map(ToString::to_string),
                source_application_url: row.url.map(ToString::to_string),
                source_type: row.source_type.map(ToString::to_string),
                event_integration_association_id: None,
                application_association_id: None,
                tags: BTreeMap::new(),
                last_modified_time: SystemTime::UNIX_EPOCH,
                last_modified_region: "us-east-1".to_string(),
            };
            let summary = record.to_summary();
            assert_eq!(
                (
                    summary.source_application_url.as_deref(),
                    summary.source_application_name.as_deref(),
                    summary.source_type.as_deref(),
                ),
                (row.url, row.name, row.source_type),
                "case {:?}: expected the members the request carried, got {summary:?}",
                row.case
            );
        }
    }
}


