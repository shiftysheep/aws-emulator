// SPDX-License-Identifier: CC0-1.0

//! WHERE a report group's raw results are exported, as the service resolves it.
//!
//! # The rule this module implements
//!
//! A report group states the export destination it is configured with, and the members
//! CodeBuild supplies rather than the client are stated with the value the destination is
//! actually configured with — the same resolution a project's output artifacts
//! ([`super::effective_artifacts`]) and its log destination
//! ([`super::effective_s3_logs_config`]) go through, performed when the record is
//! PERSISTED so every later read reports the destination a report run would be exported
//! to.
//!
//! `S3ReportExportConfig$bucketOwner` is "The Amazon Web Services account identifier of the
//! owner of the Amazon S3 bucket", and the bucket a request names without naming an owner
//! is a bucket of the account that is configuring it: that is the one owner the service
//! has for it, and a client reading the member to build a cross-account bucket policy needs
//! it stated rather than null.
//!
//! `S3ReportExportConfig$packaging` documents the form the raw data takes when the request
//! names none ([`DEFAULT_REPORT_PACKAGING`]), and `$encryptionKey` is the key that raw data
//! is encrypted under, which CodeBuild resolves to the managed Amazon S3 key of the caller's
//! account and Region when the request names none
//! ([`super::default_encryption_key`] — the same resolution a project's `encryptionKey`
//! goes through). A client reading a report group back to learn where and how its reports
//! are exported needs both stated rather than null.
//!
//! # What the EXPORT itself puts there
//!
//! A configured destination is where the raw data of every run of that group really goes: "S3:
//! The report results are exported to an S3 bucket", so the build that produced the run writes
//! the result files its `reports` section declared into that bucket, under the key the
//! destination composes for that run ([`report_raw_export`]) — one object per file for the
//! packaging that creates "the raw data in the output bucket", and one archive for the
//! packaging that creates "a ZIP file with the raw data in the output bucket". A group that
//! exports nowhere has nothing written for it, and a run whose declared files held nothing has
//! nothing to write.
//!
//! That write is made by the build, AS the build: it is the object store's own write action,
//! so it is authorized against the permissions in force on the project's service role before
//! anything is put anywhere — the one decision every object a build writes goes through
//! ([`super::artifact_upload::withheld_object_writes`]) — and raw data the documents in force
//! withhold is raw data the store would refuse, so nothing of the export is written and the
//! phase that puts a build's output reports the refusal. It is also SIGNED as that role, with
//! the session CodeBuild assumed it in for the build
//! ([`super::artifact_upload::upload_client`]), so the store decides the write against the
//! export bucket's own policy as a write by the build's role rather than by anybody else.

use ::smithy_server_runtime::EmbeddedEmulator;

use super::artifact_upload::{self, UploadIdentity};
use super::source_archive;
use super::ClaimedRun;
use crate::ops::types::{PhaseContext, ReportExportConfig, S3ReportExportConfig};

/// The `ReportPackagingType` a report group's raw data is packaged as when its destination
/// names none.
///
/// AWS documents the default on the member itself (`S3ReportExportConfig$packaging`):
/// "NONE: CodeBuild creates the raw data in the output bucket. This is the default if
/// packaging is not specified."
pub const DEFAULT_REPORT_PACKAGING: &str = "NONE";

/// `destination` as the SERVICE resolves it, for a destination configured in `region`: the
/// owner of the export bucket stated as the account that configured it when the request
/// named none, the packaging it defaults to ([`DEFAULT_REPORT_PACKAGING`]), and the key the
/// raw data is encrypted under — the account's managed Amazon S3 key
/// ([`super::default_encryption_key`]) when the request named none.
#[must_use]
pub fn effective_s3_report_export_config(
    mut destination: S3ReportExportConfig,
    region: &str,
) -> S3ReportExportConfig {
    destination.bucket_owner = Some(
        destination
            .bucket_owner
            .filter(|owner| !owner.is_empty())
            .unwrap_or_else(|| ::emulator_server::emulator_account_id().to_string()),
    );
    destination.packaging = Some(
        destination
            .packaging
            .unwrap_or_else(|| DEFAULT_REPORT_PACKAGING.to_string()),
    );
    destination.encryption_key = Some(
        destination
            .encryption_key
            .filter(|key| !key.is_empty())
            .unwrap_or_else(|| super::default_encryption_key(region)),
    );
    destination
}

