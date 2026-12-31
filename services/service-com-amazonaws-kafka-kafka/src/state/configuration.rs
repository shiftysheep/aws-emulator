// SPDX-License-Identifier: CC0-1.0

//! The stored MSK CONFIGURATION: the `server.properties` bundle a cluster can be
//! created with, the revisions an update appends to it, and the refusals a request
//! about one earns.
//!
//! One concern, in one place: the record and its revision rows, the states a
//! configuration moves through and the span its removal takes, the ceilings the
//! registry holds it within, and the sentences MSK answers a configuration a caller
//! cannot act on with — a name already in use, an ARN that resolves to nothing, a
//! state no change is accepted from, a body past the size this service stores.
//! Keeping them together is what keeps two readers of one configuration from
//! disagreeing about what it holds, and what makes one condition one sentence
//! whichever operation met it.
//!
//! The ARN vocabulary of a configuration (how a reference to one is parsed and
//! which refusal an unusable one earns) is [`super::configuration_arn`]'s, and the
//! properties a bundle may carry are [`super::server_properties`]'s; this module is
//! the stored resource itself.

use super::*;

/// A stored MSK configuration (a `server.properties` bundle a cluster can be
/// created with), holding every property its readers report so each one is
/// computed from the record rather than echoed from a request.
///
/// A configuration is revisioned: `CreateConfiguration` stores revision 1 and an
/// update appends the next one, so the record keeps the revisions rather than a
/// single body.
#[derive(Debug, Clone)]
pub struct ConfigurationRecord {
    pub arn: String,
    pub name: String,
    /// The region the configuration lives in: the signing region of the request
    /// that created it, and the region segment of its ARN. A configuration name
    /// is unique per account and region, so this is half of its registry key.
    pub region: String,
    /// The description this configuration has, or `None` when it has none — the
    /// request either omitted `Description` or carried an empty one, which is
    /// the same thing ([`stored_description`]). Every reader whose own
    /// `Description` member is optional reports no description by OMITTING the
    /// member.
    pub description: Option<String>,
    /// The Apache Kafka versions the configuration may be used with, as
    /// submitted; empty when the request named none.
    pub kafka_versions: Vec<String>,
    pub creation_time: SystemTime,
    /// A `ConfigurationState` value. A configuration AWS accepts is usable at
    /// once, so it is created `ACTIVE`; a delete moves it to `DELETING` through
    /// [`Self::begin_deletion`].
    pub state: String,
    /// Set by `DeleteConfiguration`: the instant the clock owes this
    /// configuration's removal from the registry. `None` for a configuration
    /// nobody has deleted. Stored, never slept on.
    pub removal_due: Option<SystemTime>,
    /// Every revision in revision order, so the first is revision 1 and the last
    /// is the latest. Never empty: a configuration exists only once its first
    /// revision has been stored.
    pub revisions: Vec<ConfigurationRevisionRecord>,
}

/// One revision of a stored configuration: the `server.properties` body plus the
/// description and instant that went with it.
#[derive(Debug, Clone)]
pub struct ConfigurationRevisionRecord {
    /// 1-based revision number, as `ConfigurationRevision$Revision` reports it.
    pub revision: i64,
    pub creation_time: SystemTime,
    /// The description the call that stored this revision gave it, or `None`
    /// when it gave none ([`stored_description`]) —
    /// `ConfigurationRevision$Description` is optional, so a revision with no
    /// description is reported by omitting the member.
    pub description: Option<String>,
    /// The `server.properties` contents exactly as submitted, kept as bytes
    /// because the member is a blob and may hold any byte string.
    pub server_properties: Vec<u8>,
}

/// The state a configuration this emulator accepts is in, from the
/// `ConfigurationState` enum (`ACTIVE | DELETING | DELETE_FAILED`): AWS returns a
/// freshly created configuration ready to use, so it starts `ACTIVE` and the
/// clock owes it no transition.
pub const CONFIGURATION_STATE_ACTIVE: &str = "ACTIVE";

/// The `ConfigurationState` a configuration a delete accepted is reported in,
/// the same way a deleted cluster is reported `DELETING`. The delete is
/// asynchronous, so this state is STORED on the record
/// ([`ConfigurationRecord::begin_deletion`]) and reported by every reader until
/// the clock owes the removal: a configuration on its way out is still a
/// resource of this endpoint, not an unresolvable reference.
pub const CONFIGURATION_STATE_DELETING: &str = "DELETING";

