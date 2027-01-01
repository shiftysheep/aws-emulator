// SPDX-License-Identifier: CC0-1.0

//! The parameter-name grammar, and the sentences a name outside it is refused with.
//!
//! One statement of the rules `PutParameter`'s `Name` doc lists, so every call addressed to
//! a parameter reads the same grammar off the same place: the characters a name may carry,
//! the hierarchy it has to name, the depth the tree allows, and the PREFIXES Parameter Store
//! keeps for itself.
//!
//! ## The reserved prefixes, and the two refusals they earn
//!
//! "A parameter name can't be prefixed with "aws" or "ssm" (case-insensitive)"
//! ([`RESERVED_NAME_PREFIXES`]), and what a name carrying one earns turns on what the name
//! ADDRESSES rather than on which member carried it:
//!
//! * a name that states a HIERARCHY under a reserved first level addresses the reserved
//!   hierarchy, which is nobody's to write — an authorization refusal carrying
//!   [`reserved_name_denial_message`], the same sentence a call addressed to the `/aws`
//!   hierarchy AWS publishes nothing under already earns
//!   ([`super::public_parameters::reserved_name_refusal_message`]);
//! * a name that states a single level carrying a reserved prefix addresses nothing at all:
//!   it simply breaks the naming policy, which is a request-validation refusal carrying
//!   [`reserved_name_prefix_message`].
//!
//! A READ is held to the narrower half of that rule ([`READ_RESERVED_NAME_PREFIXES`]): the
//! `aws` hierarchy is the one AWS publishes its own parameters in and a read RESOLVES names
//! there ([`super::public_parameters`]), so the prefix a read may not carry is the one
//! nothing is published under — and such a name is refused before the store is consulted
//! ([`read_reserved_name_refusal`]), because no store could hold it and a caller told the
//! parameter is missing would go on to create it.

use super::*;

/// The characters a parameter name may carry: "Parameter names can include only the
/// following symbols and letters: a-zA-Z0-9_.-" plus the `/` hierarchy separator
/// (`PutParameter`'s `Name` doc).
pub(super) fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-' | '/')
}

/// The prefixes a parameter name may not start with: "A parameter name can't be
/// prefixed with "aws" or "ssm" (case-insensitive)" (`PutParameter`'s `Name` doc).
pub const RESERVED_NAME_PREFIXES: &[&str] = &["aws", "ssm"];

/// The prefixes a name a READ addresses may not start with.
///
/// The narrower half of [`RESERVED_NAME_PREFIXES`]: a read resolves the hierarchy AWS
/// publishes its own parameters in ([`super::public_parameters::PUBLISHED_ROOT`]), including
/// the hierarchy another service's secrets are served through, so the reserved prefix a read
/// is held to is the one no name is published under. What a read of a name carrying it earns
/// is [`read_reserved_name_prefix_message`].
pub const READ_RESERVED_NAME_PREFIXES: &[&str] = &["ssm"];

/// The store key for a parameter name: the name without its leading `/`.
///
/// A hierarchical name must carry the leading separator and a top-level one may
/// ("For parameters in a hierarchy, you must include a leading forward slash
/// character (/) when you create or reference a parameter"), so dropping it is what
/// makes `MyParameter` and `/MyParameter` the one parameter they are, while
/// `/Dev/DBServer` keeps its whole path.
pub fn canonical_name(name: &str) -> &str {
    name.strip_prefix('/').unwrap_or(name)
}

/// The name a request carries, with the spaces rule applied, or the reason it is
/// refused.
///
/// "Parameter names can't contain spaces. The service removes any spaces specified for
/// the beginning or end of a parameter name. If the specified name for a parameter
/// contains spaces between characters, the request fails with a `ValidationException`
/// error" (`PutParameter`'s `Name` doc; `GetParameter`'s own doc repeats it). So the
/// name is trimmed, and a trimmed name that still carries whitespace is refused with a
/// message naming the member and the constraint.
pub fn trimmed_name(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    if trimmed.chars().any(char::is_whitespace) {
        return Err(format!(
            "Name '{name}' contains spaces between characters: a parameter name can't contain spaces"
        ));
    }
    Ok(trimmed)
}

