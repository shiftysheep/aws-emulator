// SPDX-License-Identifier: CC0-1.0

//! The VIEWS of an instance: the record `CreateView` writes, the content each qualifier of a
//! view resolves to, and the projection a reader of one reports.
//!
//! One concern, so one file. A view is "a view resource object. Contains metadata and content
//! necessary to render a view" (`smithy_query(query="shape",shape="View")`), created inside an
//! instance with "a unique name for each connect instance" and a status of `SAVED` or
//! `PUBLISHED`: "It associates either the $SAVED qualifier or both of the $SAVED and $LATEST
//! qualifiers with the provided view content based on the status" (`CreateView`). So a view
//! holds TWO things rather than one content — the working copy every create and update writes
//! ([`ViewRecord::saved`]) and the published versions ([`ViewRecord::versions`]), of which the
//! last is what `$LATEST` names — and a qualifier on an identifier picks between them
//! ([`view_label_target`]).
//!
//! The record hangs off [`super::InstanceRecord::views`], beside the instance's other
//! resources, so deleting the instance drops its views with it.
//!
//! What a view is FOR lives elsewhere: a Show view flow block shows a published view to the
//! customer of a chat, which is the flow runtime's ([`super::contact_flow_execution`]), and the
//! view token that block mints is read by the Connect Participant Service's `DescribeView`.

use std::collections::BTreeMap;
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use super::{tags_out, to_date_time, InstanceRecord};
use crate::ops::types::{View, ViewContent};

/// `ViewStatus$PUBLISHED`: "The PUBLISHED status will initiate validation on the content."
pub const VIEW_STATUS_PUBLISHED: &str = "PUBLISHED";

/// `ViewStatus$SAVED`: the content is stored without a published version of it.
pub const VIEW_STATUS_SAVED: &str = "SAVED";

/// `ViewType$CUSTOMER_MANAGED`: the type of every view a customer creates. The other member
/// of that enum, `AWS_MANAGED`, is a view AWS ships with an instance, which no create mints.
pub const VIEW_TYPE_CUSTOMER_MANAGED: &str = "CUSTOMER_MANAGED";

/// The qualifier naming a view's working copy — the content every create and update writes,
/// which `CreateView` associates whatever the status is.
pub const VIEW_SAVED_QUALIFIER: &str = "$SAVED";

/// The qualifier naming a view's newest PUBLISHED version, which `CreateView` associates for a
/// view created `PUBLISHED`.
pub const VIEW_LATEST_QUALIFIER: &str = "$LATEST";

/// How many views one instance holds before `CreateView` refuses with the modelled
/// `ServiceQuotaExceededException`. The emulator's own bound on the store, for the reason
/// [`super::INSTANCE_QUOTA`] gives; released by deleting the instance.
pub const VIEWS_PER_INSTANCE_QUOTA: usize = 1_000;

/// How many numbered versions one view holds before `CreateViewVersion` refuses with the same
/// modelled error. The emulator's own bound, for the same reason: a version is immutable and
/// kept for the life of its view, so a caller that repeatedly changes the published content and
/// publishes it would otherwise grow one view's store without end. Released by deleting the
/// view, with the instance it belongs to.
pub const VERSIONS_PER_VIEW_QUOTA: usize = 100;

/// Which content of a view an identifier names.
///
/// "The view identifier can contain an optional qualifier, for example, :$SAVED, which is
/// either an actual version number or an Connect Customer managed qualifier $SAVED | $LATEST"
/// (`DescribeView`): the two aliases a write moves, and one of the immutable numbered versions
/// a publish snapshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewContentView {
    /// `$SAVED`: the working copy, which every write of the content moves.
    Saved,
    /// `$LATEST`: the published content, which only a write stating `PUBLISHED` moves.
    Latest,
    /// One numbered version, as `CreateViewVersion` snapshotted it. Versions count from 1.
    Version(i32),
}

/// One CONTENT of a view: "all content necessary to render a view except for runtime input
/// data" (`CreateViewRequest$Content`).
///
/// `Template` and `Actions` are the two members a caller submits (`ViewInputContent`), and they
/// are stored exactly as submitted. `InputSchema` is not one of them: the modelled input
/// content carries no such member, so a stored content holds the schema only where something
/// that derives one wrote it, and a view created from a template alone reports none rather than
/// a schema nothing derived.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewContentRecord {
    /// `ViewContent$InputSchema`.
    pub input_schema: Option<String>,
    /// `ViewContent$Template`.
    pub template: Option<String>,
    /// `ViewContent$Actions`, in the order the content declares them.
    pub actions: Vec<String>,
}