/// How long after `DeleteConfiguration` a configuration marked `DELETING` is
/// actually gone from the registry.
///
/// CHOSEN, not documented: Amazon MSK answers the delete with the non-terminal
/// `DELETING` state and completes the removal on its own, which takes as long as
/// it takes. [`CLOCK_OWED_SPAN`], the one span every clock-owed transition of
/// this service takes: never zero, so a caller that retries its update right
/// after the delete still meets the configuration in `DELETING`, and short enough
/// that a caller polling the deletion sees it leave the registry.
pub const CONFIGURATION_DELETION_DELAY: Duration = CLOCK_OWED_SPAN;

/// The description a configuration or one of its revisions stores for the
/// `Description` a request submitted: the value where the request carried one,
/// and NONE where it omitted the member or carried an empty string.
///
/// An empty description is no description: Amazon MSK describes a configuration
/// created with `Description: ""` back with the member ABSENT, exactly as it
/// describes one created without the member at all, so the two requests store
/// the same thing and no reader has to decide between them. Applied on the two
/// paths that store a description (a create and an append), so the record holds
/// one normalised value whichever call wrote it.
pub fn stored_description(submitted: Option<String>) -> Option<String> {
    submitted.filter(|description| !description.is_empty())
}

/// The `ConfigurationState` values a call that CHANGES a configuration is
/// accepted from: a configuration is only ever changed while it is `ACTIVE`,
/// since the other two states (`DELETING`, `DELETE_FAILED`) are a configuration
/// the service is taking out. Named here so the update and the delete gate on
/// one set and report the one refusal
/// ([`configuration_not_in_accepted_state`]) built from it.
pub const CONFIGURATION_STATES_A_CHANGE_IS_ACCEPTED_FROM: [&str; 1] =
    [CONFIGURATION_STATE_ACTIVE];

/// How Amazon MSK refuses a call against a resource whose current state that
/// call is not accepted from: one fixed sentence that names the set of states it
/// IS accepted from, which is what tells such a refusal apart from a reference
/// the service cannot resolve at all
/// ([`CONFIGURATION_ARN_NOT_FOUND_MESSAGE`]).
///
/// `accepted` is that set, in the spelling the `ConfigurationState` enum
/// declares — so the sentence is built from the gate the handler applied rather
/// than written out beside it, and a gate that admits more than one state says
/// so.
pub fn configuration_not_in_accepted_state(accepted: &[&str]) -> BadRequestException {
    BadRequestException {
        // The configuration the `Arn` names is what the call was refused on, as
        // the cluster refusals name the cluster's own ARN member — by the wire
        // name the configuration family's label carries
        // ([`configuration_arn::CONFIGURATION_ARN_MEMBER`]).
        invalid_parameter: Some(configuration_arn::CONFIGURATION_ARN_MEMBER.to_string()),
        message: Some(state_gate::not_in_accepted_state_message(accepted)),
    }
}

/// What Amazon MSK answers any configuration operation whose configuration
/// reference — its `Arn`, or that `Arn` together with the `Revision` of it being
/// named — resolves to nothing it holds.
///
/// A CONSTANT of the service, not built from the request: every operation of the
/// configuration family reports a reference it cannot resolve as a bad request
/// with this one fixed sentence — not as the `NotFoundException` the other
/// resource families answer — which is what the behavioural corpus records the
/// real service answering, for a configuration that was never minted or already
/// deleted and for a revision number of an existing configuration that was never
/// issued alike. The parameter at fault is named by
/// `BadRequestException$InvalidParameter`, not by the message.
pub const CONFIGURATION_ARN_NOT_FOUND_MESSAGE: &str = "Configuration ARN does not exist.";

