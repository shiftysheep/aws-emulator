// SPDX-License-Identifier: CC0-1.0

//! AWS HealthImaging's published default-quota catalog.

use super::*;

/// AWS HealthImaging's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `medical-imaging` service code (what
/// `aws service-quotas list-aws-default-service-quotas --service-code medical-imaging`
/// reports), and the recorded default-quota listing of that code for which `QuotaCode` each
/// quota is published under, the name AWS words it with, its limit and its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it. This service's catalog runs
/// far past these rows, and the rest of it names no quota this catalog can cite in full — a
/// code whose published NAME no source available here states would have to be published
/// under a name worded in this file, and a code whose published LIMIT no source states under
/// a number chosen here — so those rows are left to the default-quota-set gap rather than
/// published with a member invented for them. The sentence AWS publishes under each of the
/// codes below is likewise not among the data available here, and this service has no sourced
/// row whose class could word one, so these rows publish none.
pub(in crate::state) fn medical_imaging_quotas() -> Vec<QuotaRow> {
    vec![
        // The metadata plane of ONE image set, which this service publishes as NOT
        // adjustable: no increase can be requested for the instances a single read of an
        // image set's metadata covers.
        quota(
            "Maximum number of instances in an image set for GetImageSetMetadata",
            6000.0,
        )
        .code("L-3A735C4C")
        .fixed(),
        // The folder plane of ONE import job: how deeply the DICOM input of a single job
        // may be nested.
        quota("Maximum number of nested folders in a DICOM import job", 10_000.0)
            .code("L-82EB2111"),
    ]
}