impl ViewContentRecord {
    /// The content a `CreateView`/`UpdateViewContent` request carried
    /// (`ViewInputContent`), stored as submitted.
    #[must_use]
    pub fn submitted(template: Option<String>, actions: Option<Vec<String>>) -> Self {
        Self {
            input_schema: None,
            template,
            actions: actions.unwrap_or_default(),
        }
    }

    /// The modelled `ViewContent` shape a reader of a view reports.
    ///
    /// An empty action list is reported as the empty list it is: a view has actions or it has
    /// none, and omitting the member would say the content carries no action member at all.
    #[must_use]
    pub fn to_content(&self) -> ViewContent {
        ViewContent {
            input_schema: self.input_schema.clone(),
            template: self.template.clone(),
            actions: Some(self.actions.clone()),
        }
    }

    /// The checksum Connect reports for this content: the SHA-256 of the content's own
    /// members, lowercase hex — 64 characters, the form `ViewContentSha256` (`@length` 1..64)
    /// takes. Derived from the stored content, so the same content always checksums the same
    /// and a changed content always changes the checksum.
    #[must_use]
    pub fn sha256(&self) -> String {
        let mut digest = Sha256::new();
        digest.update(self.input_schema.as_deref().unwrap_or_default().as_bytes());
        digest.update([0]);
        digest.update(self.template.as_deref().unwrap_or_default().as_bytes());
        for action in &self.actions {
            digest.update([0]);
            digest.update(action.as_bytes());
        }
        hex::encode(digest.finalize())
    }
}

/// One PUBLISHED version of a view: the content that was published and the description the
/// publish carried. "Versions are immutable and monotonically increasing"
/// (`CreateViewVersion`), so a version is appended and never rewritten.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ViewVersionRecord {
    /// The content this version publishes.
    pub content: ViewContentRecord,
    /// `View$VersionDescription`: "The description for the version being published"
    /// (`CreateViewVersionRequest$VersionDescription`), absent for a version published
    /// without one.
    pub description: Option<String>,
}

/// One VIEW of an instance.
#[derive(Debug, Clone)]
pub struct ViewRecord {
    /// `View$Id`.
    pub id: String,
    /// `View$Arn`.
    pub arn: String,
    /// `View$Name`, unique within the instance.
    pub name: String,
    /// `View$Description`.
    pub description: Option<String>,
    /// `View$Status`, as the write that last set it stated it.
    pub status: String,
    /// `View$Type`: [`VIEW_TYPE_CUSTOMER_MANAGED`] for every view a create mints.
    pub view_type: String,
    /// `View$Tags`.
    pub tags: BTreeMap<String, String>,
    /// `View$CreatedTime`.
    pub created_time: SystemTime,
    /// `View$LastModifiedTime`.
    pub last_modified_time: SystemTime,
    /// The `ClientToken` the create that minted this view carried, so a repeat of that request
    /// answers the view it created rather than minting a second one: "The view is idempotent if
    /// ClientToken is provided" (`CreateView`).
    pub client_token: Option<String>,
    /// The working copy, which `$SAVED` names: "the $SAVED alias' content will always be
    /// updated" (`UpdateViewContent`), so every write of a view's content writes this one.
    pub saved: ViewContentRecord,
    /// The published content, which `$LATEST` names: associated by a create or an update that
    /// states `PUBLISHED` ("the $LATEST alias' content will only be updated if Status is
    /// PUBLISHED"), and `None` for a view nothing has published.
    pub latest: Option<ViewContentRecord>,
    /// The numbered versions, oldest first: version N is element N-1. "Versions are immutable
    /// and monotonically increasing" (`CreateViewVersion`), and each one is the published
    /// content as it stood when that publish snapshotted it, so this grows only where a version
    /// is published and never changes an element already in it. Bounded by
    /// [`VERSIONS_PER_VIEW_QUOTA`]: a publish that would take one view past it is refused
    /// rather than appended ([`ViewRecord::has_version_room`]).
    pub versions: Vec<ViewVersionRecord>,
}