/// The refusal every configuration operation answers a configuration reference
/// that resolves to nothing this endpoint's region holds with: a
/// `BadRequestException` (HTTP 400) carrying
/// [`CONFIGURATION_ARN_NOT_FOUND_MESSAGE`] and naming `arn` as the parameter at
/// fault. The reference is the `Arn` alone where the operation names only a
/// configuration, and the `Arn` plus the `Revision` where it names one revision
/// of one, since a revision number the configuration never issued resolves to a
/// revision just as little as an absent configuration resolves to a
/// configuration.
///
/// Built HERE rather than in each handler so the readers, the update, the delete
/// and the cluster updates that apply a configuration cannot drift apart on how
/// an unresolvable configuration reference is reported: one condition, one
/// envelope, whichever operation met it.
pub fn configuration_arn_not_found() -> BadRequestException {
    BadRequestException {
        // `InvalidParameter` reports the parameter as the API names it on the
        // wire — the configuration operations bind their `Arn` label as `arn` —
        // not as the Smithy structure member is spelled.
        invalid_parameter: Some(configuration_arn::CONFIGURATION_ARN_MEMBER.to_string()),
        message: Some(CONFIGURATION_ARN_NOT_FOUND_MESSAGE.to_string()),
    }
}

/// One configuration this registry HELD and holds no longer: the ARN it was
/// addressed by, the Region it lived in and the NAME it occupied there.
///
/// What makes an ARN that is GONE tellable from one this endpoint never minted —
/// the same distinction the channel registry keeps for a removed channel. The name
/// is kept beside the ARN because a later create may take that name over, and an
/// ARN whose name a NEWER configuration now holds is a reference to a resource that
/// no longer exists rather than a reference that never resolved
/// ([`unresolvable_configuration_reference`]).
#[derive(Debug, Clone)]
pub struct RemovedConfiguration {
    pub arn: String,
    /// The Region the configuration lived in — half of its registry key, so one
    /// Region's removals say nothing about another's.
    pub region: String,
    pub name: String,
}

/// How many configuration removals this registry remembers, oldest forgotten
/// first.
///
/// A process-safety backstop, not an AWS quota: every create-and-delete cycle adds
/// one removal, so the record would otherwise grow with the number of calls. Sized
/// at the configurations the registry may hold at once
/// ([`MAX_CONFIGURATIONS_IN_REGISTRY`]), for the reason the channel registry bounds
/// its own removals at the channels one cluster may hold.
pub const MAX_REMEMBERED_CONFIGURATION_REMOVALS: usize = MAX_CONFIGURATIONS_IN_REGISTRY;

/// Which refusal an operation that ADDRESSES a configuration by `Arn` answers an
/// `Arn` of its own Region that resolves to no configuration with, given whether
/// that ARN has been SUPERSEDED
/// ([`ComAmazonawsKafkaKafkaState::configuration_arn_superseded`]).
///
/// Amazon MSK reports the two conditions differently, and the difference is what a
/// client branches on: an ARN that is merely absent from the ARN-keyed store — one
/// never minted, or one whose configuration is deleted and gone while the name it
/// held is still free — is a reference the request got wrong, the bad request
/// carrying [`CONFIGURATION_ARN_NOT_FOUND_MESSAGE`]; an ARN whose NAME a newer
/// configuration has since taken over names a resource that was replaced, which is
/// the service's missing-resource answer (`NotFoundException`, HTTP 404, the one
/// fixed sentence [`RESOURCE_NOT_FOUND_MESSAGE`]). So a handle that has legitimately
/// been superseded surfaces to the caller as a resource that is gone rather than as
/// a malformed request.
///
/// Built HERE rather than in each handler so every operation of the family selects
/// between the two the same way, and each lifts the payload into its OWN modelled
/// error because the error channel is the operation's.
pub fn unresolvable_configuration_reference(
    superseded: bool,
) -> configuration_arn::ArnRegionRefusal {
    use configuration_arn::ArnRegionRefusal;
    if superseded {
        ArnRegionRefusal::NotFound(resource_not_found(
            configuration_arn::CONFIGURATION_ARN_MEMBER,
        ))
    } else {
        ArnRegionRefusal::BadRequest(configuration_arn_not_found())
    }
}

/// What Amazon MSK answers a create whose name is already taken: ONE fixed
/// sentence for every resource the service names by name, disclosing neither the
/// name submitted nor the resource already holding it.
///
/// A CONSTANT of the service, not built from the request: the conflict is about
/// the name being taken, and the caller already knows which name it sent, so
/// nothing of the request or of the stored resource reaches the text. The
/// request member at fault is named by `ConflictException$InvalidParameter`
/// instead.
pub const NAME_ALREADY_EXISTS_MESSAGE: &str = "A resource with this name already exists.";

