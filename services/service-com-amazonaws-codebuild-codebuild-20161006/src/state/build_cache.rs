// SPDX-License-Identifier: CC0-1.0

//! The CACHE one project carries from one of its builds into the next.
//!
//! # The rule this module implements
//!
//! A project whose cache is held in the account's object store carries the paths its
//! buildspec declares across builds: `ProjectCache$type` `S3` means "the build project
//! reads and writes from and to S3", `location` is "the Amazon S3 bucket name and prefix",
//! and the buildspec's `cache/paths` are "the locations … that CodeBuild uses to upload and
//! download the cache". So a build RESTORES those paths into its working tree before its
//! first command runs, and SAVES them again when it has run, which is what makes a file one
//! build cached readable by the next build of the same project.
//!
//! The cache is one object per cached scope AND per cache VERSION, because both are what AWS
//! says they are: "cacheNamespace … defines the scope of the cache. You can use this namespace
//! to share a cache across multiple projects", so a project with no namespace caches under its
//! own name and projects that share a namespace share the object; and the buildspec's
//! `cache/paths` are what the cache HOLDS, so a build that caches other paths is a different
//! cache version — it neither restores nor overwrites the cache of a build that declared other
//! paths, however much of the location the two share.
//! `InvalidateProjectCache` "[r]esets the cache for a project", so a build started after that
//! call restores nothing from a cache saved before it, however long the object stays in the
//! bucket.
//!
//! A cache the store does not serve is simply no cache: the build runs with what it has
//! rather than failing — nothing a cache does is part of what a build is asked to produce —
//! and the paths it then saves become the cache the next build restores.

use ::smithy_server_runtime::EmbeddedEmulator;

use super::source_archive;
use super::{ArtifactDeclaration, CACHE_TYPE_NO_CACHE};
use crate::ops::types::ProjectCache;

/// The `CacheType` whose cache is held in the account's object store: "S3: The build
/// project reads and writes from and to S3" (`ProjectCache$type`).
pub const CACHE_TYPE_S3: &str = "S3";

/// How many bytes of a cache object a build reads: the cache is written by this service,
/// and the ceiling on what is buffered to read it is still the emulator's, exactly as the
/// one on a build's source archive is.
const MAX_CACHE_BYTES: usize = 4 * 1024 * 1024;