/// Whether the FIRST hierarchy level of `name` begins with one of `prefixes`, compared
/// case-insensitively — the one reading of the reserved-prefix rule for this service.
///
/// The first level is what the rule is about: a reserved prefix deeper in the name is a level
/// of somebody's own hierarchy, not an address in Parameter Store's own. Either spelling of
/// the name is taken (with or without its leading `/`), and the head is compared without
/// lower-casing a copy of it, so matching allocates nothing; `str::get` answers `None` for a
/// head that is not on a character boundary, so a multi-byte leading character is simply no
/// match.
pub fn carries_reserved_prefix(name: &str, prefixes: &[&str]) -> bool {
    let first_level = canonical_name(name).split('/').next().unwrap_or_default();
    prefixes.iter().any(|prefix| {
        first_level
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    })
}

/// The clause every reserved-prefix refusal opens with: the prefixes a name may not carry,
/// spelled from the listing that states them so the sentence cannot drift from the rule.
///
/// Each prefix reaches the client in double quotes, and the clause names neither the rejected
/// value nor which of the prefixes the name carried.
fn reserved_prefix_clause(prefixes: &[&str]) -> String {
    format!(
        "Parameter name: can't be prefixed with {} (case-insensitive).",
        prefixes
            .iter()
            .map(|prefix| format!("\"{prefix}\""))
            .collect::<Vec<_>>()
            .join(" or ")
    )
}

/// What a WRITE of a single-level name carrying one of [`RESERVED_NAME_PREFIXES`] is refused
/// with.
///
/// RECORDED BEHAVIOUR: wholly fixed text — it names neither the value that was rejected nor
/// which of the reserved prefixes matched, because what it has to say is the rule, which
/// neither of those adds to.
pub fn reserved_name_prefix_message() -> String {
    reserved_prefix_clause(RESERVED_NAME_PREFIXES)
}

/// What a READ addressed to a name carrying one of [`READ_RESERVED_NAME_PREFIXES`] is refused
/// with.
///
/// RECORDED BEHAVIOUR: the same opening clause, over the prefixes a read is held to, followed
/// by the grammar a name that is formed as a PATH has to satisfy — all of it fixed text, with
/// nothing of the request in it.
pub fn read_reserved_name_prefix_message() -> String {
    format!(
        "{} If formed as a path, it can consist of sub-paths divided by slash symbol; each \
         sub-path can be formed as a mix of letters, numbers and the following 3 symbols .-_",
        reserved_prefix_clause(READ_RESERVED_NAME_PREFIXES)
    )
}

/// Why a READ addressed to `name` may not resolve it at all, or `None` when the name is one a
/// read may address.
///
/// Asked BEFORE the store is consulted, so a name no parameter could ever carry is refused as
/// the unusable name it is rather than reported as a parameter that does not exist — the
/// difference between a caller fixing the name and a caller creating the parameter, which
/// `PutParameter` then refuses too.
pub fn read_reserved_name_refusal(name: &str) -> Option<String> {
    carries_reserved_prefix(name, READ_RESERVED_NAME_PREFIXES)
        .then(read_reserved_name_prefix_message)
}

/// Why a name is not one `PutParameter` accepts. Each variant maps to the modelled
/// error that reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameRejection {
    /// The name is not shaped like a parameter name:
    /// `ParameterPatternMismatchException`.
    Pattern(String),
    /// The name is not a parameter name at ALL — it ends in the hierarchy separator, so
    /// its last level has no name in it, or it names a hierarchy without naming the
    /// hierarchy's own root — so it is refused as a malformed request value rather than as
    /// a name that fails one of the naming constraints: `ValidationException`.
    Malformed(String),
    /// The name states a single level carrying one of [`RESERVED_NAME_PREFIXES`], so it
    /// addresses nothing and breaks the naming policy: `ValidationException`.
    Reserved(String),
    /// The name ADDRESSES the reserved hierarchy — its first level carries one of
    /// [`RESERVED_NAME_PREFIXES`] and the name states levels under it — which is not the
    /// account's to write at all, so the refusal is an authorization one:
    /// `AccessDeniedException`.
    Denied(String),
    /// The name is nested deeper than Parameter Store allows:
    /// `HierarchyLevelLimitExceededException`.
    Depth(String),
}