/// The refusal a create answers a name another resource of its kind already
/// holds with: a `ConflictException` (HTTP 409) carrying
/// [`NAME_ALREADY_EXISTS_MESSAGE`] and naming, in `invalidParameter`, the
/// request member that carried the name — by its wire name, which is what the
/// API documents and what the caller's own request holds.
///
/// Built HERE rather than in each create handler because the sentence is the
/// service's, not the resource type's: two creates refusing a taken name must
/// not answer differently.
pub fn name_already_exists(parameter: &str) -> ConflictException {
    ConflictException {
        invalid_parameter: Some(parameter.to_string()),
        message: Some(NAME_ALREADY_EXISTS_MESSAGE.to_string()),
    }
}

/// How Amazon MSK refuses a delete of a configuration a cluster still uses: two
/// fixed sentences, the condition and what to do about it. Entirely fixed text —
/// no configuration name, ARN, revision or cluster id is interpolated, so the
/// refusal describes the condition rather than this endpoint's registry; which
/// clusters hold the configuration is a listing the caller gets from the cluster
/// readers.
pub const CONFIGURATION_IN_USE_MESSAGE: &str =
    "Configuration is in use by one or more clusters. Dissociate the configuration from the \
     clusters.";

/// Configurations one account may hold in one region, from the Amazon MSK
/// service quota "Number of configurations per account" (100, per Region). A
/// create past it is refused with the modelled `TooManyRequestsException`, so the
/// registry's cardinality is bounded rather than growing with the number of
/// calls.
pub const MAX_CONFIGURATIONS_PER_REGION: usize = 100;

/// Absolute ceiling on the configuration registry across every region a caller
/// signs for, for the same reason [`MAX_CLUSTERS_IN_REGISTRY`] exists: the
/// signing region comes from the request, so the per-region quota alone would
/// still let a caller grow the store by naming new regions.
pub const MAX_CONFIGURATIONS_IN_REGISTRY: usize = MAX_CONFIGURATIONS_PER_REGION * 64;

/// How many revisions this emulator keeps for one configuration.
///
/// CHOSEN as a process-safety backstop, not an AWS quota: every update call
/// appends a revision holding the body the request submitted, so an unbounded
/// history would grow the store with the number of calls. Sized well past any
/// realistic client script's update count, and enforced by refusing the append
/// rather than evicting a revision, because a stored revision is immutable: a
/// reader of an earlier revision must still see the body it was stored with.
pub const MAX_REVISIONS_PER_CONFIGURATION: usize = 100;

/// How many bytes of `server.properties` one stored configuration revision may
/// hold.
///
/// CHOSEN as a process-safety backstop, not an AWS quota: the modelled member is
/// a blob with no length constraint, so without a ceiling a single call could
/// store an arbitrarily large body. Sized far past any realistic
/// `server.properties` file, which holds at most a few hundred short properties.
pub const MAX_SERVER_PROPERTIES_BYTES: usize = 256 * 1024;

/// Whether a submitted `server.properties` body is longer than this emulator
/// stores for one revision. The one test both record paths that store a body
/// apply — [`ConfigurationRecord::created`] for revision 1 and
/// [`ConfigurationRecord::append_revision`] for every later one — so a stored body
/// is bounded whichever call stored it, and a handler cannot bypass the ceiling by
/// minting a record instead of appending to one.
pub fn server_properties_too_large(body: &[u8]) -> bool {
    body.len() > MAX_SERVER_PROPERTIES_BYTES
}

