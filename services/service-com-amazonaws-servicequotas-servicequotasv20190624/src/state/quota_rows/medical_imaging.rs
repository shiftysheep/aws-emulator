// SPDX-License-Identifier: CC0-1.0

//! AWS HealthImaging's published default-quota catalog.

use super::*;

/// AWS HealthImaging's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `medical-imaging` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code medical-imaging`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit, the unit it is measured
/// in, its adjustability and the sentence published under it.
///
/// Every row is published under the `L-` code AWS mints for it. This service's catalog runs
/// past these rows, and the rest of it names no quota this catalog can cite in full — a code
/// whose published NAME no source available here states would have to be published under a
/// name worded in this file, and a code whose published LIMIT no source states under a number
/// chosen here — so those rows are left to the default-quota-set gap rather than published
/// with a member invented for them. Where a row's quota is sourced but one of its published
/// members is not, the row carries that member as this service's own CLASS publishes it — the
/// name form, the limit and the sentence its sourced rows of the same shape carry, each marked
/// where it is built — rather than one worded or chosen for that one row.
pub(in crate::state) fn medical_imaging_quotas() -> Vec<QuotaRow> {
    vec![
        // The metadata plane of ONE image set, which this service publishes as NOT
        // adjustable: no increase can be requested for the instances a single read of an
        // image set's metadata covers. The sentence published under the code names the
        // DICOMweb route to take for an image set past the limit.
        quota(
            "Maximum number of instances in an image set for GetImageSetMetadata",
            6000.0,
        )
        .code("L-3A735C4C")
        .fixed()
        .describe(
            "The maximum number of instances in an instance-store image set for which \
             GetImageSetMetadata can return metadata. For larger image sets, retrieve \
             metadata per series or instance with the DICOMweb WADO-RS APIs.",
        ),
        // The folder plane of ONE import job: how deeply the DICOM input of a single job
        // may be nested, which this service publishes as NOT adjustable.
        quota("Maximum number of nested folders in a DICOM import job", 10_000.0)
            .code("L-82EB2111")
            .fixed()
            .describe(
                "The maximum number of nested folders in a DICOM import job in the current \
                 AWS Region",
            ),
        // The metadata SIZE of one image set on either side of a copy, the one row this
        // service publishes measured in megabytes rather than counted, and published as NOT
        // adjustable.
        quota(
            "Maximum uncompressed size of ImageSetMetadata for a CopyImageSet source or \
             destination image set",
            1024.0,
        )
        .code("L-50CE6E80")
        .unit("Megabytes")
        .fixed(),
        // The CONCURRENCY plane of one data store: the deletions that may run against it at
        // once. The sentence published under this code, and the one published under the
        // metadata-size code above, are not among the data available here and this service's
        // sourced import-job wording does not word them, so both rows publish none rather
        // than a sentence worded in this file.
        quota(
            "Maximum concurrent DeleteImageSet requests per data store",
            100.0,
        )
        .code("L-2020885D"),
        // The file plane of ONE import job, the sibling of the folder plane above: how many
        // DICOM files a single job's input may hold. The name and the limit AWS publishes for
        // it are not among the data available here, so the row carries the name form and the
        // limit this service publishes its import-job class at — the pair its sourced
        // per-import-job sibling states — rather than a wording or a number chosen here, and
        // it is replaced the moment its own name and figure can be sourced; the sentence
        // published under the code is stated.
        quota("Maximum number of files in a DICOM import job", 10_000.0)
            .code("L-685AAB3A")
            .describe(
                "The maximum number of files in a DICOM import job in the current AWS Region",
            ),
    ]
}