/// `config` as the SERVICE resolves it: the export destination with every member CodeBuild
/// supplies rather than the client stated ([`effective_s3_report_export_config`]).
///
/// Called wherever a report group's export configuration is persisted —
/// `CreateReportGroup` and `UpdateReportGroup` — so the resolution happens on the write.
/// A configuration that names no `s3Destination` describes no bucket, so there is no
/// owner, packaging or key to state for it.
///
/// `region` is the request's own (see [`super::request_region`]): the managed key an absent
/// `encryptionKey` resolves to is an ARN in the caller's Region and account.
#[must_use]
pub fn effective_report_export_config(
    mut config: ReportExportConfig,
    region: &str,
) -> ReportExportConfig {
    config.s3_destination = config
        .s3_destination
        .map(|destination| effective_s3_report_export_config(destination, region));
    config
}

/// The `ReportPackagingType` that puts a run's whole raw data in ONE object: "ZIP: CodeBuild
/// creates a ZIP file with the raw data in the output bucket"
/// (`S3ReportExportConfig$packaging`). The other value creates the raw data itself in the
/// bucket, which is a folder of the result files ([`DEFAULT_REPORT_PACKAGING`]).
const REPORT_PACKAGING_ZIP: &str = "ZIP";

/// The raw data of ONE report run as it is EXPORTED: the bucket and key the objects go to, how
/// they are sealed there, and the result files that go into them.
#[derive(Debug, Clone)]
pub struct ReportRawExport {
    /// The bucket the group's destination names.
    pub bucket: String,
    /// The key the raw data of this run is exported under: the folder the result files go in
    /// for the packaging that creates the raw data itself, and the archive object for the
    /// packaging that creates a ZIP file.
    pub key: String,
    /// Whether the whole raw data goes into ONE archive object.
    pub zipped: bool,
    /// The key every object of the export is encrypted under — `None` for a destination that
    /// opted out of encryption, whose objects are written naming none and so take the
    /// bucket's own default.
    pub sealed_under: Option<String>,
    /// The result files the run was read from, each as the path the section stores it under
    /// and the document it holds.
    pub files: Vec<(String, String)>,
}

/// The KMS key the objects of one export are SEALED under — `None` for a destination that
/// opted OUT of encryption, and for one that names no key at all.
///
/// `S3ReportExportConfig$encryptionDisabled` is "a boolean value that specifies if the results
/// of a report are encrypted", so a destination that does not set it has its raw data
/// encrypted ([`super::DEFAULT_ENCRYPTION_DISABLED`], the same opt-out a build's artifacts
/// carry), under the `encryptionKey` the destination was configured with — which is the
/// account's managed Amazon S3 key when the request named none
/// ([`effective_s3_report_export_config`]).
fn sealing_key(destination: &S3ReportExportConfig) -> Option<String> {
    if destination
        .encryption_disabled
        .unwrap_or(super::DEFAULT_ENCRYPTION_DISABLED)
    {
        return None;
    }
    destination
        .encryption_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_string)
}