impl ConfigurationRecord {
    /// Mint a configuration from the submitted request: derive its identity from
    /// `suffix` (the registry's monotonic counter) and store the submitted body
    /// as revision 1.
    ///
    /// `region` is the caller's signing region, `now` the creation instant. The
    /// ARN takes the form the real service mints,
    /// `arn:<partition>:kafka:<region>:<account>:configuration/<name>/<id>-<ordinal>`.
    ///
    /// Refuses a body longer than [`MAX_SERVER_PROPERTIES_BYTES`], exactly as
    /// [`Self::append_revision`] refuses one: revision 1 is a stored body like any
    /// other, so the ceiling lives on BOTH paths that store one and the bound
    /// cannot be bypassed by minting a record instead of appending to it.
    pub fn created(
        region: &str,
        suffix: u64,
        now: SystemTime,
        input: CreateConfigurationInput,
    ) -> Result<Self, RevisionRejected> {
        if server_properties_too_large(&input.server_properties) {
            return Err(RevisionRejected::BodyTooLarge);
        }
        let name = input.name;
        // The registry's counter, as the 1-based ordinal AWS puts at the end of
        // a configuration ARN; the SAME value seeds the opaque id before it.
        let ordinal = suffix + 1;
        let digest = stable_digest(&format!(
            "configuration:{}:{region}:{name}:{ordinal}",
            ::engine::emulator_account_id()
        ));
        let arn = ::engine::emulator_arn(
            "kafka",
            region,
            &format!(
                "configuration/{name}/{}-{ordinal}",
                uuid_v4_shaped_from_digest(&digest)
            ),
        );
        // `Description` is optional on the request and on the readers that
        // report it, and an empty description is no description, so the one
        // normalisation decides what is stored.
        let description = stored_description(input.description);
        Ok(Self {
            arn,
            name,
            region: region.to_string(),
            kafka_versions: input.kafka_versions.unwrap_or_default(),
            creation_time: now,
            state: CONFIGURATION_STATE_ACTIVE.to_string(),
            removal_due: None,
            revisions: vec![ConfigurationRevisionRecord {
                revision: 1,
                creation_time: now,
                description: description.clone(),
                server_properties: input.server_properties,
            }],
            description,
        })
    }

    /// Whether this configuration is still part of the registry a caller at
    /// `now` sees: one whose removal the clock already owes is gone, whether or
    /// not the record has been pruned yet.
    pub fn is_live(&self, now: SystemTime) -> bool {
        self.removal_due.is_none_or(|due| now < due)
    }

    /// Accept this configuration's deletion at `now`: move it to `DELETING` and
    /// record the instant the clock owes its removal from the registry.
    ///
    /// Idempotent — a configuration already `DELETING` keeps the removal instant
    /// it was given, so repeating the call cannot postpone the removal.
    pub fn begin_deletion(&mut self, now: SystemTime) {
        if self.removal_due.is_some() {
            return;
        }
        self.state = CONFIGURATION_STATE_DELETING.to_string();
        self.removal_due = Some(now + CONFIGURATION_DELETION_DELAY);
    }

    /// The newest stored revision. Infallible on a registered configuration:
    /// [`Self::created`] stores revision 1 and an update only ever appends.
    pub fn latest_revision(&self) -> &ConfigurationRevisionRecord {
        self.revisions
            .last()
            .expect("a configuration always holds at least revision 1")
    }

    /// Store `server_properties` as this configuration's next revision and hand
    /// the stored revision back.
    ///
    /// A configuration's revision history is append-only: the submitted body
    /// becomes the revision one past the current latest and no stored revision
    /// is ever rewritten, which is what lets a reader of an earlier revision see
    /// the body that revision was created with. `description` is that revision's
    /// own description, normalised through [`stored_description`] — `None` when
    /// the request named none or named an empty one, since
    /// `ConfigurationRevision$Description` is optional and reports a revision
    /// with no description by omitting the member. The configuration's own
    /// description is the one it was created with.
    ///
    /// This is the one append path, so it is also the one place the history's
    /// ceilings are enforced: it refuses, storing nothing, a body past
    /// [`MAX_SERVER_PROPERTIES_BYTES`] and an append past
    /// [`MAX_REVISIONS_PER_CONFIGURATION`].
    pub fn append_revision(
        &mut self,
        now: SystemTime,
        description: Option<String>,
        server_properties: Vec<u8>,
    ) -> Result<&ConfigurationRevisionRecord, RevisionRejected> {
        if server_properties_too_large(&server_properties) {
            return Err(RevisionRejected::BodyTooLarge);
        }
        if self.revisions.len() >= MAX_REVISIONS_PER_CONFIGURATION {
            return Err(RevisionRejected::HistoryFull);
        }
        let revision = self.latest_revision().revision + 1;
        self.revisions.push(ConfigurationRevisionRecord {
            revision,
            creation_time: now,
            description: stored_description(description),
            server_properties,
        });
        Ok(self.latest_revision())
    }

