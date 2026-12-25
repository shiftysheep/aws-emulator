// SPDX-License-Identifier: CC0-1.0

//! The one rule of this service that is answered BEFORE the model's own bounds: whether the
//! secondary source VERSIONS a request states pair with the secondary sources it states.
//!
//! # The rule, and why it is answered here
//!
//! A `secondarySourceVersions` entry names the secondary source it is the version of, and no two
//! entries may name the same one
//! (`crate::state::secondary_source_version_pairing_violation` states both rules and their
//! sentences), and CodeBuild judges that pairing before it counts the entries: a request whose
//! versions do not pair with its sources is refused for the pairing even when the list also
//! carries more entries than the model lets it hold (`ProjectSecondarySourceVersions`,
//! `@length(0..12)`). The emulator's constraint walk runs before any handler, so a request over
//! that bound would otherwise be answered with the shared envelope's clause about the bound and
//! never reach the handler that states the rule.
//!
//! So the seam that WORDS such a refusal asks the rule as well ([`sentence`]) — the same
//! `crate::state` rule the handlers ask, stated once there — and the sentence it returns is the
//! whole answer wherever the walk's own violations carry no sentence of CodeBuild's own
//! (`super::refusal::message_quoting`).
//!
//! # What it is asked of, and what it is not
//!
//! Only the request that CREATES a project ([`CREATE_PROJECT_INPUT`]): there the sources the
//! versions pair against are the ones the request itself names, so the whole configuration is in
//! hand before any state is read. An UPDATE merges the request onto the stored project and a
//! START resolves its overrides against it, so the sources in force there are the stored
//! project's — which this seam cannot read — and both are left to their handlers, which ask the
//! same rule with the project in hand.
//!
//! The identifiers come from the request as the framework's own deserializer read it
//! (`service_common::validation::submitted_request_leaves`), so every protocol this service
//! speaks is read the same way and nothing here parses a body. That read is the bounded one the
//! quoted clauses are taken from: a request past its bounds yields fewer leaves, where this
//! layer states nothing and the shared envelope stands.

use ::aws_smithy_schema::Schema;

/// The sentence the source configuration `leaves` state earns, when they state one CodeBuild
/// refuses — or `None`, which is every other request, including every input but the one that
/// creates a project.
pub(super) fn sentence(input: &'static Schema, leaves: &[(String, String)]) -> Option<&'static str>
{
    if input.shape_id().shape_name() != CREATE_PROJECT_INPUT {
        return None;
    }
    let sources = identifiers(leaves, SECONDARY_SOURCES_MEMBER);
    let versions = identifiers(leaves, SECONDARY_SOURCE_VERSIONS_MEMBER);
    crate::state::secondary_source_version_pairing_violation(&versions, &sources)
}

/// The identifiers the elements of the list at `list` carry, in request order.
///
/// A leaf of ONE element of that list: the list member, the element's position, the step into
/// the element and the member naming it, which is how the framework spells the path of a member
/// of a list's element (`service_common::validation::element_member_path`). Anything else —
/// another member of the same element, a member of another list, the list itself — is not an
/// identifier of this list.
fn identifiers<'l>(leaves: &'l [(String, String)], list: &str) -> Vec<&'l str> {
    leaves
        .iter()
        .filter(|(path, _)| names_an_element_identifier(path, list))
        .map(|(_, identifier)| identifier.as_str())
        .collect()
}

/// Whether `path` is the identifier of one element of the list at `list`.
fn names_an_element_identifier(path: &str, list: &str) -> bool {
    let mut segments = path.split('.');
    let member = segments.next() == Some(list);
    // The element's position, which the walk counts from one, and the step into the element.
    let element = segments
        .next()
        .is_some_and(|position| position.parse::<usize>().is_ok())
        && segments.next() == Some(COLLECTION_STEP);
    member && element && segments.next() == Some(SOURCE_IDENTIFIER_MEMBER) && segments.next().is_none()
}

/// The input shape the model gives the operation that CREATES a build project — the one request
/// whose own members state the whole source configuration the versions are paired against.
const CREATE_PROJECT_INPUT: &str = "CreateProjectInput";

/// The member a request carries a project's secondary SOURCES on, as the model names it.
const SECONDARY_SOURCES_MEMBER: &str = "secondarySources";

/// The member a request carries the VERSIONS of those sources on, as the model names it.
const SECONDARY_SOURCE_VERSIONS_MEMBER: &str = "secondarySourceVersions";

/// The member of either structure that carries the identifier of the source, as the model names
/// it (`smithy_query(query="shape", shape="ProjectSource,ProjectSourceVersion")`).
const SOURCE_IDENTIFIER_MEMBER: &str = "sourceIdentifier";

/// The segment a validation path puts between a collection and its element, as
/// `aws_smithy_schema_server::constraints::path` spells it.
const COLLECTION_STEP: &str = "member";

#[cfg(test)]
mod tests {
    use super::*;

    /// One leaf of a request: the path the framework spells it at, and the value it carried.
    fn leaf(path: &str, value: &str) -> (String, String) {
        (path.to_string(), value.to_string())
    }

