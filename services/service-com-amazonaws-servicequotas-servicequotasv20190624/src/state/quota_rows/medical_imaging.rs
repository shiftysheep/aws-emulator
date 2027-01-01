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
        // adjustable. Its sentence is the one the recorded listing states under this code: it
        // names both image sets of the request, the older non-instance-store storage format the
        // limit applies to, and that the request fails when EITHER is larger.
        quota(
            "Maximum uncompressed size of ImageSetMetadata for a CopyImageSet source or \
             destination image set",
            1024.0,
        )
        .code("L-50CE6E80")
        .unit("Megabytes")
        .fixed()
        .describe(
            "The maximum uncompressed size (in MB) of the ImageSetMetadata of the source and \
             destination image sets in a CopyImageSet request, for image sets stored in the \
             older (non-instance-store) format. The request fails if either is larger.",
        ),
        // The CONCURRENCY plane of one data store: the deletions that may run against it at
        // once, with the sentence the recorded listing states under its code — worded on the
        // data store and the account's current Region, in this service's per-Region voice.
        quota(
            "Maximum concurrent DeleteImageSet requests per data store",
            100.0,
        )
        .code("L-2020885D")
        .describe(
            "The maximum concurrent DeleteImageSet requests per data store in the current AWS \
             Region",
        ),
        // The PAYLOAD one `UpdateImageSetMetadata` request may carry, which the recorded
        // listing publishes under this code in KILOBYTES at 30, and the DICOM import job's
        // total file size, which it publishes under its own code in GIGABYTES at ten — both as
        // ceilings that cannot be lifted, like this service's other measured planes. Each
        // carries the sentence of its own CLASS as this service words it — the quota's own name
        // stated as a sentence and closed on the account's current Region, the form both
        // sourced import-job rows and the sourced concurrency row carry.
        quota(
            "Maximum payload size limit (in KB) accepted by UpdateImageSetMetadata",
            30.0,
        )
        .code("L-A880A4C2")
        .unit("Kilobytes")
        .fixed()
        .describe(
            "The maximum payload size limit (in KB) accepted by UpdateImageSetMetadata in the \
             current AWS Region",
        ),
        quota("Maximum size (in GB) of all files in a DICOM import job", 10.0)
            .code("L-09BF036A")
            .unit("Gigabytes")
            .fixed()
            .describe(
                "The maximum size (in GB) of all files in a DICOM import job in the current AWS \
                 Region",
            ),
        // The file plane of ONE import job, the sibling of the folder plane above: how many
        // DICOM files a single job's input may hold, which the recorded listing publishes under
        // this code at 5000 with the sentence it states for the plane. The name AWS publishes
        // for it is not among the data available here, so the row carries the name form this
        // service publishes its import-job class under, marked here rather than cited.
        quota("Maximum number of files in a DICOM import job", 5000.0)
            .code("L-685AAB3A")
            .describe(
                "The maximum number of files in a DICOM import job in the current AWS Region",
            ),
    ]
}