impl ViewRecord {
    /// The view a create mints: `id` inside the instance `instance_arn`, named `name`, holding
    /// `content` as its working copy and associating it with `$LATEST` as well when `status` is
    /// [`VIEW_STATUS_PUBLISHED`].
    #[must_use]
    pub fn created(
        instance_arn: &str,
        id: &str,
        name: String,
        status: &str,
        content: ViewContentRecord,
        now: SystemTime,
    ) -> Self {
        Self {
            id: id.to_string(),
            arn: view_arn(instance_arn, id),
            name,
            description: None,
            status: status.to_string(),
            view_type: VIEW_TYPE_CUSTOMER_MANAGED.to_string(),
            tags: BTreeMap::new(),
            created_time: now,
            last_modified_time: now,
            client_token: None,
            // "It associates either the $SAVED qualifier or both of the $SAVED and $LATEST
            // qualifiers with the provided view content based on the status."
            latest: (status == VIEW_STATUS_PUBLISHED).then(|| content.clone()),
            // A numbered version is minted by a publish of its own; a create mints none.
            versions: Vec::new(),
            saved: content,
        }
    }

    /// `View$Version`: the newest numbered version, and 0 for a view no publish has versioned.
    #[must_use]
    pub fn latest_version(&self) -> i32 {
        i32::try_from(self.versions.len()).unwrap_or(i32::MAX)
    }

    /// The content `view` names and the version number it carries, or `None` where the view
    /// holds none — `$LATEST` of a view nothing has published, or a version it never minted.
    #[must_use]
    pub fn content_for(&self, view: ViewContentView) -> Option<(&ViewContentRecord, i32)> {
        match view {
            ViewContentView::Saved => Some((&self.saved, self.latest_version())),
            ViewContentView::Latest => {
                self.latest.as_ref().map(|content| (content, self.latest_version()))
            }
            ViewContentView::Version(number) => {
                let index = usize::try_from(number.checked_sub(1)?).ok()?;
                self.versions
                    .get(index)
                    .map(|version| (&version.content, number))
            }
        }
    }

    /// Write `content` as this view's content, with `status` stating which aliases it moves,
    /// and answer the alias a reader of the write reports.
    ///
    /// "Note that the $SAVED alias' content will always be updated, but the $LATEST alias'
    /// content will only be updated if Status is PUBLISHED" (`UpdateViewContent`): a write that
    /// saves moves the working copy alone, leaving whatever is published serving the content it
    /// was published with.
    pub fn write_content(
        &mut self,
        content: ViewContentRecord,
        status: &str,
        now: SystemTime,
    ) -> ViewContentView {
        if status == VIEW_STATUS_PUBLISHED {
            self.latest = Some(content.clone());
        }
        self.saved = content;
        self.status = status.to_string();
        self.last_modified_time = now;
        if status == VIEW_STATUS_PUBLISHED {
            ViewContentView::Latest
        } else {
            ViewContentView::Saved
        }
    }

    /// Whether another numbered version may be published, or this view already holds its
    /// [`VERSIONS_PER_VIEW_QUOTA`] limit. A version is immutable and kept for the life of the
    /// view, so what a caller can grow by publishing is capped like every other store of this
    /// crate, and a publish past the cap is refused rather than appended.
    ///
    /// A publish that changes nothing is not growth: it is answered with the highest version the
    /// view already holds ([`Self::publish`]), so a view at its limit still answers a publish of
    /// the content it last published.
    #[must_use]
    pub fn has_version_room(&self) -> bool {
        self.versions.len() < VERSIONS_PER_VIEW_QUOTA
            || self
                .versions
                .last()
                .zip(self.latest.as_ref())
                .is_some_and(|(version, published)| &version.content == published)
    }

    /// Snapshot this view's published content as its next numbered version, described by
    /// `description`, and answer the version number it was published as — or `None` for a view
    /// that has published no content to version at all.
    ///
    /// "It returns the highest version if there is no change in content compared to that
    /// version" (`CreateViewVersion`): a published content identical to the newest version
    /// snapshots nothing and answers that version, so a repeated publish of an unchanged view
    /// mints no version and writes nothing.
    pub fn publish(&mut self, description: Option<String>, now: SystemTime) -> Option<i32> {
        let published = self.latest.clone()?;
        if self
            .versions
            .last()
            .is_some_and(|version| version.content == published)
        {
            return Some(self.latest_version());
        }
        self.versions.push(ViewVersionRecord {
            content: published,
            description,
        });
        self.last_modified_time = now;
        Some(self.latest_version())
    }