    /// The stored revision numbered `revision`, or `None` when this
    /// configuration holds no such revision — the distinction between a revision
    /// number a reader reports and one it must refuse as absent.
    pub fn revision(&self, revision: i64) -> Option<&ConfigurationRevisionRecord> {
        self.revisions
            .iter()
            .find(|stored| stored.revision == revision)
    }

    /// The configuration as the `Configuration` shape `ListConfigurations` and
    /// `DescribeConfiguration` report, so every reader of this record renders it
    /// the same way.
    pub fn to_configuration(&self) -> Configuration {
        let latest = self.latest_revision();
        Configuration {
            arn: self.arn.clone(),
            creation_time: ::aws_smithy_types::DateTime::from(self.creation_time),
            // `Configuration$Description` is `@required` on this shape, so the
            // member is always written and a configuration that has no
            // description can only be rendered with the empty string here. The
            // readers whose own member is OPTIONAL
            // (`DescribeConfigurationResponse$Description`) omit it instead —
            // which is also why the empty string a request may submit is stored
            // as no description at all.
            description: self.description.clone().unwrap_or_default(),
            kafka_versions: self.kafka_versions.clone(),
            latest_revision: latest.to_configuration_revision(),
            name: self.name.clone(),
            state: self.state.clone(),
        }
    }
}

impl ConfigurationRevisionRecord {
    /// This revision as the modelled `ConfigurationRevision` shape, so the
    /// writer and every reader of a stored revision render it the same way.
    pub fn to_configuration_revision(&self) -> ConfigurationRevision {
        ConfigurationRevision {
            creation_time: ::aws_smithy_types::DateTime::from(self.creation_time),
            // Optional on the shape, so a revision that has no description is
            // reported by leaving the member out.
            description: self.description.clone(),
            revision: self.revision,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::time::UNIX_EPOCH;

    use ::aws_smithy_schema::codec::{Codec, FinishSerializer};
    use ::aws_smithy_schema::serde::ShapeSerializer;
    use ::aws_smithy_schema_server::json::JsonCodec;
    use ::aws_smithy_types::date_time::Format;
    use ::serde_json::Value;

    use crate::ops::types::{ListConfigurationsOutput, LIST_CONFIGURATIONS_OUTPUT_SCHEMA};

    /// One stored instant and the whole text a configuration listing must report it as.
    ///
    /// `secs`/`nanos` are the instant the registry holds; `text` is the UTC date-time the
    /// wire carries for it — a fractional group of exactly three digits, the millisecond
    /// the instant falls in, closed by `Z`.
    struct Row {
        case: &'static str,
        secs: u64,
        nanos: u32,
        text: &'static str,
    }

    /// The instants the rendering is driven over: they differ in the sub-second remainder
    /// the stored instant holds (none, a single millisecond, a round half second, a
    /// microsecond-resolution instant, a nanosecond-resolution one, and the last nanosecond
    /// before the next second) and in the second they fall on (the Unix epoch, midnight,
    /// another second of the day), so no row shares a rendering with its neighbour.
    ///
    /// `1_704_067_200` is `2024-01-01T00:00:00Z` and `1_704_070_861` is that instant plus
    /// one hour, one minute and one second.
    fn rows() -> Vec<Row> {
        vec![
            Row {
                case: "an instant on the second",
                secs: 1_704_067_200,
                nanos: 0,
                text: "2024-01-01T00:00:00.000Z",
            },
            Row {
                case: "a single millisecond past the second",
                secs: 1_704_067_200,
                nanos: 1_000_000,
                text: "2024-01-01T00:00:00.001Z",
            },
            Row {
                case: "a round half second",
                secs: 1_704_070_861,
                nanos: 500_000_000,
                text: "2024-01-01T01:01:01.500Z",
            },
            Row {
                case: "an instant at microsecond resolution",
                secs: 1_704_070_861,
                nanos: 606_749_000,
                text: "2024-01-01T01:01:01.606Z",
            },
            Row {
                case: "an instant at nanosecond resolution",
                secs: 0,
                nanos: 123_456_789,
                text: "1970-01-01T00:00:00.123Z",
            },
            Row {
                case: "the last nanosecond before the next second",
                secs: 1_704_067_200,
                nanos: 999_999_999,
                text: "2024-01-01T00:00:00.999Z",
            },
        ]
    }

    /// The instant one row names.
    fn instant(row: &Row) -> SystemTime {
        UNIX_EPOCH + Duration::new(row.secs, row.nanos)
    }

    /// A stored configuration created at `created`'s instant whose LATEST revision was
    /// stamped at `revised`'s — two different instants on one record, so a member rendered
    /// from its neighbour's value rather than from its own stored one is caught.
    fn record(index: usize, created: &Row, revised: &Row) -> ConfigurationRecord {
        ConfigurationRecord {
            arn: ::engine::emulator_arn(
                "kafka",
                "us-west-2",
                &format!("configuration/instant-row-{index}/{index}-1"),
            ),
            name: format!("instant-row-{index}"),
            region: "us-west-2".to_string(),
            description: None,
            kafka_versions: vec!["3.6.0".to_string()],
            creation_time: instant(created),
            state: CONFIGURATION_STATE_ACTIVE.to_string(),
            removal_due: None,
            revisions: vec![
                ConfigurationRevisionRecord {
                    revision: 1,
                    creation_time: instant(created),
                    description: None,
                    server_properties: b"num.partitions=1\n".to_vec(),
                },
                ConfigurationRevisionRecord {
                    revision: 2,
                    creation_time: instant(revised),
                    description: None,
                    server_properties: b"num.partitions=2\n".to_vec(),
                },
            ],
        }
    }

    /// One listing page as the restJson1 codec writes it: the same codec and the same entry
    /// point the protocol's own response serializer uses, so these are the bytes a client
    /// reads.
    fn rendered(page: &ListConfigurationsOutput) -> Value {
        let mut serializer = JsonCodec::rest_json().create_serializer();
        serializer
            .write_struct(LIST_CONFIGURATIONS_OUTPUT_SCHEMA, page)
            .unwrap_or_else(|error| panic!("the codec writes the listing page ({error})"));
        let body = serializer.finish();
        ::serde_json::from_slice(&body).unwrap_or_else(|error| {
            panic!(
                "the codec writes JSON, got {:?} ({error})",
                String::from_utf8_lossy(&body)
            )
        })
    }

    /// The string at `pointer`, which the member must be reported as.
    fn text_at(case: &str, body: &Value, pointer: &str) -> String {
        let value = body.pointer(pointer).cloned().unwrap_or(Value::Null);
        value
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {case}: expected a date-time string at {pointer}, got {value}")
            })
            .to_string()
    }