/// Where the raw data of ONE run of the group `group_name` goes, as `config` configures that
/// group — `None` when it goes nowhere.
///
/// Nowhere is every configuration that names no bucket to export to: a group whose export
/// configuration type exports nothing, one that names no destination or no bucket in it, and a
/// run whose declared files held nothing to export.
///
/// The key is composed of what identifies the raw data in the bucket: the destination's own
/// `path` ("the path to the exported report's raw data results"), then the group the run
/// belongs to and the kind of report it is, then the run itself — the group and the run's own
/// identifier, which is what tells two runs of one group apart — and finally the raw data of
/// that run. A destination naming no path exports under the bucket's own root, the way every
/// other key this service composes leaves an empty part out ([`artifact_upload::joined`]).
#[must_use]
pub fn report_raw_export(
    config: Option<&ReportExportConfig>,
    group_name: &str,
    report_type: &str,
    report_id: &str,
    files: &[(String, String)],
) -> Option<ReportRawExport> {
    let config = config?;
    if config.export_config_type.as_deref() != Some(super::REPORT_EXPORT_TYPE_S3) {
        return None;
    }
    let destination = config.s3_destination.as_ref()?;
    let bucket = destination
        .bucket
        .as_deref()
        .map(str::trim)
        .filter(|bucket| !bucket.is_empty())?;
    if files.is_empty() {
        return None;
    }
    let run = format!("{group_name}-{report_id}");
    let raw_data = format!("{group_name}-raw");
    Some(ReportRawExport {
        bucket: bucket.to_string(),
        key: artifact_upload::joined(&[
            destination.path.as_deref().unwrap_or_default(),
            group_name,
            report_type,
            &run,
            &raw_data,
        ]),
        zipped: destination.packaging.as_deref() == Some(REPORT_PACKAGING_ZIP),
        sealed_under: sealing_key(destination),
        files: files.to_vec(),
    })
}

/// What the report runs `runs` have to EXPORT, for the build `claimed` that produced them.
///
/// One export per run whose group is configured to export its raw data, keyed by the run's own
/// identifier — the one the report the build is about to record will carry
/// ([`super::report_uuid`], derived from the same build, group, position and instant), so a
/// client that reads a report back finds its raw data where the report's own export
/// configuration says it is.
///
/// Reads the store and writes nothing: the group each run belongs to is the one the account
/// HOLDS ([`super::build_reports::held_group_of`]), and a group the build itself creates for a
/// run was configured by nobody and so exports nowhere.
#[must_use]
pub fn report_exports(
    state: &super::ComAmazonawsCodebuildCodebuild20161006State,
    claimed: &ClaimedRun,
    runs: &[super::ReportRun],
) -> Vec<ReportRawExport> {
    let mut exports = Vec::new();
    for (sequence, run) in runs.iter().enumerate() {
        let Some(group) =
            super::build_reports::held_group_of(state, run, &claimed.project_name)
        else {
            continue;
        };
        let report_id = super::report_uuid(
            &claimed.id,
            &group.name,
            i64::try_from(sequence).unwrap_or_default(),
            claimed.due_millis,
        );
        if let Some(export) = report_raw_export(
            group.export_config.as_ref(),
            &group.name,
            run.report_type,
            &report_id,
            &run.raw_files,
        ) {
            exports.push(export);
        }
    }
    exports
}