    /// The modelled `View` shape a reader reports for the content `view` names, or `None`
    /// where the view holds no such content.
    #[must_use]
    pub fn to_view(&self, view: ViewContentView) -> Option<View> {
        let (content, version) = self.content_for(view)?;
        Some(View {
            id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            status: Some(self.status.clone()),
            r#type: Some(self.view_type.clone()),
            description: self.description.clone(),
            version,
            // The modelled `VersionDescription` is the description the PUBLISH of a numbered
            // version carried, so it is reported for the version being read and for nothing
            // else: an alias is not a version, and no publish described one.
            version_description: match view {
                ViewContentView::Version(_) => self
                    .versions
                    .get(usize::try_from(version.saturating_sub(1)).unwrap_or_default())
                    .and_then(|published| published.description.clone()),
                ViewContentView::Saved | ViewContentView::Latest => None,
            },
            content: Some(content.to_content()),
            tags: tags_out(&self.tags),
            created_time: Some(to_date_time(self.created_time)),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            view_content_sha256: Some(content.sha256()),
        })
    }
}

/// `<instance ARN>/view/<id>`: the view ARN form Connect reports, which hangs off the
/// instance's own ARN the way every other resource of an instance does.
#[must_use]
pub fn view_arn(instance_arn: &str, view_id: &str) -> String {
    format!("{instance_arn}/view/{view_id}")
}

/// The view an identifier LABEL names and which of its contents, or `None` for a label naming
/// no content a view can hold.
///
/// A label is "the identifier of the view" — the identifier itself, the view's ARN, or either
/// with a qualifier after a `:`, which is "either an actual version number or an Connect
/// Customer managed qualifier $SAVED | $LATEST" (`DescribeView`). A label carrying no qualifier
/// names the published content: "If it is not supplied, then $LATEST is assumed for customer
/// managed views".
///
/// Read exactly as the flow plane reads a flow's own label ([`super::contact_flow_label_target`]):
/// an ARN's colons all precede its resource segment, so taking the last `/`-separated segment
/// first leaves at most the `:<qualifier>` suffix.
#[must_use]
pub fn view_label_target(label: &str) -> Option<(&str, ViewContentView)> {
    let resource = label.rsplit_once('/').map_or(label, |(_, last)| last);
    let Some((id, qualifier)) = resource.split_once(':') else {
        return Some((resource, ViewContentView::Latest));
    };
    let named = match qualifier {
        VIEW_SAVED_QUALIFIER => ViewContentView::Saved,
        VIEW_LATEST_QUALIFIER => ViewContentView::Latest,
        // A version number names that version; a version number no version can carry (0, a
        // negative one, anything that is not a number at all) names no content of any view.
        number => ViewContentView::Version(number.parse::<i32>().ok().filter(|at| *at > 0)?),
    };
    Some((id, named))
}

impl InstanceRecord {
    /// The identifier of the view of this instance named `name`, or `None` for a name this
    /// instance holds no view under. A view name "is unique for each connect instance"
    /// (`CreateView`), so the name identifies at most one.
    #[must_use]
    pub fn view_id_named(&self, name: &str) -> Option<&str> {
        self.views
            .values()
            .find(|view| view.name == name)
            .map(|view| view.id.as_str())
    }

    /// The view an identifier `label` addresses and which of its contents, or `None` when the
    /// label names no view of this instance ([`view_label_target`]).
    #[must_use]
    pub fn view_addressed(&self, label: &str) -> Option<(&ViewRecord, ViewContentView)> {
        let (id, view) = view_label_target(label)?;
        self.views.get(id).map(|record| (record, view))
    }