/// The object one project's cache lives at: the bucket the cache's `location` names and
/// the key under it — `None` for a project whose cache is not held in the object store,
/// whose cache names no bucket, or whose buildspec declares no cached path at all.
///
/// The key is the prefix the location carries, then the scope the cache is shared at — the
/// `cacheNamespace` when the project declares one, and the project's own name otherwise — and
/// then the VERSION of the cache, which is what `declared` comes to ([`cache_version`]): the
/// cached paths are what the object holds, so a build that caches other paths reads and writes
/// another object. A build whose buildspec declares no cached path caches nothing, so it has
/// no object at all.
pub fn cache_object(
    cache: &ProjectCache,
    project_name: &str,
    declared: &[String],
) -> Option<(String, String)> {
    if cache.r#type != CACHE_TYPE_S3 {
        return None;
    }
    let version = cache_version(declared)?;
    let location = cache.location.as_deref()?.trim();
    let (bucket, prefix) = match location.split_once('/') {
        Some((bucket, prefix)) => (bucket.trim(), prefix.trim()),
        None => (location, ""),
    };
    if bucket.is_empty() {
        return None;
    }
    let scope = cache
        .cache_namespace
        .as_deref()
        .map(str::trim)
        .filter(|namespace| !namespace.is_empty())
        .unwrap_or(project_name);
    let key = [prefix, scope, version.as_str()]
        .iter()
        .map(|part| part.trim_matches('/'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<&str>>()
        .join("/");
    (!key.is_empty()).then(|| (bucket.to_string(), key))
}

/// The VERSION the cached paths `declared` come to — `None` when they name no path at all,
/// which is a build that caches nothing.
///
/// What a cache object holds is the paths the buildspec declared, so the paths are part of
/// WHICH object it is: two builds that declare the same paths share one cache and two that
/// declare different paths do not. The version is derived from the declared SET rather than
/// from the order it was written in — a buildspec that lists the same paths in another order
/// declares the same cache — and is a digest, so it is one path segment of fixed length
/// whatever the paths are.
fn cache_version(declared: &[String]) -> Option<String> {
    let mut paths: Vec<&str> = declared
        .iter()
        .map(|path| path.trim())
        .filter(|path| !path.is_empty())
        .collect();
    paths.sort_unstable();
    paths.dedup();
    if paths.is_empty() {
        return None;
    }
    use ::sha2::Digest;
    let digest = ::hex::encode(::sha2::Sha256::digest(paths.join("\n")));
    Some(digest.chars().take(CACHE_VERSION_CHARACTERS).collect())
}

/// How many characters of the digest of the declared paths the cache version is written from.
///
/// CHOSEN: the version only has to tell one declared set of paths from another, so it is a
/// short prefix of the digest rather than the whole of it — wide enough that two different
/// sets do not collide, short enough to read in a key.
const CACHE_VERSION_CHARACTERS: usize = 16;

/// Whether `cache` is a cache at all — a project that configures none reports the type
/// that means no cache is used ([`CACHE_TYPE_NO_CACHE`]).
pub fn is_configured(cache: &ProjectCache) -> bool {
    cache.r#type != CACHE_TYPE_NO_CACHE
}

/// Restore one project's cached paths out of the object store, as the files to seed the
/// build's working tree with.
///
/// `declared` is the `cache/paths` the build's own buildspec declares, which is the cache
/// VERSION this build reads ([`cache_object`]): a build that declares other paths than the
/// build that saved restores nothing of that build's cache.
///
/// Empty for every answer that is not the store serving a cache object it wrote: there was
/// no cache to restore, so the build runs with what it has.
pub async fn restore(
    callback: &EmbeddedEmulator,
    region: &str,
    cache: &ProjectCache,
    project_name: &str,
    declared: &[String],
) -> Vec<(String, String)> {
    let Some((bucket, key)) = cache_object(cache, project_name, declared) else {
        return Vec::new();
    };
    let read = ::service_common::s3_object_read::read_object(
        callback,
        region,
        &bucket,
        &key,
        None,
        MAX_CACHE_BYTES,
    )
    .await;
    match read {
        ::service_common::s3_object_read::ObjectRead::Served(bytes) => {
            source_archive::unpacked(&bytes).unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

/// Save the paths `declared` names out of `produced` as this project's cache, answering
/// whether the store took it.
///
/// A project whose buildspec declares no cached path caches nothing: there is no object to
/// write, which is answered as nothing saved rather than as a failure.
pub async fn save(
    callback: &EmbeddedEmulator,
    region: &str,
    cache: &ProjectCache,
    project_name: &str,
    declared: &[String],
    produced: &[(String, String)],
) -> bool {
    let Some((bucket, key)) = cache_object(cache, project_name, declared) else {
        return false;
    };
    // The cached paths are selected the way a declared artifact's files are: the same
    // patterns, matched against the same working tree.
    let cached = super::artifact_upload::declared_files(
        &ArtifactDeclaration {
            files: declared.to_vec(),
            ..ArtifactDeclaration::default()
        },
        produced,
    );
    if cached.is_empty() {
        return false;
    }
    let Some(archive) = source_archive::packed(&cached) else {
        return false;
    };
    let put = ::service_common::s3_client::s3_client(callback, region)
        .put_object()
        .bucket(&bucket)
        .key(&key)
        .body(::aws_sdk_s3::primitives::ByteStream::from(archive))
        .send()
        .await;
    match put {
        Ok(_) => true,
        Err(error) => {
            ::tracing::warn!(
                %bucket,
                %key,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a build's cache object was not taken by the emulator's Amazon S3"
            );
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cache as a row describes it.
    fn cache(kind: &str, location: Option<&str>, namespace: Option<&str>) -> ProjectCache {
        ProjectCache {
            r#type: kind.to_string(),
            location: location.map(str::to_string),
            modes: None,
            cache_namespace: namespace.map(str::to_string),
        }
    }

    /// RULE: a project's cache object is the prefix its location names, the scope the cache
    /// is shared at — the declared namespace, or the project's own name — and the version the
    /// declared cached paths come to, so two builds that declare the same paths share one
    /// object and two that declare different paths do not.
    ///
    /// The rows differ along what the rule generalises over: whether the location carries a
    /// prefix, whether a namespace is declared, the cache types that name no object, which
    /// paths the buildspec declared, and the order it declared them in.
    #[test]
    fn a_cache_object_is_the_location_the_scope_and_the_declared_paths() {
        /// One row: the case, the cache, the declared cached paths, and the bucket and key
        /// prefix it resolves to — the key up to the version segment, which the assertions
        /// below read off the resolution itself.
        type Row = (
            &'static str,
            ProjectCache,
            Vec<&'static str>,
            Option<(&'static str, &'static str)>,
        );
        let paths = |declared: &[&'static str]| declared.to_vec();
        let rows: Vec<Row> = vec![
            (
                "a bucket and a prefix",
                cache(CACHE_TYPE_S3, Some("cache-bucket/caches"), None),
                paths(&["node_modules/**/*"]),
                Some(("cache-bucket", "caches/a-project")),
            ),
            (
                "the bucket alone",
                cache(CACHE_TYPE_S3, Some("cache-bucket"), None),
                paths(&["node_modules/**/*"]),
                Some(("cache-bucket", "a-project")),
            ),
            (
                "a namespace shared across projects",
                cache(CACHE_TYPE_S3, Some("cache-bucket/caches"), Some("shared")),
                paths(&["node_modules/**/*"]),
                Some(("cache-bucket", "caches/shared")),
            ),
            (
                "a cache held by the build host instead",
                cache("LOCAL", Some("cache-bucket"), None),
                paths(&["node_modules/**/*"]),
                None,
            ),
            (
                "no cache at all",
                cache(CACHE_TYPE_NO_CACHE, None, None),
                paths(&["node_modules/**/*"]),
                None,
            ),
            (
                "a cache in the store that names no bucket",
                cache(CACHE_TYPE_S3, None, None),
                paths(&["node_modules/**/*"]),
                None,
            ),
            (
                "a buildspec declaring no cached path",
                cache(CACHE_TYPE_S3, Some("cache-bucket"), None),
                paths(&[]),
                None,
            ),
            (
                "a buildspec whose only declared path is blank",
                cache(CACHE_TYPE_S3, Some("cache-bucket"), None),
                paths(&["  "]),
                None,
            ),
        ];
        for (case, cache, declared, expected) in rows {
            let declared: Vec<String> = declared.into_iter().map(str::to_string).collect();
            let object = cache_object(&cache, "a-project", &declared);
            let read = object.as_ref().map(|(bucket, key)| {
                let (prefix, _) = key
                    .rsplit_once('/')
                    .unwrap_or((key.as_str(), ""));
                (bucket.as_str(), prefix.to_string())
            });
            let read = read
                .as_ref()
                .map(|(bucket, prefix)| (*bucket, prefix.as_str()));
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }

        // The VERSION itself: the same declared set is one cache whatever order it was
        // written in, and another set is another cache under the same location and scope.
        let cache = cache(CACHE_TYPE_S3, Some("cache-bucket/caches"), None);
        let object = |declared: &[&str]| {
            let declared: Vec<String> = declared.iter().map(|path| (*path).to_string()).collect();
            cache_object(&cache, "a-project", &declared).map(|(_, key)| key)
        };
        // (case, one declared set, another, whether the two are one cache)
        let rows: Vec<(&str, Vec<&str>, Vec<&str>, bool)> = vec![
            (
                "the same paths in another order",
                vec!["build/**/*", "node_modules/**/*"],
                vec!["node_modules/**/*", "build/**/*"],
                true,
            ),
            (
                "the same path declared twice",
                vec!["node_modules/**/*"],
                vec!["node_modules/**/*", "node_modules/**/*"],
                true,
            ),
            (
                "another path beside the first",
                vec!["node_modules/**/*"],
                vec!["node_modules/**/*", "other/**/*"],
                false,
            ),
            (
                "a different path entirely",
                vec!["node_modules/**/*"],
                vec!["vendor/**/*"],
                false,
            ),
        ];
        for (case, left, right, same) in rows {
            let (first, second) = (object(&left), object(&right));
            assert_eq!(
                first == second,
                same,
                "case {case:?}: expected the two declarations to {} one cache object, got \
                 {first:?} and {second:?}",
                if same { "be" } else { "not be" }
            );
        }
    }
}
