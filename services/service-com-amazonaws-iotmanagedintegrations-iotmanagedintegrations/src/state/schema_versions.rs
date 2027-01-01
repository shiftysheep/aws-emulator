// SPDX-License-Identifier: CC0-1.0

//! The schema-version catalog this service serves: the published rows `ListSchemaVersions`
//! pages over and `GetSchemaVersion` reads one of.
//!
//! No operation of this service creates, updates or deletes a schema version — the whole
//! surface is the list ("Lists schema versions with the provided information") and the read
//! ("Gets a schema version with the provided information"),
//! `smithy_query(query="operation",operation="ListSchemaVersions,GetSchemaVersion")`, both
//! `@readonly` — so the collection is PUBLISHED data: a catalog held here and only ever read.
//! Everything a caller sees is computed from it, never from the request: the list filters and
//! pages this table, and the read resolves one row of it, `$latest` included.
//!
//! One row is one schema VERSION, which is what the collection is a collection of: a schema id
//! published at two versions is two rows, and that is what lets `$latest`
//! ([`LATEST_VERSION_SELECTOR`]) resolve to the highest version a schema id is published at
//! and what makes a version the catalog does not carry a resource that does not exist.
//!
//! Every row of this catalog is `PUBLIC` and in the `AWS` format: `PRIVATE` names a schema
//! version an account holds of its own and `ZCL` / `CONNECTOR` name schemas supplied from
//! outside the service, and this surface publishes neither and has no operation that could
//! register one, so a request filtering for them matches no row rather than being served a row
//! it does not describe.
//!
//! Each row's own members — its namespace, its version and its description — are carried here
//! rather than derived from its id, so a row says what the catalog publishes for it; only the
//! schema DOCUMENT is rendered ([`schema_document`]), from the capability members or the
//! composed capabilities the row declares.

use std::cmp::Ordering;
use std::collections::HashMap;

use ::aws_smithy_types::Document;

use super::*;

/// The `SchemaVersionedId` suffix that names "the latest version" rather than one version:
/// `SchemaVersionedId` is `^[a-zA-Z0-9.]+@(\d+\.\d+(\.\d+)?|\$latest)$`
/// (`smithy_query(query="shape",shape="SchemaVersionedId")`), and `SemanticVersion` is
/// "The schema version. If this is left blank, it defaults to the latest version."
pub const LATEST_VERSION_SELECTOR: &str = "$latest";

/// The `SchemaVersionType` values a row may carry, which are the whole enum
/// (`smithy_query(query="shape",shape="SchemaVersionType")` -> capability | definition).
pub const SCHEMA_VERSION_TYPE_CAPABILITY: &str = "capability";
/// See [`SCHEMA_VERSION_TYPE_CAPABILITY`].
pub const SCHEMA_VERSION_TYPE_DEFINITION: &str = "definition";

/// The `SchemaVersionVisibility` every published row carries: the catalog is the service's
/// own, which every account reads (`smithy_query(query="shape",shape="SchemaVersionVisibility")`
/// -> PUBLIC | PRIVATE).
pub const SCHEMA_VERSION_VISIBILITY_PUBLIC: &str = "PUBLIC";

/// The `SchemaVersionFormat` every published row is in — the service's own schema format
/// (`smithy_query(query="shape",shape="SchemaVersionFormat")` -> AWS | ZCL | CONNECTOR).
pub const SCHEMA_VERSION_FORMAT_AWS: &str = "AWS";

/// How many schema versions one `ListSchemaVersions` page carries when the request names no
/// `MaxResults`, as every paged list of this service bounds its page
/// ([`super::CREDENTIAL_LOCKER_PAGE_LIMIT`]).
pub const SCHEMA_VERSION_PAGE_LIMIT: usize = 100;