    /// The view this instance already created for the request `client_token` came on, or
    /// `None` when no create of this instance carried it: "The view is idempotent if
    /// ClientToken is provided" (`CreateView`), so a repeat answers the view the first call
    /// created.
    #[must_use]
    pub fn view_created_with_token(&self, client_token: &str) -> Option<&ViewRecord> {
        self.views
            .values()
            .find(|view| view.client_token.as_deref() == Some(client_token))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A content with a template and two actions, as a create submits one.
    fn content() -> ViewContentRecord {
        ViewContentRecord::submitted(
            Some(r#"{"Head":{"Title":"Hello"}}"#.to_string()),
            Some(vec!["Next".to_string(), "Back".to_string()]),
        )
    }

    #[test]
    fn a_published_create_associates_the_published_alias_and_a_saved_one_does_not() {
        // "It associates either the $SAVED qualifier or both of the $SAVED and $LATEST
        // qualifiers with the provided view content based on the status."
        let instance_arn = "arn:aws:connect:us-east-1:000000000000:instance/i-1";
        let now = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let cases: Vec<(&str, &str, bool)> = vec![
            ("a published view", VIEW_STATUS_PUBLISHED, true),
            ("a saved view", VIEW_STATUS_SAVED, false),
        ];
        for (case, status, serves_latest) in cases {
            let record = ViewRecord::created(
                instance_arn,
                "view-1",
                "greeting".to_string(),
                status,
                content(),
                now,
            );
            // A create mints no numbered version whichever status it states: a version is
            // minted by a publish of its own.
            assert_eq!(
                record.latest_version(),
                0,
                "case {case:?}: expected no numbered version, got {}",
                record.latest_version()
            );
            let saved = record.content_for(ViewContentView::Saved);
            assert_eq!(
                saved.map(|(content, _)| content.template.clone()),
                Some(content().template),
                "case {case:?}: expected the working copy to hold the submitted content, got \
                 {saved:?}"
            );
            let latest = record.to_view(ViewContentView::Latest);
            assert_eq!(
                latest.is_some(),
                serves_latest,
                "case {case:?}: expected a published content: {serves_latest}, got {latest:?}"
            );
        }
    }

    #[test]
    fn a_write_moves_the_working_copy_and_publishes_only_when_it_says_so() {
        // "the $SAVED alias' content will always be updated, but the $LATEST alias' content
        // will only be updated if Status is PUBLISHED" (`UpdateViewContent`), and a publish
        // snapshots the PUBLISHED content as the next numbered version, immutably.
        let instance_arn = "arn:aws:connect:us-east-1:000000000000:instance/i-1";
        let now = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let mut record = ViewRecord::created(
            instance_arn,
            "view-1",
            "greeting".to_string(),
            VIEW_STATUS_SAVED,
            content(),
            now,
        );
        // A view nothing has published has nothing to version.
        assert_eq!(
            record.publish(None, now),
            None,
            "case a saved view: expected no version to publish"
        );

        // A save moves the working copy and leaves the published alias where it was.
        let saved_only = ViewContentRecord::submitted(Some("{\"a\":1}".to_string()), None);
        let reported = record.write_content(saved_only.clone(), VIEW_STATUS_SAVED, now);
        assert_eq!(
            reported,
            ViewContentView::Saved,
            "case a save: expected the working copy to be the content reported"
        );
        assert!(
            record.content_for(ViewContentView::Latest).is_none(),
            "case a save: expected nothing published, got {:?}",
            record.content_for(ViewContentView::Latest)
        );

        // A publish moves both, and a version of it is the content that was published.
        let published = ViewContentRecord::submitted(Some("{\"b\":2}".to_string()), None);
        let reported = record.write_content(published.clone(), VIEW_STATUS_PUBLISHED, now);
        assert_eq!(
            reported,
            ViewContentView::Latest,
            "case a publish: expected the published content to be the one reported"
        );
        assert_eq!(
            record.publish(Some("first".to_string()), now),
            Some(1),
            "case a publish: expected version 1"
        );
        assert_eq!(
            record
                .content_for(ViewContentView::Version(1))
                .map(|(content, _)| content.clone()),
            Some(published.clone()),
            "case version 1: expected the content that was published"
        );
        // "It returns the highest version if there is no change in content compared to that
        // version": publishing the same content again mints nothing.
        assert_eq!(
            record.publish(Some("again".to_string()), now),
            Some(1),
            "case an unchanged publish: expected the highest version"
        );
        assert_eq!(
            record.versions.len(),
            1,
            "case an unchanged publish: expected no second version, got {:?}",
            record.versions
        );
        // And a later save leaves version 1 exactly as it was published.
        record.write_content(saved_only, VIEW_STATUS_SAVED, now);
        assert_eq!(
            record
                .content_for(ViewContentView::Version(1))
                .map(|(content, _)| content.clone()),
            Some(published),
            "case a save after a publish: expected version 1 to be immutable"
        );
    }

    #[test]
    fn a_views_checksum_follows_its_content() {
        // The same content always checksums the same, a changed content always differently,
        // and the value is the 64 lowercase hex characters the member admits.
        let first = content();
        let again = content();
        assert_eq!(
            first.sha256(),
            again.sha256(),
            "expected one content to checksum the same twice, got {:?} and {:?}",
            first.sha256(),
            again.sha256()
        );
        let digest = first.sha256();
        assert_eq!(
            digest.len(),
            64,
            "expected 64 hex characters, got {digest:?}"
        );
        assert!(
            digest.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()),
            "expected lowercase hex, got {digest:?}"
        );
        let changed: Vec<(&str, ViewContentRecord)> = vec![
            (
                "another template",
                ViewContentRecord::submitted(
                    Some("{}".to_string()),
                    Some(vec!["Next".to_string(), "Back".to_string()]),
                ),
            ),
            (
                "another action",
                ViewContentRecord::submitted(
                    first.template.clone(),
                    Some(vec!["Next".to_string(), "Forward".to_string()]),
                ),
            ),
            (
                "one action fewer",
                ViewContentRecord::submitted(
                    first.template.clone(),
                    Some(vec!["Next".to_string()]),
                ),
            ),
            (
                "no content at all",
                ViewContentRecord::submitted(None, None),
            ),
        ];
        for (case, other) in changed {
            assert_ne!(
                other.sha256(),
                digest,
                "case {case:?}: expected a different checksum, got {:?}",
                other.sha256()
            );
        }
    }

    #[test]
    fn a_view_holds_no_more_versions_than_its_quota() {
        // The store a caller can grow by publishing is bounded like every other store of this
        // crate: a publish past the quota is refused rather than appended, while a publish that
        // changes nothing is answered with the highest version the view already holds.
        let instance_arn = "arn:aws:connect:us-east-1:000000000000:instance/i-1";
        let now = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let mut record = ViewRecord::created(
            instance_arn,
            "view-1",
            "greeting".to_string(),
            VIEW_STATUS_PUBLISHED,
            content(),
            now,
        );
        for at in 1..=VERSIONS_PER_VIEW_QUOTA {
            assert!(
                record.has_version_room(),
                "case version {at}: expected room while the view holds {}",
                record.versions.len()
            );
            record.publish(None, now);
            record.write_content(
                ViewContentRecord::submitted(Some(format!("{{\"at\":{at}}}")), None),
                VIEW_STATUS_PUBLISHED,
                now,
            );
        }
        assert_eq!(
            record.versions.len(),
            VERSIONS_PER_VIEW_QUOTA,
            "case a full view: expected the quota's worth of versions"
        );
        assert!(
            !record.has_version_room(),
            "case a full view: expected no room for another version"
        );
        // And with the published content back to what the newest version already holds, the
        // publish that would answer that version is not growth, so it is not refused.
        let published = record
            .content_for(ViewContentView::Version(
                i32::try_from(VERSIONS_PER_VIEW_QUOTA).expect("the quota fits"),
            ))
            .map(|(content, _)| content.clone())
            .expect("the newest version");
        record.write_content(published, VIEW_STATUS_PUBLISHED, now);
        assert!(
            record.has_version_room(),
            "case republishing the newest version: expected the publish to be answered"
        );
    }

    /// One row of the label table: the case, the label read, and the view and content it names.
    type LabelRow = (&'static str, String, Option<(&'static str, ViewContentView)>);

