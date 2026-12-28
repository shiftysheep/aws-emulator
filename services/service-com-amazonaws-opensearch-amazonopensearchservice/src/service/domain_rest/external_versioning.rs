// SPDX-License-Identifier: CC0-1.0

//! EXTERNAL VERSIONING: the `_version` a write carries from the system that OWNS the document,
//! and the conflict a write that is not ahead of the stored version earns.
//!
//! The rule this module states:
//!
//! > a write naming `version_type=external` (or `external_gte`) is stored AT the `version` it
//! > carries rather than at the next number of the index's own count, and it is refused with
//! > `409` `version_conflict_engine_exception` where that version is not ahead of the version
//! > the index already holds — strictly ahead for `external`, ahead or equal for
//! > `external_gte`. A write to an id the index holds no document of takes the version it
//! > carries whatever that version is.
//!
//! That is what makes a write IDEMPOTENT against an upstream source of truth: a replicator
//! that carries the source's own revision number re-sends a record without moving the document
//! backwards, and a record it already applied is refused rather than re-applied.
//!
//! The same rule reads a single write's query string and a bulk action's own metadata, so a
//! document versioned on its own and one versioned inside a stream are stored and refused
//! alike.

use ::serde_json::Value;

use crate::state::Domain;

use super::request_validation::validation_refusal;
use super::{Creates, Refusal, Request, VERSION_CONFLICT_ENGINE_EXCEPTION};

/// The parameter naming WHICH versioning a write asks for, and the one naming the version it
/// carries.
const VERSION_TYPE: &str = "version_type";
const VERSION: &str = "version";

/// The version types the engine registers: the cluster's own numbering, the external one in
/// its two forms, and the one it no longer accepts.
const INTERNAL: &str = "internal";
const EXTERNAL: &str = "external";
const EXTERNAL_GT: &str = "external_gt";
const EXTERNAL_GTE: &str = "external_gte";
const FORCE: &str = "force";

/// The version a request that names NONE carries, as the engine's own version member holds it
/// (`Versions.MATCH_ANY`) — which is the value its validation quotes back when a version type
/// that requires one meets a request that named none.
const UNSET_VERSION: i64 = -3;

/// Which versioning one write asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Versioning {
    /// The cluster's own count: the write takes the next version of the document it replaces,
    /// and concurrency is controlled by the `if_seq_no`/`if_primary_term` pair instead.
    Internal,
    /// The version the CALLER carries, which the write is stored at.
    External {
        version: u64,
        /// Whether a version EQUAL to the stored one is still ahead enough to be taken, which
        /// is what `external_gte` asks for.
        inclusive: bool,
    },
}

impl Versioning {
    /// The versioning the query string of a single document write asks for.
    pub(super) fn requested(request: &Request<'_>, creates: Creates) -> Result<Self, Refusal> {
        Self::read(
            request.parameter(VERSION_TYPE).as_deref(),
            request.parameter(VERSION).as_deref(),
            creates,
        )
    }

    /// The versioning ONE bulk action's own metadata asks for. A metadata member is written as
    /// a JSON number or as the text of one, and both name the same version.
    pub(super) fn of_meta(meta: &Value, creates: Creates) -> Result<Self, Refusal> {
        let text = |name: &str| match meta.get(name) {
            Some(Value::String(written)) => Some(written.clone()),
            Some(Value::Number(written)) => Some(written.to_string()),
            _ => None,
        };
        Self::read(
            text(VERSION_TYPE).as_deref(),
            text(VERSION).as_deref(),
            creates,
        )
    }