/// Why `name` is not a parameter name this service accepts, or `None` when it is.
///
/// Every rule here is one of the naming constraints `PutParameter`'s `Name` doc lists;
/// the modelled `PSParameterName` carries only a length, so none of them is refused by
/// the boundary walk.
pub fn name_rejection(name: &str) -> Option<NameRejection> {
    if name.starts_with(ARN_PREFIX) {
        return Some(NameRejection::Pattern(format!(
            "Name '{name}' is an ARN: you can't enter the Amazon Resource Name (ARN) for a \
             parameter, only the parameter name itself"
        )));
    }
    let path = canonical_name(name);
    if path.is_empty() {
        return Some(NameRejection::Pattern(
            "Name carries no parameter name at all".to_string(),
        ));
    }
    if let Some(bad) = path.chars().find(|c| !is_name_char(*c)) {
        return Some(NameRejection::Pattern(format!(
            "Name '{name}' carries '{bad}': parameter names can include only the symbols and \
             letters a-zA-Z0-9_.- and the / hierarchy separator"
        )));
    }
    // A name that ends in the separator names a last level with no name in it, which is
    // not a parameter name at all: it is refused as a malformed request value, before any
    // of the naming constraints is read off it.
    if path.ends_with('/') {
        return Some(NameRejection::Malformed(
            TRAILING_SEPARATOR_MESSAGE.to_string(),
        ));
    }
    if path.split('/').any(str::is_empty) {
        return Some(NameRejection::Pattern(format!(
            "Name '{name}' carries an empty hierarchy level"
        )));
    }
    // The reserved prefixes are read off the name BEFORE the hierarchy rule below, because
    // what is wrong with such a name is whose address it is rather than how it is spelled: a
    // name under a reserved first level addresses Parameter Store's own hierarchy whether or
    // not it names that hierarchy from the root.
    if carries_reserved_prefix(name, RESERVED_NAME_PREFIXES) {
        return Some(if path.contains('/') {
            NameRejection::Denied(reserved_name_denial_message(name))
        } else {
            NameRejection::Reserved(reserved_name_prefix_message())
        });
    }
    // The hierarchy rule: a name below the top level must name the hierarchy it lives in,
    // by the leading separator, or it is not the fully qualified name a parameter is
    // addressed by at all — so `Dev/DBServer` is a malformed request value rather than a
    // name that broke one of the naming constraints.
    if path.contains('/') && !name.starts_with('/') {
        return Some(NameRejection::Malformed(
            UNQUALIFIED_NAME_MESSAGE.to_string(),
        ));
    }
    // The levels are the hierarchy the name hangs in, which is the name without its leaf
    // ([`MAX_HIERARCHY_LEVELS`]), so a top-level name is at depth zero and a name of
    // `MAX_HIERARCHY_LEVELS` levels plus a leaf is still accepted.
    let levels = path.split('/').count().saturating_sub(1);
    if levels > MAX_HIERARCHY_LEVELS {
        return Some(NameRejection::Depth(hierarchy_depth_message()));
    }
    None
}

/// What a call addressed to a reserved name AWS publishes nothing under is refused with.
///
/// The sentence names the reserved name the request addressed, canonically (the spelling the
/// parameter's ARN carries after its `parameter/` prefix). It is NOT
/// [`RESTRICTED_PARAMETER_MESSAGE`], which a call addressed to a name in a hierarchy AWS
/// really publishes in is refused with: which of the two a refusal carries is decided by
/// where in the reserved hierarchy the name lies
/// ([`public_parameters::reserved_name_refusal_message`]), not by which call asked.
pub fn reserved_name_denial_message(name: &str) -> String {
    format!(
        "No access to reserved parameter name: {}.",
        canonical_name(name)
    )
}

/// What a name that ENDS in the hierarchy separator is refused with.
///
/// Wholly fixed text stating the mistake and nothing of the request: the level after the
/// final separator has no name in it, so the value names no parameter at all.
pub const TRAILING_SEPARATOR_MESSAGE: &str = "Parameter name must not end with slash.";