/// Put the raw data `export` describes in its bucket, through this emulator's own object
/// store, and answer what the phase that puts a build's output reports about it — `None` for
/// an export that is at its destination.
///
/// `identity` is as WHOM the build exports it — the role it runs as and the session it acts in
/// — and every object of the export is authorized against the permissions in force on that
/// role BEFORE the first of them is written
/// ([`artifact_upload::withheld_object_writes`]): raw data those documents withhold is raw data
/// the store would refuse, so nothing of the export is written and the phase reports that
/// refusal. `None` for a build that names no role, which withholds nothing.
pub async fn export_raw_data(
    callback: &EmbeddedEmulator,
    region: &str,
    export: &ReportRawExport,
    identity: Option<&UploadIdentity>,
) -> Option<PhaseContext> {
    // The objects this export is made of: the single archive for the packaging that creates a
    // ZIP file, and one object per result file for the packaging that creates the raw data
    // itself, each under the folder the key names.
    let objects: Vec<(String, Vec<u8>)> = if export.zipped {
        let Some(archive) = source_archive::packed(&export.files) else {
            return Some(artifact_upload::client_error(
                &artifact_upload::not_uploaded_message(&export.key),
            ));
        };
        vec![(export.key.clone(), archive)]
    } else {
        export
            .files
            .iter()
            .map(|(path, contents)| {
                (
                    artifact_upload::joined(&[&export.key, path]),
                    contents.as_bytes().to_vec(),
                )
            })
            .collect()
    };
    // WHETHER the build may put the raw data there at all is decided before the first object
    // is written, so an export the permissions in force withhold leaves the bucket exactly as
    // it was rather than half of this run's raw data.
    if let Some(identity) = identity {
        let keys: Vec<&str> = objects.iter().map(|(key, _)| key.as_str()).collect();
        if let Some(context) = artifact_upload::withheld_object_writes(
            callback,
            region,
            &export.bucket,
            &keys,
            identity,
        )
        .await
        {
            return Some(context);
        }
    }
    let client = artifact_upload::upload_client(callback, region, identity);
    for (key, bytes) in &objects {
        let mut writing = client
            .put_object()
            .bucket(&export.bucket)
            .key(key)
            .body(::aws_sdk_s3::primitives::ByteStream::from(bytes.clone()));
        // The raw data is SEALED under the key its destination states, the reference
        // travelling as the destination states it and the store resolving it to the key the
        // object records — the way a build's artifact objects are sealed.
        if let Some(key_reference) = export.sealed_under.as_deref() {
            writing = writing
                .server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::AwsKms)
                .ssekms_key_id(key_reference);
        }
        if let Err(error) = writing.send().await {
            ::tracing::warn!(
                bucket = %export.bucket,
                %key,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a report run's exported raw data was not taken by the emulator's Amazon S3"
            );
            return Some(artifact_upload::client_error(
                &artifact_upload::not_uploaded_message(key),
            ));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the owner of the export bucket is stated for every configuration that names a
    /// bucket — the account that configured it when the request named no owner, and the
    /// owner the request named otherwise.
    ///
    /// The rows differ along what the rule generalises over: whether the request names an
    /// owner, whether it names an empty one, and whether it names a destination at all.
    #[test]
    fn the_export_destination_states_the_owner_of_its_bucket() {
        let account = ::emulator_server::emulator_account_id().to_string();
        let destination = |owner: Option<&str>| S3ReportExportConfig {
            bucket: Some("report-bucket".to_string()),
            bucket_owner: owner.map(str::to_string),
            path: None,
            packaging: None,
            encryption_key: None,
            encryption_disabled: None,
        };
        let region = "us-west-2";
        // (case, the configured destination, the owner the resolution states)
        let rows: Vec<(&str, Option<S3ReportExportConfig>, Option<String>)> = vec![
            ("a bucket with no owner named", Some(destination(None)), Some(account.clone())),
            (
                "a bucket whose owner is named as the empty string",
                Some(destination(Some(""))),
                Some(account.clone()),
            ),
            (
                "a bucket owned by another account",
                Some(destination(Some("210987654321"))),
                Some("210987654321".to_string()),
            ),
            ("no destination at all", None, None),
        ];
        for (case, configured, expected) in rows {
            let resolved = effective_report_export_config(
                ReportExportConfig {
                    export_config_type: Some(super::super::REPORT_EXPORT_TYPE_S3.to_string()),
                    s3_destination: configured,
                },
                region,
            );
            let owner = resolved
                .s3_destination
                .as_ref()
                .and_then(|destination| destination.bucket_owner.clone());
            assert_eq!(
                owner, expected,
                "case {case:?}: expected the bucket owner {expected:?}, got {owner:?}"
            );
        }
    }

    /// RULE: the packaging the raw data is written in and the key it is encrypted under are
    /// stated for every configuration that names a destination — the configured value when
    /// the request named one, and otherwise the documented default packaging
    /// ([`DEFAULT_REPORT_PACKAGING`]) and the account's managed Amazon S3 key in the Region
    /// the destination was configured in.
    ///
    /// The rows differ along what the rule generalises over: each `ReportPackagingType`
    /// value (`smithy_query(query="shape",shape="ReportPackagingType")`: ZIP | NONE), a
    /// customer-named key, an empty key, the members left out, and the Region the
    /// resolution runs in.
    #[test]
    fn the_export_destination_states_its_packaging_and_its_encryption_key() {
        let destination = |packaging: Option<&str>, key: Option<&str>| S3ReportExportConfig {
            bucket: Some("report-bucket".to_string()),
            bucket_owner: None,
            path: None,
            packaging: packaging.map(str::to_string),
            encryption_key: key.map(str::to_string),
            encryption_disabled: None,
        };
        let managed = |region: &str| super::super::default_encryption_key(region);
        // (case, region, the configured destination, the packaging and key stated)
        let rows: Vec<(&str, &str, S3ReportExportConfig, &str, String)> = vec![
            (
                "neither packaging nor key named",
                "us-west-2",
                destination(None, None),
                "NONE",
                managed("us-west-2"),
            ),
            (
                "zip packaging, no key named",
                "eu-west-1",
                destination(Some("ZIP"), None),
                "ZIP",
                managed("eu-west-1"),
            ),
            (
                "packaging named as the default, a customer key",
                "ap-southeast-2",
                destination(Some("NONE"), Some("alias/reports")),
                "NONE",
                "alias/reports".to_string(),
            ),
            (
                "a key named as the empty string",
                "us-east-1",
                destination(Some("ZIP"), Some("")),
                "ZIP",
                managed("us-east-1"),
            ),
        ];
        for (case, region, configured, packaging, key) in rows {
            let resolved = effective_report_export_config(
                ReportExportConfig {
                    export_config_type: Some(super::super::REPORT_EXPORT_TYPE_S3.to_string()),
                    s3_destination: Some(configured),
                },
                region,
            );
            let stated = resolved
                .s3_destination
                .expect("a configuration naming a destination resolves to one");
            assert_eq!(
                stated.packaging.as_deref(),
                Some(packaging),
                "case {case:?}: expected the packaging {packaging:?}, got {:?}",
                stated.packaging
            );
            assert_eq!(
                stated.encryption_key.as_deref(),
                Some(key.as_str()),
                "case {case:?}: expected the encryption key {key:?}, got {:?}",
                stated.encryption_key
            );
        }
    }

    /// RULE: the raw data of a report run goes to the destination its group is configured
    /// with, under the key that destination composes — its own `path`, the group, the kind of
    /// report, the run and the raw data of it — in the packaging it states and sealed with the
    /// key it names; a configuration that names no destination to write to exports nothing.
    ///
    /// The rows differ along what the rule generalises over: each `ReportPackagingType` value
    /// and the absent member that defaults to one of them, whether the destination states a
    /// path, whether it opts out of encryption, whether it names a key at all, each reason
    /// there is nowhere to write (the type that exports nothing, no destination, no bucket)
    /// and the run whose declared files held nothing.
    #[test]
    fn a_runs_raw_data_is_exported_under_the_key_its_destination_composes() {
        let destination = |path: Option<&str>, packaging: Option<&str>, key: Option<&str>,
                           disabled: Option<bool>| S3ReportExportConfig {
            bucket: Some("results".to_string()),
            bucket_owner: None,
            path: path.map(str::to_string),
            packaging: packaging.map(str::to_string),
            encryption_key: key.map(str::to_string),
            encryption_disabled: disabled,
        };
        let s3 = |destination: Option<S3ReportExportConfig>| ReportExportConfig {
            export_config_type: Some(super::super::REPORT_EXPORT_TYPE_S3.to_string()),
            s3_destination: destination,
        };
        let key_arn = "arn:aws:kms:us-west-2:000000000000:key/9b0cb8a6-0d11-4a4a-9f4f-1d34d2a1f3c7";
        let files = [("unit.xml".to_string(), "<testsuite/>".to_string())];
        // What one row expects: the key the raw data lands under, whether the whole of it goes
        // into one archive, and the key every object of it is sealed under — `None` for a
        // configuration that exports nowhere at all.
        type Expected<'a> = Option<(&'a str, bool, Option<&'a str>)>;
        // One row: the case, the configuration, the files the run was read from, and what the
        // export that configuration states comes to.
        type ExportRow<'a> = (
            &'a str,
            ReportExportConfig,
            &'a [(String, String)],
            Expected<'a>,
        );
        let rows: Vec<ExportRow<'_>> = vec![
            (
                "the raw data itself, under a path, sealed with the destination's key",
                s3(Some(destination(Some("raw"), Some("NONE"), Some(key_arn), None))),
                &files,
                Some(("raw/group/TEST/group-run/group-raw", false, Some(key_arn))),
            ),
            (
                "no packaging stated, which is the documented default",
                s3(Some(destination(Some("raw"), None, Some(key_arn), None))),
                &files,
                Some(("raw/group/TEST/group-run/group-raw", false, Some(key_arn))),
            ),
            (
                "no path stated, so the raw data lands under the bucket's own root",
                s3(Some(destination(None, Some("NONE"), Some(key_arn), None))),
                &files,
                Some(("group/TEST/group-run/group-raw", false, Some(key_arn))),
            ),
            (
                "a ZIP archive of the raw data",
                s3(Some(destination(Some("raw"), Some("ZIP"), Some(key_arn), None))),
                &files,
                Some(("raw/group/TEST/group-run/group-raw", true, Some(key_arn))),
            ),
            (
                "a destination that opts out of encryption",
                s3(Some(destination(
                    Some("raw"),
                    Some("NONE"),
                    Some(key_arn),
                    Some(true),
                ))),
                &files,
                Some(("raw/group/TEST/group-run/group-raw", false, None)),
            ),
            (
                "a destination that names no key at all",
                s3(Some(destination(Some("raw"), Some("NONE"), None, None))),
                &files,
                Some(("raw/group/TEST/group-run/group-raw", false, None)),
            ),
            (
                "a configuration that exports nothing",
                ReportExportConfig {
                    // The other value of `ReportExportConfigType`
                    // (`smithy_query(query="shape",shape="ReportExportConfigType")`: S3 |
                    // NO_EXPORT), which names no destination to write to.
                    export_config_type: Some("NO_EXPORT".to_string()),
                    s3_destination: Some(destination(Some("raw"), Some("NONE"), None, None)),
                },
                &files,
                None,
            ),
            ("a configuration naming no destination", s3(None), &files, None),
            (
                "a destination naming no bucket",
                s3(Some(S3ReportExportConfig {
                    bucket: Some(String::new()),
                    ..destination(Some("raw"), Some("NONE"), None, None)
                })),
                &files,
                None,
            ),
            (
                "a run whose declared files held nothing",
                s3(Some(destination(Some("raw"), Some("NONE"), Some(key_arn), None))),
                &[],
                None,
            ),
        ];
        for (case, config, files, expected) in rows {
            let export = report_raw_export(Some(&config), "group", "TEST", "run", files);
            match (export, expected) {
                (Some(export), Some((key, zipped, sealed))) => {
                    assert_eq!(
                        (
                            export.bucket.as_str(),
                            export.key.as_str(),
                            export.zipped,
                            export.sealed_under.as_deref(),
                        ),
                        ("results", key, zipped, sealed),
                        "case {case:?}: expected the raw data at {key:?} (zipped {zipped}) \
                         sealed under {sealed:?}"
                    );
                    assert_eq!(
                        export.files.as_slice(),
                        files,
                        "case {case:?}: the export carries the files the run was read from"
                    );
                }
                (None, None) => {}
                (export, expected) => panic!(
                    "case {case:?}: expected {expected:?}, got {:?}",
                    export.map(|export| (export.key, export.zipped, export.sealed_under))
                ),
            }
        }
    }
}