    /// The ONE reading of a version type and a version, whichever form the request wrote them
    /// in.
    fn read(
        version_type: Option<&str>,
        version: Option<&str>,
        creates: Creates,
    ) -> Result<Self, Refusal> {
        let named = version_type.unwrap_or(INTERNAL);
        let version = match version {
            None => None,
            Some(written) => Some(written.trim().parse::<u64>().map_err(|_| {
                Refusal::of_illegal_argument(&format!(
                    "Failed to parse long parameter [{VERSION}] with value [{written}]"
                ))
            })?),
        };
        match named {
            INTERNAL => match version {
                // "internal versioning can not be used for optimistic concurrency control":
                // the cluster's own count is not a value a client may write against, and the
                // engine's own validation says what to use instead.
                Some(_) => Err(validation_refusal(&[format!(
                    "{INTERNAL} versioning can not be used for optimistic concurrency control. \
                     Please use `if_seq_no` and `if_primary_term` instead"
                )])),
                None => Ok(Self::Internal),
            },
            EXTERNAL | EXTERNAL_GT | EXTERNAL_GTE => {
                // A create may not be versioned externally: it is already the assertion that
                // the index holds no such document, so there is no stored version to be ahead
                // of.
                if creates == Creates::Only {
                    return Err(validation_refusal(&[format!(
                        "create operations only support {INTERNAL} versioning. use index instead"
                    )]));
                }
                let Some(version) = version else {
                    return Err(validation_refusal(&[format!(
                        "illegal version value [{UNSET_VERSION}] for version type [{}]",
                        named.to_uppercase()
                    )]));
                };
                Ok(Self::External {
                    version,
                    inclusive: named == EXTERNAL_GTE,
                })
            }
            // "version type [force] may no longer be used": the engine still names the type and
            // refuses every request that asks for it.
            FORCE => Err(validation_refusal(&[format!(
                "version type [{FORCE}] may no longer be used"
            )])),
            other => Err(Refusal::of_illegal_argument(&format!(
                "No version type match [{other}]"
            ))),
        }
    }

    /// The `_version` the write is STORED at, or `None` where the index's own count decides it.
    pub(super) fn stored(self) -> Option<u64> {
        match self {
            Self::Internal => None,
            Self::External { version, .. } => Some(version),
        }
    }

    /// Why this write may not be taken against a document the index holds at `held`, or `None`
    /// when it may.
    ///
    /// A write to an id the index holds no document of (`held` is `None`) is taken at whatever
    /// version it carries: there is nothing for it to be ahead of.
    pub(super) fn conflict(self, id: &str, held: Option<u64>) -> Option<Refusal> {
        let Self::External { version, inclusive } = self else {
            return None;
        };
        let held = held?;
        if version > held || (inclusive && version == held) {
            return None;
        }
        let ahead = if inclusive { "higher than" } else { "higher or equal to" };
        Some(Refusal::stated(
            409,
            VERSION_CONFLICT_ENGINE_EXCEPTION,
            &format!(
                "[{id}]: version conflict, current version [{held}] is {ahead} the one provided \
                 [{version}]"
            ),
        ))
    }
}