    /// RULE: every date-time a configuration listing reports — the element's own
    /// `creationTime` and the one nested in its `latestRevision` — is the stored instant
    /// rendered as a UTC RFC 3339 date-time whose fractional-second group is exactly three
    /// digits, the millisecond the instant falls in, truncated rather than rounded.
    #[test]
    fn every_listed_configuration_instant_is_rendered_to_the_millisecond() {
        let rows = rows();
        let page: Vec<Configuration> = rows
            .iter()
            .enumerate()
            .map(|(index, created)| {
                // The NEXT row's instant stamps the latest revision, so the two members of
                // one element never carry the same value.
                let revised = &rows[(index + 1) % rows.len()];
                record(index, created, revised).to_configuration()
            })
            .collect();
        let body = rendered(&ListConfigurationsOutput {
            configurations: Some(page),
            next_token: None,
        });

        for (index, row) in rows.iter().enumerate() {
            let revised = &rows[(index + 1) % rows.len()];
            for (pointer, expected) in [
                (format!("/configurations/{index}/creationTime"), row.text),
                (
                    format!("/configurations/{index}/latestRevision/creationTime"),
                    revised.text,
                ),
            ] {
                let actual = text_at(row.case, &body, &pointer);
                assert_eq!(
                    actual, expected,
                    "case {}: {pointer} must report the stored instant to the millisecond, \
                     expected {expected:?}, got {actual:?}",
                    row.case
                );
                assert!(
                    ::aws_smithy_types::DateTime::from_str(&actual, Format::DateTime).is_ok(),
                    "case {}: {pointer} must stay an RFC 3339 date-time, got {actual:?}",
                    row.case
                );
            }
        }
    }
}
