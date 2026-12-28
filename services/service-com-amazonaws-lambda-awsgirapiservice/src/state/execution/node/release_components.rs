// SPDX-License-Identifier: CC0-1.0

//! What a managed `nodejs*` runtime reports about the COMPONENTS its Node build is made of —
//! the engine, the event loop, the TLS library, the compression library and the locale data —
//! which is what `process.versions` carries beside the Node release itself.
//!
//! A Node build is not one version: `process.versions` is a map from each component the build
//! links to the release of that component, and ordinary library code reads it — a package that
//! branches on the ABI number (`modules`), one that refuses a TLS library older than a release
//! it needs (`openssl`), one that reads the Unicode release behind the locale data (`icu`,
//! `unicode`, `cldr`). On a managed runtime the components are decided by the NODE RELEASE LINE
//! the function's `Runtime` names, because that line is one published Node build, so they are
//! held here per line rather than guessed from this host.
//!
//! Only a line this emulator holds the listing of is reported: a `Runtime` identifier naming a
//! line with no listing here reports the Node release alone, rather than another line's
//! components under its name.
//!
//! Source: the component versions each Node release line publishes for itself
//! (`process.versions` of that line's releases, as the Node project lists them).

/// One Node release line's components, in the order `process.versions` carries them.
///
/// The names are the keys a Node build publishes, and the values that line's releases: the
/// engine (`v8`), the event loop (`uv`), the TLS library (`openssl`), the compression library
/// (`zlib`), the native-addon ABI (`modules`) and addon API (`napi`), and the locale data the
/// build's `Intl` stands on (`icu`, `unicode`, `cldr`) with the time-zone database beside it
/// (`tz`).
type Components = &'static [(&'static str, &'static str)];

/// Every release line this emulator holds a component listing for, by the MAJOR version the
/// `Runtime` identifier states.
const RELEASE_LINES: &[(&str, Components)] = &[
    (
        "18",
        &[
            ("v8", "10.2.154.26"),
            ("uv", "1.44.2"),
            ("zlib", "1.2.13.1-motley"),
            ("openssl", "3.0.15"),
            ("modules", "108"),
            ("napi", "9"),
            ("icu", "73.2"),
            ("unicode", "15.0"),
            ("cldr", "43.1"),
            ("tz", "2023c"),
        ],
    ),
    (
        "20",
        &[
            ("v8", "11.3.244.8"),
            ("uv", "1.46.0"),
            ("zlib", "1.2.13.1-motley"),
            ("openssl", "3.0.13"),
            ("modules", "115"),
            ("napi", "9"),
            ("icu", "74.2"),
            ("unicode", "15.1"),
            ("cldr", "44.1"),
            ("tz", "2023d"),
        ],
    ),
    (
        "22",
        &[
            ("v8", "12.4.254.21"),
            ("uv", "1.48.0"),
            ("zlib", "1.3.0.1-motley"),
            ("openssl", "3.0.15"),
            ("modules", "127"),
            ("napi", "9"),
            ("icu", "75.1"),
            ("unicode", "15.1"),
            ("cldr", "45"),
            ("tz", "2024a"),
        ],
    ),
    (
        "24",
        &[
            ("v8", "13.6.233.10"),
            ("uv", "1.51.0"),
            ("zlib", "1.3.0.1-motley"),
            ("openssl", "3.5.2"),
            ("modules", "137"),
            ("napi", "10"),
            ("icu", "77.1"),
            ("unicode", "16.0"),
            ("cldr", "47"),
            ("tz", "2025a"),
        ],
    ),
];

/// The components the release line whose major version is `major` publishes, in the order
/// `process.versions` carries them; empty for a line this emulator holds no listing for.
#[must_use]
pub(super) fn components_of(major: &str) -> Components {
    RELEASE_LINES
        .iter()
        .find(|(line, _)| *line == major)
        .map_or(&[][..], |(_, components)| *components)
}

/// Those components as the document the runtime input carries them in.
#[must_use]
pub(super) fn components_document(major: &str) -> ::serde_json::Value {
    let mut held = ::serde_json::Map::new();
    for (name, version) in components_of(major) {
        held.insert(
            (*name).to_string(),
            ::serde_json::Value::String((*version).to_string()),
        );
    }
    ::serde_json::Value::Object(held)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every line this emulator holds a listing for reports the components a Node build
    /// publishes — the engine, the event loop, the TLS library and the ABI among them — and a
    /// line it holds no listing for reports none at all rather than another line's.
    #[test]
    fn a_held_release_line_reports_its_own_components() {
        for (major, _) in RELEASE_LINES {
            let held = components_of(major);
            for owed in ["v8", "uv", "openssl", "zlib", "modules", "icu"] {
                assert!(
                    held.iter().any(|(name, _)| *name == owed),
                    "case {major:?}: expected a version for {owed:?}, got {held:?}"
                );
            }
            for (name, version) in held {
                assert!(
                    !version.is_empty(),
                    "case {major:?}: {name:?} must carry a version, got an empty one"
                );
            }
        }
    }

    /// A line with no listing reports nothing, so no component of another line is reported
    /// under its name.
    #[test]
    fn a_line_with_no_listing_reports_no_component() {
        for major in ["", "4", "6", "8", "10", "12", "14", "16", "99"] {
            assert!(
                components_of(major).is_empty(),
                "case {major:?}: this emulator holds no listing for that line, so it must \
                 report no component, got {:?}",
                components_of(major)
            );
        }
    }
}