/// The `_version` the index `index_name` of `domain` holds the document `id` at, or `None`
/// where it holds no such document — which is also what a write that names no id at all is
/// compared against, since the cluster is about to mint one no document can be held under.
pub(super) fn held_version(
    domain: &Domain,
    index_name: &str,
    id: Option<&str>,
) -> Option<u64> {
    let id = id.filter(|id| !id.is_empty())?;
    Some(domain.indexes.get(index_name)?.documents.get(id)?.version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::serde_json::json;

    /// RULE: a write is stored at the external version it carries, and is refused where that
    /// version is not ahead of the stored one — strictly ahead for `external`, ahead or equal
    /// for `external_gte`.
    #[test]
    fn an_external_version_has_to_be_ahead_of_the_stored_one() {
        // (the case, the version type, the version carried, the stored version, whether it is
        // taken)
        let rows: [(&str, &str, u64, Option<u64>, bool); 10] = [
            ("the first write of a document", EXTERNAL, 5, None, true),
            ("a version above the stored one", EXTERNAL, 6, Some(5), true),
            ("a version far above it", EXTERNAL, 5_000, Some(5), true),
            ("the stored version again", EXTERNAL, 5, Some(5), false),
            ("a version below the stored one", EXTERNAL, 3, Some(5), false),
            ("version zero against a stored one", EXTERNAL, 0, Some(5), false),
            ("the first write, inclusive", EXTERNAL_GTE, 5, None, true),
            ("the stored version again, inclusive", EXTERNAL_GTE, 5, Some(5), true),
            ("a version above it, inclusive", EXTERNAL_GTE, 6, Some(5), true),
            ("a version below it, inclusive", EXTERNAL_GTE, 4, Some(5), false),
        ];
        for (case, version_type, version, held, taken) in rows {
            let versioning = Versioning::read(
                Some(version_type),
                Some(&version.to_string()),
                Creates::Upsert,
            )
            .unwrap_or_else(|refusal| {
                panic!("case {case:?}: expected the versioning to be read, got {refusal:?}")
            });
            assert_eq!(
                versioning.stored(),
                Some(version),
                "case {case:?}: expected the carried version to be the stored one"
            );
            let conflict = versioning.conflict("entry", held);
            assert_eq!(
                conflict.is_none(),
                taken,
                "case {case:?}: expected taken={taken}, got {conflict:?}"
            );
            if let (Some(conflict), Some(held)) = (conflict, held) {
                let ahead = if version_type == EXTERNAL_GTE {
                    "higher than"
                } else {
                    "higher or equal to"
                };
                let expected = format!(
                    "[entry]: version conflict, current version [{held}] is {ahead} the one \
                     provided [{version}]"
                );
                assert_eq!(
                    (conflict.status(), conflict.reason()),
                    (409, expected.as_str()),
                    "case {case:?}: expected the engine's conflict, got {conflict:?}"
                );
            }
        }
    }

    /// One row of the version-type table: the case, the type the request names, the version it
    /// carries, and the status a refusal of it carries where it is refused.
    type Named = (&'static str, Option<&'static str>, Option<&'static str>, Option<u16>);

    /// RULE: the cluster's own count is what a write that names no external version is stored
    /// at, and a version type the engine does not register — or one it no longer accepts — is
    /// refused rather than read as one it does.
    #[test]
    fn the_version_type_a_request_names_decides_how_it_is_read() {
        let rows: [Named; 7] = [
            ("no versioning at all", None, None, None),
            ("the cluster's own count, named", Some(INTERNAL), None, None),
            (
                "the cluster's own count with a version",
                Some(INTERNAL),
                Some("5"),
                Some(400),
            ),
            ("an external type with no version", Some(EXTERNAL), None, Some(400)),
            (
                "an external version that is not a number",
                Some(EXTERNAL),
                Some("five"),
                Some(400),
            ),
            ("the type the engine no longer takes", Some(FORCE), Some("5"), Some(400)),
            ("a type the engine does not register", Some("sideways"), Some("5"), Some(400)),
        ];
        for (case, version_type, version, refused) in rows {
            let read = Versioning::read(version_type, version, Creates::Upsert);
            match (&read, refused) {
                (Ok(versioning), None) => assert_eq!(
                    versioning.stored(),
                    None,
                    "case {case:?}: expected the index's own count to decide the version"
                ),
                (Err(refusal), Some(status)) => assert_eq!(
                    refusal.status(),
                    status,
                    "case {case:?}: expected {status}, got {refusal:?}"
                ),
                _ => panic!("case {case:?}: expected refused={refused:?}, got {read:?}"),
            }
        }
        // A `_create` asserts the document is not there at all, so it carries no external
        // version to be ahead of one.
        let refused = Versioning::read(Some(EXTERNAL), Some("5"), Creates::Only);
        assert!(
            refused.is_err(),
            "case \"an externally versioned create\": expected it refused, got {refused:?}"
        );
    }

    /// RULE: one bulk action's metadata names its versioning the same way a query string does,
    /// whether the version is written as a number or as the text of one.
    #[test]
    fn a_bulk_action_names_its_versioning_in_its_own_metadata() {
        // (the case, the metadata, the version it is stored at)
        let rows: [(&str, Value, Option<u64>); 4] = [
            ("metadata naming no versioning", json!({ "_id": "a" }), None),
            (
                "a version written as a number",
                json!({ "version_type": EXTERNAL, "version": 9 }),
                Some(9),
            ),
            (
                "a version written as text",
                json!({ "version_type": EXTERNAL, "version": "9" }),
                Some(9),
            ),
            (
                "an inclusive external version",
                json!({ "version_type": EXTERNAL_GTE, "version": 9 }),
                Some(9),
            ),
        ];
        for (case, meta, stored) in rows {
            let read = Versioning::of_meta(&meta, Creates::Upsert).unwrap_or_else(|refusal| {
                panic!("case {case:?}: expected the versioning to be read, got {refusal:?}")
            });
            assert_eq!(
                read.stored(),
                stored,
                "case {case:?}: expected it stored at {stored:?}, got {read:?}"
            );
        }
    }
}