    /// The leaves of a request naming `sources` as its secondary sources and `versions` as the
    /// sources its secondary source versions are of, spelled as the framework spells them.
    fn leaves(sources: &[&str], versions: &[&str]) -> Vec<(String, String)> {
        let mut collected: Vec<(String, String)> = Vec::new();
        for (position, identifier) in sources.iter().enumerate() {
            collected.push(leaf(
                &::service_common::validation::element_member_path(
                    SECONDARY_SOURCES_MEMBER,
                    position,
                    SOURCE_IDENTIFIER_MEMBER,
                ),
                identifier,
            ));
        }
        for (position, identifier) in versions.iter().enumerate() {
            collected.push(leaf(
                &::service_common::validation::element_member_path(
                    SECONDARY_SOURCE_VERSIONS_MEMBER,
                    position,
                    SOURCE_IDENTIFIER_MEMBER,
                ),
                identifier,
            ));
            collected.push(leaf(
                &::service_common::validation::element_member_path(
                    SECONDARY_SOURCE_VERSIONS_MEMBER,
                    position,
                    "sourceVersion",
                ),
                "rev",
            ));
        }
        collected
    }

    /// RULE: on the request that creates a project, a secondary source version naming a source
    /// the request does not name, and two versions naming one source, are refused with the
    /// service's own sentence for each, however many versions the request carries; a
    /// configuration whose versions all pair, and every other input, state nothing here.
    ///
    /// The rows differ along what the rule generalises over: how many sources and versions the
    /// request names, WHICH version is unpaired or repeated, a request naming versions and no
    /// sources at all, and the counts the model's own bound on the list would refuse.
    #[test]
    fn a_version_naming_no_source_of_the_request_is_refused() {
        // (case, the sources named, the sources the versions name, the sentence expected)
        /// One row: the case, the sources the request names, the sources its versions name, and
        /// the sentence expected.
        type Row = (
            &'static str,
            &'static [&'static str],
            &'static [&'static str],
            Option<&'static str>,
        );
        let unpaired = Some(crate::state::SECONDARY_SOURCE_VERSION_UNPAIRED_MESSAGE);
        let duplicate = Some(crate::state::DUPLICATE_SECONDARY_SOURCE_VERSION_MESSAGE);
        let rows: [Row; 11] = [
            ("neither sources nor versions", &[], &[], None),
            ("sources and no versions", &["part01"], &[], None),
            ("one version of the one source", &["part01"], &["part01"], None),
            ("a version of no source at all", &[], &["part01"], unpaired),
            (
                "versions of every source named",
                &["part01", "part02"],
                &["part02", "part01"],
                None,
            ),
            (
                "one version of a source not named",
                &["part01", "part02"],
                &["part01", "part03"],
                unpaired,
            ),
            (
                "two versions of one source, adjacent",
                &["part01", "part02"],
                &["part01", "part01"],
                duplicate,
            ),
            (
                "two versions of one source, apart",
                &["part01", "part02"],
                &["part01", "part02", "part01"],
                duplicate,
            ),
            // A list over the bound the model puts on it: the pairing is what CodeBuild states,
            // so the rule answers it here rather than leaving it to the bound.
            (
                "thirteen versions, no sources",
                &[],
                &[
                    "part01", "part02", "part03", "part04", "part05", "part06", "part07",
                    "part08", "part09", "part10", "part11", "part12", "part13",
                ],
                unpaired,
            ),
            (
                "thirteen versions of twelve sources",
                &[
                    "part01", "part02", "part03", "part04", "part05", "part06", "part07",
                    "part08", "part09", "part10", "part11", "part12",
                ],
                &[
                    "part01", "part02", "part03", "part04", "part05", "part06", "part07",
                    "part08", "part09", "part10", "part11", "part12", "part01",
                ],
                duplicate,
            ),
            (
                "twelve versions, each of a source named",
                &[
                    "part01", "part02", "part03", "part04", "part05", "part06", "part07",
                    "part08", "part09", "part10", "part11", "part12",
                ],
                &[
                    "part01", "part02", "part03", "part04", "part05", "part06", "part07",
                    "part08", "part09", "part10", "part11", "part12",
                ],
                None,
            ),
        ];
        for (case, sources, versions, expected) in rows {
            let collected = leaves(sources, versions);
            let stated = sentence(crate::ops::types::CREATE_PROJECT_INPUT_SCHEMA, &collected);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            // Another input states nothing here: the sources its versions pair against are the
            // stored project's, which this seam cannot read.
            assert_eq!(
                sentence(crate::ops::types::UPDATE_PROJECT_INPUT_SCHEMA, &collected),
                None,
                "case {case:?}: only the create states its whole configuration"
            );
        }
    }

    /// RULE: an identifier is read from the path of ONE element of the list it belongs to, and no
    /// other leaf of a request is read as one.
    #[test]
    fn only_an_elements_identifier_is_read_as_one() {
        // (case, the path, whether it is an identifier of the secondary sources)
        let rows: [(&str, &str, bool); 7] = [
            (
                "an element's identifier",
                "secondarySources.1.member.sourceIdentifier",
                true,
            ),
            (
                "another member of the same element",
                "secondarySources.1.member.location",
                false,
            ),
            (
                "an identifier of the versions",
                "secondarySourceVersions.1.member.sourceIdentifier",
                false,
            ),
            ("the list member itself", "secondarySources", false),
            (
                "a member nested deeper",
                "secondarySources.1.member.auth.resource",
                false,
            ),
            (
                "a step that names no position",
                "secondarySources.first.member.sourceIdentifier",
                false,
            ),
            (
                "the identifier of the primary source",
                "source.sourceIdentifier",
                false,
            ),
        ];
        for (case, path, expected) in rows {
            let read = names_an_element_identifier(path, SECONDARY_SOURCES_MEMBER);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected}, got {read}"
            );
        }
    }
}