    #[test]
    fn a_label_names_the_view_and_the_content_its_qualifier_picks() {
        let arn = "arn:aws:connect:us-east-1:000000000000:instance/i-1/view/view-1";
        let cases: Vec<LabelRow> = vec![
            (
                "the identifier alone",
                "view-1".to_string(),
                Some(("view-1", ViewContentView::Latest)),
            ),
            (
                "the identifier with the published qualifier",
                "view-1:$LATEST".to_string(),
                Some(("view-1", ViewContentView::Latest)),
            ),
            (
                "the identifier with the working-copy qualifier",
                "view-1:$SAVED".to_string(),
                Some(("view-1", ViewContentView::Saved)),
            ),
            (
                "the ARN",
                arn.to_string(),
                Some(("view-1", ViewContentView::Latest)),
            ),
            (
                "the ARN with the working-copy qualifier",
                format!("{arn}:$SAVED"),
                Some(("view-1", ViewContentView::Saved)),
            ),
            (
                "a qualifier no view carries",
                "view-1:$DRAFT".to_string(),
                None,
            ),
            (
                "a version qualifier",
                "view-1:1".to_string(),
                Some(("view-1", ViewContentView::Version(1))),
            ),
            (
                "the ARN with a version qualifier",
                format!("{arn}:12"),
                Some(("view-1", ViewContentView::Version(12))),
            ),
            ("a version no view can carry", "view-1:0".to_string(), None),
            (
                "a negative version",
                "view-1:-1".to_string(),
                None,
            ),
        ];
        for (case, label, expected) in cases {
            let named = view_label_target(&label);
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }
}