/// What a hierarchical name that does not name the hierarchy it lives in is refused with:
/// the name is not the "fully qualified name" a parameter is addressed by ("The fully
/// qualified name includes the complete hierarchy of the parameter path and name. For
/// parameters in a hierarchy, you must include a leading forward slash character (/)",
/// `PutParameter`'s `Name` doc), so the value names no parameter at all.
///
/// Wholly fixed text stating what the name must be, with nothing of the request in it.
pub const UNQUALIFIED_NAME_MESSAGE: &str = "Parameter name must be a fully qualified name.";

/// What a name nested deeper than Parameter Store allows is refused with.
///
/// Wholly fixed text carrying the published depth and nothing of the request: what the
/// refusal has to say is the limit the tree has ([`MAX_HIERARCHY_LEVELS`]), which neither
/// the rejected name nor its own depth adds to.
pub fn hierarchy_depth_message() -> String {
    format!("Depth of the tree cannot exceed {MAX_HIERARCHY_LEVELS}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a name whose first hierarchy level carries a reserved prefix is refused, and
    /// which refusal it earns follows from whether the name states a hierarchy under that
    /// level — an authorization refusal when it does, a naming-policy one when it does not.
    ///
    /// The rows differ along what the rule generalises over: which reserved prefix the level
    /// carries, its casing, whether the prefix is the whole level or only its head, whether
    /// the name states a hierarchy, and whether it names that hierarchy from the root.
    #[test]
    fn a_reserved_first_level_is_denied_as_a_path_and_refused_as_a_name() {
        // (case, the name, the rejection it earns)
        let rows: Vec<(&str, &str, Option<NameRejection>)> = vec![
            (
                "a reserved prefix as the whole single-level name",
                "ssm",
                Some(NameRejection::Reserved(reserved_name_prefix_message())),
            ),
            (
                "a single level whose head is the aws prefix",
                "awsconfig",
                Some(NameRejection::Reserved(reserved_name_prefix_message())),
            ),
            (
                "a single level whose head is the ssm prefix, mixed case",
                "SsMconfig",
                Some(NameRejection::Reserved(reserved_name_prefix_message())),
            ),
            (
                "a hierarchy under a reserved first level, unqualified",
                "awsconfig/leaf",
                Some(NameRejection::Denied(reserved_name_denial_message(
                    "awsconfig/leaf",
                ))),
            ),
            (
                "a hierarchy under a reserved first level, fully qualified",
                "/ssm/leaf",
                Some(NameRejection::Denied(reserved_name_denial_message(
                    "/ssm/leaf",
                ))),
            ),
            (
                "a hierarchy whose first level only ENDS in a reserved prefix",
                "/configaws/leaf",
                None,
            ),
            (
                "a reserved prefix on a level that is not the first",
                "/config/awsleaf",
                None,
            ),
        ];
        for (case, name, expected) in rows {
            let actual = name_rejection(name);
            assert_eq!(
                actual, expected,
                "case {case:?} ({name}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a read is held to the prefixes nothing is published under, so the hierarchy AWS
    /// publishes in stays readable while an `ssm`-prefixed name is refused outright.
    #[test]
    fn a_read_is_refused_only_for_the_prefix_nothing_is_published_under() {
        // (case, the name, whether a read of it is refused)
        let rows: &[(&str, &str, bool)] = &[
            ("an ssm-prefixed single level", "ssmconfig", true),
            ("an ssm-prefixed hierarchy", "/ssm/leaf", true),
            ("the ssm prefix in upper case", "/SSM/leaf", true),
            ("the published hierarchy", "/aws/service/ami", false),
            ("an aws-prefixed single level", "awsconfig", false),
            ("a name of the account's own", "/Dev/DBServer", false),
        ];
        for (case, name, refused) in rows {
            let actual = read_reserved_name_refusal(name);
            assert_eq!(
                actual.is_some(),
                *refused,
                "case {case:?} ({name}): expected refused={refused}, got {actual:?}"
            );
        }
        // The sentence is the fixed one, naming the prefix a read may not carry and nothing
        // of the request.
        let message = read_reserved_name_refusal("ssmconfig").unwrap_or_default();
        assert!(
            message.starts_with(r#"Parameter name: can't be prefixed with "ssm" "#)
                && !message.contains("config"),
            "the read refusal states the rule and quotes no name back, got {message:?}"
        );
    }
}