/// One published schema version: one row of [`PUBLISHED_SCHEMA_VERSIONS`], projected onto
/// `SchemaVersionListItem` by the list and onto `GetSchemaVersionResponse` by the read.
#[derive(Debug, Clone, Copy)]
pub struct PublishedSchemaVersion {
    /// `SchemaId` (len 3..128, `^[a-zA-Z0-9.]+$`) — "The identifier of the schema version",
    /// which is the namespace and the schema's name joined by a dot, as the capability ids of
    /// this service are spelled (`CapabilitySchemaItem$CapabilityId`).
    pub schema_id: &'static str,
    /// `Namespace` (len 3..12, `^[a-z0-9]+$`) — "The name of the schema version", the
    /// namespace the schema is published in.
    pub namespace: &'static str,
    /// `SemanticVersion` (len 3..12, `^(\d+\.\d+(\.\d+)?|\$latest)$`) — the version THIS row
    /// is published at.
    pub semantic_version: &'static str,
    /// `Type`: [`SCHEMA_VERSION_TYPE_CAPABILITY`] (one function a device exposes) or
    /// [`SCHEMA_VERSION_TYPE_DEFINITION`] (a device kind composed of capabilities). The two
    /// are separate collections: one id may be published under both.
    pub schema_type: &'static str,
    /// `Description` (len 10..2048, `^[a-zA-Z0-9.,/ -]+$`) — what the catalog publishes for
    /// this row.
    pub description: &'static str,
    /// A capability row's properties, in the order the schema declares them — the member
    /// names a caller reads and writes through that capability. Empty on a definition row.
    pub properties: &'static [&'static str],
    /// A capability row's actions, in the order the schema declares them — what a caller may
    /// ask the capability to do. Empty on a definition row.
    pub actions: &'static [&'static str],
    /// A definition row's composed capabilities, as versioned capability ids. Empty on a
    /// capability row.
    pub capabilities: &'static [&'static str],
}

impl PublishedSchemaVersion {
    /// This row's `SchemaVersionedId`: its schema id and the version it is published at.
    #[must_use]
    pub fn versioned_id(&self) -> String {
        format!("{}@{}", self.schema_id, self.semantic_version)
    }

    /// The schema's own name: the last dot-separated segment of its id, the segment that
    /// follows its namespace.
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.schema_id
            .rsplit('.')
            .next()
            .unwrap_or(self.schema_id)
    }

    /// `Visibility` — every row of this catalog is [`SCHEMA_VERSION_VISIBILITY_PUBLIC`], the
    /// published collection every account reads (see the module docs).
    #[must_use]
    pub fn visibility(&self) -> &'static str {
        SCHEMA_VERSION_VISIBILITY_PUBLIC
    }

    /// The `SchemaVersionFormat` this row's schema document is written in —
    /// [`SCHEMA_VERSION_FORMAT_AWS`] for every published row (see the module docs).
    #[must_use]
    pub fn format(&self) -> &'static str {
        SCHEMA_VERSION_FORMAT_AWS
    }
}

/// The published catalog, in publication order — which is the order the list reports and
/// pages it in, so a page resumes where the one before it stopped.
///
/// A capability row names the properties and actions its schema declares; a definition row
/// names the versioned capability ids its device kind composes. A schema published at several
/// versions carries one row per version.
pub const PUBLISHED_SCHEMA_VERSIONS: &[PublishedSchemaVersion] = &[
    PublishedSchemaVersion {
        schema_id: "aws.OnOff",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "Turns a device on or off and reports whether it is on.",
        properties: &["OnOff"],
        actions: &["On", "Off", "Toggle"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "aws.OnOff",
        namespace: "aws",
        semantic_version: "1.1",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "Turns a device on or off, reports whether it is on and reports the state \
                      it starts up in.",
        properties: &["OnOff", "StartUpOnOff"],
        actions: &["On", "Off", "Toggle"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "aws.LevelControl",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "Sets and reports the level of a device such as the brightness of a light.",
        properties: &["CurrentLevel", "MinLevel", "MaxLevel"],
        actions: &["MoveToLevel", "Move", "Step", "Stop"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "aws.LevelControl",
        namespace: "aws",
        semantic_version: "1.1",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "Sets and reports the level of a device and reports the level it starts \
                      up at.",
        properties: &[
            "CurrentLevel",
            "MinLevel",
            "MaxLevel",
            "StartUpCurrentLevel",
        ],
        actions: &["MoveToLevel", "Move", "Step", "Stop"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "aws.ColorControl",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "Sets and reports the color and the color temperature of a device.",
        properties: &["CurrentHue", "CurrentSaturation", "ColorTemperatureMireds"],
        actions: &["MoveToHue", "MoveToSaturation", "MoveToColorTemperature"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "aws.DoorLock",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "Locks and unlocks a door and reports the state of its lock.",
        properties: &["LockState", "LockType"],
        actions: &["LockDoor", "UnlockDoor"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "aws.Thermostat",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "Reports the measured temperature of a space and sets the temperature it \
                      is held at.",
        properties: &[
            "LocalTemperature",
            "OccupiedHeatingSetpoint",
            "OccupiedCoolingSetpoint",
            "SystemMode",
        ],
        actions: &["SetpointRaiseLower"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "matter.OnOff",
        namespace: "matter",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "The Matter on and off cluster, which turns a device on or off.",
        properties: &["OnOff"],
        actions: &["On", "Off", "Toggle"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "matter.OnOff",
        namespace: "matter",
        semantic_version: "1.1",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "The Matter on and off cluster, which turns a device on or off and \
                      reports how it starts up.",
        properties: &["OnOff", "StartUpOnOff"],
        actions: &["On", "Off", "Toggle"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "matter.LevelControl",
        namespace: "matter",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "The Matter level control cluster, which sets the level of a device.",
        properties: &["CurrentLevel", "MinLevel", "MaxLevel"],
        actions: &["MoveToLevel", "Move", "Step", "Stop"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "matter.LevelControl",
        namespace: "matter",
        semantic_version: "1.1",
        schema_type: SCHEMA_VERSION_TYPE_CAPABILITY,
        description: "The Matter level control cluster, which sets the level of a device and \
                      reports the level it starts up at.",
        properties: &["CurrentLevel", "MinLevel", "MaxLevel", "StartUpCurrentLevel"],
        actions: &["MoveToLevel", "Move", "Step", "Stop"],
        capabilities: &[],
    },
    PublishedSchemaVersion {
        schema_id: "aws.Light",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_DEFINITION,
        description: "A light that can be switched, dimmed and colored.",
        properties: &[],
        actions: &[],
        capabilities: &["aws.OnOff@1.0", "aws.LevelControl@1.0", "aws.ColorControl@1.0"],
    },
    PublishedSchemaVersion {
        schema_id: "aws.Light",
        namespace: "aws",
        semantic_version: "1.1",
        schema_type: SCHEMA_VERSION_TYPE_DEFINITION,
        description: "A light that can be switched, dimmed and colored, and that reports the \
                      state it starts up in.",
        properties: &[],
        actions: &[],
        capabilities: &["aws.OnOff@1.1", "aws.LevelControl@1.1", "aws.ColorControl@1.0"],
    },
    PublishedSchemaVersion {
        schema_id: "aws.Switch",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_DEFINITION,
        description: "A switch that turns what it controls on or off.",
        properties: &[],
        actions: &[],
        capabilities: &["aws.OnOff@1.0"],
    },
    PublishedSchemaVersion {
        schema_id: "aws.Switch",
        namespace: "aws",
        semantic_version: "1.1",
        schema_type: SCHEMA_VERSION_TYPE_DEFINITION,
        description: "A switch that turns what it controls on or off, and that reports the \
                      state it starts up in.",
        properties: &[],
        actions: &[],
        capabilities: &["aws.OnOff@1.1"],
    },
    PublishedSchemaVersion {
        schema_id: "aws.Lock",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_DEFINITION,
        description: "A door lock that can be locked and unlocked.",
        properties: &[],
        actions: &[],
        capabilities: &["aws.DoorLock@1.0"],
    },
    PublishedSchemaVersion {
        schema_id: "aws.Thermostat",
        namespace: "aws",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_DEFINITION,
        description: "A thermostat that holds a space at the temperature it is set to.",
        properties: &[],
        actions: &[],
        capabilities: &["aws.Thermostat@1.0"],
    },
    PublishedSchemaVersion {
        schema_id: "matter.OnOffLight",
        namespace: "matter",
        semantic_version: "1.0",
        schema_type: SCHEMA_VERSION_TYPE_DEFINITION,
        description: "The Matter on and off light device type, which can be switched.",
        properties: &[],
        actions: &[],
        capabilities: &["matter.OnOff@1.0"],
    },
    PublishedSchemaVersion {
        schema_id: "matter.OnOffLight",
        namespace: "matter",
        semantic_version: "1.1",
        schema_type: SCHEMA_VERSION_TYPE_DEFINITION,
        description: "The Matter on and off light device type, which can be switched and \
                      dimmed.",
        properties: &[],
        actions: &[],
        capabilities: &["matter.OnOff@1.1", "matter.LevelControl@1.1"],
    },
];

/// The published rows of one `SchemaVersionType`, in publication order. The type is the
/// collection a request names — a `@httpLabel` on both operations — so a row of the other
/// type is not in the collection at all, however its id and version read.
pub fn published_of_type(
    schema_type: &str,
) -> impl Iterator<Item = &'static PublishedSchemaVersion> + '_ {
    PUBLISHED_SCHEMA_VERSIONS
        .iter()
        .filter(move |row| row.schema_type == schema_type)
}

/// The `SchemaId` and version a `SchemaVersionedId` names: it is "Schema id with a version
/// specified", so the LAST `@` separates them — the id itself admits none
/// (`^[a-zA-Z0-9.]+$`).
#[must_use]
pub fn split_versioned_id(versioned_id: &str) -> Option<(&str, &str)> {
    versioned_id.rsplit_once('@')
}

/// Where `left` orders against `right` as a schema VERSION, rather than as text: the version
/// is `major.minor[.patch]` (`SchemaVersionVersion`, `^(\d+\.\d+(\.\d+)?|\$latest)$`), so its
/// components compare as numbers and an absent patch is the same version as patch zero. That
/// is what makes `1.10` later than `1.9` and `1.0` the same version as `1.0.0`.
#[must_use]
pub fn compare_versions(left: &str, right: &str) -> Ordering {
    version_components(left).cmp(&version_components(right))
}

/// One version's `(major, minor, patch)`, with an absent or unparsable component read as 0 —
/// the modelled pattern admits no other shape, and a row of the catalog always matches it.
fn version_components(version: &str) -> (u64, u64, u64) {
    let mut parts = version.split('.').map(|part| part.parse().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// The HIGHEST version `schema_id` is published at in `schema_type`'s collection, which is
/// what `$latest` names. `None` when the collection publishes that id at no version.
#[must_use]
pub fn latest_published(
    schema_type: &str,
    schema_id: &str,
) -> Option<&'static PublishedSchemaVersion> {
    published_of_type(schema_type)
        .filter(|row| row.schema_id == schema_id)
        .max_by(|left, right| compare_versions(left.semantic_version, right.semantic_version))
}

/// The row a `SchemaVersionedId` resolves to in `schema_type`'s collection: the row published
/// at exactly the version it names, or — for [`LATEST_VERSION_SELECTOR`] — the highest
/// version that id is published at. `None` when the catalog publishes no such row, which is
/// the resource that does not exist.
#[must_use]
pub fn resolve_versioned_id(
    schema_type: &str,
    versioned_id: &str,
) -> Option<&'static PublishedSchemaVersion> {
    let (schema_id, version) = split_versioned_id(versioned_id)?;
    if version == LATEST_VERSION_SELECTOR {
        return latest_published(schema_type, schema_id);
    }
    published_of_type(schema_type).find(|row| {
        row.schema_id == schema_id
            && compare_versions(row.semantic_version, version) == Ordering::Equal
    })
}

/// How this service states that the schema version a read resolved is NOT PUBLISHED: that the
/// schema the request asked for is not available.
///
/// FIXED text, interpolating no value of the request — not the versioned id, not the type —
/// the way the recorded refusal of a read of a version the catalog does not publish words it.
/// The schema registry answers for the schema rather than for a resource it resolved by
/// identifier, so it states which thing is unavailable and not which id was asked for, and the
/// `ResourceId` and `ResourceType` members stay absent as they do on every 404 this service
/// words without an identifier ([`event_log_configuration_not_found`]).
pub const SCHEMA_VERSION_NOT_AVAILABLE_MESSAGE: &str = "Request schema not available.";

/// The modelled `ResourceNotFoundException` a READ of a schema version answers when the
/// catalog publishes no such row: [`SCHEMA_VERSION_NOT_AVAILABLE_MESSAGE`] and nothing else.
#[must_use]
pub fn schema_version_not_found() -> ResourceNotFoundException {
    ResourceNotFoundException {
        message: Some(SCHEMA_VERSION_NOT_AVAILABLE_MESSAGE.to_string()),
        resource_id: None,
        resource_type: None,
    }
}

/// The `Schema` document a read serves for one row: the schema itself, rendered from what the
/// row declares.
///
/// A capability schema states the capability it defines — its versioned id, its name, the
/// version and namespace it is published at, its description, and the properties and actions
/// it declares, each action naming the capability it belongs to. A definition schema states
/// the device kind and the versioned capability ids it composes. Both are in the service's own
/// `AWS` format, the form this service's capability documents are spelled in
/// (`CapabilitySchemaItem$Schema`).
#[must_use]
pub fn schema_document(row: &PublishedSchemaVersion) -> Document {
    let mut schema = HashMap::from([
        ("id".to_string(), Document::String(row.versioned_id())),
        ("name".to_string(), Document::String(row.name().to_string())),
        (
            "version".to_string(),
            Document::String(row.semantic_version.to_string()),
        ),
        (
            "namespace".to_string(),
            Document::String(row.namespace.to_string()),
        ),
        (
            "description".to_string(),
            Document::String(row.description.to_string()),
        ),
    ]);
    if row.schema_type == SCHEMA_VERSION_TYPE_DEFINITION {
        schema.insert(
            "capabilities".to_string(),
            Document::Array(
                row.capabilities
                    .iter()
                    .map(|capability| Document::String((*capability).to_string()))
                    .collect(),
            ),
        );
        return Document::Object(schema);
    }
    schema.insert(
        "properties".to_string(),
        Document::Array(
            row.properties
                .iter()
                .map(|property| Document::String((*property).to_string()))
                .collect(),
        ),
    );
    schema.insert(
        "actions".to_string(),
        Document::Array(
            row.actions
                .iter()
                .map(|action| {
                    Document::Object(HashMap::from([
                        ("name".to_string(), Document::String((*action).to_string())),
                        (
                            "ref".to_string(),
                            Document::String(row.schema_id.to_string()),
                        ),
                    ]))
                })
                .collect(),
        ),
    );
    Document::Object(schema)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a schema version's components compare as NUMBERS, so the catalog's `$latest` is
    /// the numerically highest version a schema id is published at rather than the
    /// lexicographically largest one, and a version with an absent patch is the same version
    /// as that patch at zero.
    #[test]
    fn versions_compare_by_numeric_component() {
        // Each row is (left, right, how left orders against right).
        let cases = [
            ("1.0", "1.0", Ordering::Equal),
            ("1.0", "1.0.0", Ordering::Equal),
            ("1.0", "1.1", Ordering::Less),
            ("1.9", "1.10", Ordering::Less),
            ("1.10", "1.9", Ordering::Greater),
            ("2.0", "10.0", Ordering::Less),
            ("1.0.1", "1.0", Ordering::Greater),
            ("1.2.3", "1.2.10", Ordering::Less),
            ("9.9.9", "10.0", Ordering::Less),
        ];

        for (left, right, expected) in cases {
            let actual = compare_versions(left, right);
            assert_eq!(
                actual, expected,
                "case {left:?} vs {right:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: `$latest` resolves to the highest version the collection publishes that id at,
    /// and a version the collection does not publish resolves to nothing.
    #[test]
    fn latest_resolves_to_the_highest_published_version() {
        for row in PUBLISHED_SCHEMA_VERSIONS {
            let selector = format!("{}@{LATEST_VERSION_SELECTOR}", row.schema_id);
            let resolved = resolve_versioned_id(row.schema_type, &selector)
                .expect("a published id resolves its latest version");
            assert!(
                compare_versions(resolved.semantic_version, row.semantic_version)
                    != Ordering::Less,
                "case {selector:?}: expected a version at least {:?}, got {:?}",
                row.semantic_version,
                resolved.semantic_version
            );
            assert_eq!(
                resolved.schema_id, row.schema_id,
                "case {selector:?}: expected the same schema id, got {:?}",
                resolved.schema_id
            );
        }

        let absent = "aws.OnOff@99.0";
        assert!(
            resolve_versioned_id(SCHEMA_VERSION_TYPE_CAPABILITY, absent).is_none(),
            "case {absent:?}: a version the catalog does not publish resolves to nothing"
        );
    }

    /// RULE: a row's members satisfy the shapes they are reported on, so no published row can
    /// be served as a value its member refuses.
    #[test]
    fn every_published_row_fits_its_modelled_members() {
        for row in PUBLISHED_SCHEMA_VERSIONS {
            let case = row.versioned_id();
            // `SchemaId` len 3..128, `^[a-zA-Z0-9.]+$`.
            assert!(
                (3..=128).contains(&row.schema_id.chars().count())
                    && row
                        .schema_id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.'),
                "case {case:?}: expected a modelled SchemaId, got {:?}",
                row.schema_id
            );
            // `SchemaVersionNamespaceName` len 3..12, `^[a-z0-9]+$`.
            assert!(
                (3..=12).contains(&row.namespace.chars().count())
                    && row
                        .namespace
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()),
                "case {case:?}: expected a modelled Namespace, got {:?}",
                row.namespace
            );
            // `SchemaVersionVersion` len 3..12, `^(\d+\.\d+(\.\d+)?|\$latest)$`.
            let mut components = row.semantic_version.split('.');
            assert!(
                (3..=12).contains(&row.semantic_version.chars().count())
                    && (2..=3).contains(&row.semantic_version.split('.').count())
                    && components.all(|part| {
                        !part.is_empty() && part.chars().all(|c| c.is_ascii_digit())
                    }),
                "case {case:?}: expected a modelled SemanticVersion, got {:?}",
                row.semantic_version
            );
            // `SchemaVersionDescription` len 10..2048, `^[a-zA-Z0-9.,/ -]+$`.
            assert!(
                (10..=2048).contains(&row.description.chars().count())
                    && row
                        .description
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || ".,/ -".contains(c)),
                "case {case:?}: expected a modelled Description, got {:?}",
                row.description
            );
            // The namespace is the id's first segment, and the type is one of the two the
            // enum admits.
            assert!(
                row.schema_id
                    .starts_with(&format!("{}.", row.namespace)),
                "case {case:?}: expected an id in namespace {:?}, got {:?}",
                row.namespace,
                row.schema_id
            );
            assert!(
                [
                    SCHEMA_VERSION_TYPE_CAPABILITY,
                    SCHEMA_VERSION_TYPE_DEFINITION
                ]
                .contains(&row.schema_type),
                "case {case:?}: expected a modelled Type, got {:?}",
                row.schema_type
            );
            // One row per (type, id, version): a repeated row would make a read ambiguous.
            let same = published_of_type(row.schema_type)
                .filter(|other| {
                    other.schema_id == row.schema_id
                        && other.semantic_version == row.semantic_version
                })
                .count();
            assert_eq!(
                same, 1,
                "case {case:?}: expected exactly one row per type, id and version, got {same}"
            );
        }
    }
}
