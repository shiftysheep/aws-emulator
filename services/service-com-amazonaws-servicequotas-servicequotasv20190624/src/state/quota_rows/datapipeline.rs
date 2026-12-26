// SPDX-License-Identifier: CC0-1.0

//! AWS Data Pipeline's published default-quota catalog.

use super::*;

/// One UTF-8 BYTE-SIZE plane of a pipeline definition: how many UTF-8 bytes one part of a
/// definition may hold.
///
/// Every member of such a row but the part's own name and the scope its sentence qualifies
/// the part with is the same across the class — the
/// count is unitless (the measure is stated in the quota's own name, so the listing
/// reports no byte unit), the quota is published as NOT adjustable, the name is
/// `Number of UTF8 bytes per <part>` and the sentence is the one this service publishes for
/// the class, which states the maximum around that same part — so one constructor fills it
/// and two rows of the class cannot drift apart.
///
/// `scope` is the qualifier the published sentence closes the part with, parenthesised and
/// ready to follow it, and empty for a row whose sentence qualifies the part with nothing:
/// the part a sentence measures can be wider than the part its name states, and the
/// qualifier is what says so.
///
/// SOURCE: the recorded default-quota listing of this service code, which states that name
/// and that sentence for every row of the class, with the part and that qualifier the only
/// things differing between them.
fn utf8_bytes_plane(code: &str, part: &str, scope: &str, bytes: f64) -> QuotaRow {
    quota(format!("Number of UTF8 bytes per {part}"), bytes)
        .code(code)
        .fixed()
        .describe(&format!(
            "The maximum number of UTF8 bytes per {part}{scope}."
        ))
}

/// AWS Data Pipeline's published default-quota catalog.
///
/// SOURCE: the recorded default-quota listing of the `datapipeline` service code, which
/// states the `QuotaCode` each quota is published under, the name AWS words it with, the
/// sentence AWS publishes for it where that listing states one, its limit, its unit and
/// its adjustability.
///
/// Every row is published under the `L-` code AWS mints for it, with the members that
/// listing states for it — the `Period` of the one plane this service publishes as a RATE
/// included, since without it a client cannot tell a rate from a plain count. A row whose
/// own published sentence that listing does not state carries the sentence of its own
/// CLASS as this service words that class. The other quotas that listing carries — the
/// ones under a code whose published name and limit no source available here states — are
/// left to the default-quota-set gap rather than published under a guessed fact, the way
/// [`super::access_analyzer_quotas`] leaves the rest of that service's catalog.
pub(in crate::state) fn datapipeline_quotas() -> Vec<QuotaRow> {
    vec![
        // The FIELD-size planes of a pipeline definition, counted in UTF-8 bytes: one per
        // part of a definition the service publishes a size for, both built by the one
        // class constructor.
        utf8_bytes_plane("L-F1DEF7D4", "field", "", 10_240.0),
        utf8_bytes_plane("L-064F8D6F", "field name or identifier", "", 256.0),
        // The ACTIVE-INSTANCE plane of one pipeline object, which AWS publishes as
        // adjustable — the one row of this service published that way — with the counted
        // sentence that names the per-object plane.
        quota("Number of active instances per object", 5.0)
            .code("L-38666D85")
            .describe("The maximum number of active instances per object."),
        // The PIPELINE plane of the account: how many pipelines a caller may create, which
        // AWS publishes as adjustable, with the sentence the recorded listing states under
        // its code.
        quota("Number of pipelines you can create", 100.0)
            .code("L-F826FAFA")
            .describe("The maximum number of pipelines that you can create."),
        // The STRUCTURE planes of one pipeline object: the fields it may carry and the
        // roll-ups it may gather, both published as NOT adjustable the way this service
        // publishes the other structural planes of a definition (the byte-size class
        // above), and both with the counted sentence the recorded listing states under
        // their own codes. The field count is the figure AWS's published Data Pipeline
        // limits state for that same plane.
        quota("Number of fields per object", 50.0)
            .code("L-3CF04A5A")
            .fixed()
            .describe("The maximum number of fields per object."),
        quota("Number of roll-ups into a single object", 32.0)
            .code("L-1DC02F93")
            .fixed()
            .describe("The maximum number of roll-ups into a single object."),
        // The one plane this service publishes as a RATE: the instances one object may be
        // instantiated into per window. The window is part of the quota — the name states
        // the plane but not the five minutes it is counted over — and its own published
        // sentence names that window too.
        quota("Rate of creation of an instance from an object", 1.0)
            .code("L-D6EAA5E9")
            .fixed()
            .period(5, "MINUTE")
            .describe("The rate of creation of an instance from an object per 5 minutes."),
        // The RETRY and SCHEDULING floors this service publishes beside its size planes:
        // the delay it waits between two attempts, the attempts one task makes, and the
        // shortest interval a pipeline may be scheduled at. All three are published as NOT
        // adjustable and unitless — each name states its own measure, in minutes where the
        // plane is a duration — and each carries the sentence AWS publishes under its own
        // code, worded around the floor it states rather than a count.
        quota("Minimum delay between retry attempts in minutes", 2.0)
            .code("L-FB27F190")
            .fixed()
            .describe("The minimum delay between retry attempts in minutes."),
        quota("Retries of a pipeline activity per task", 5.0)
            .code("L-6F30EEA5")
            .fixed()
            .describe("The maximum number of retries of a pipeline activity per task."),
        quota("Minimum scheduling interval in minutes", 15.0)
            .code("L-8BA2F77F")
            .fixed()
            .describe("The minimum scheduling interval in minutes."),
        // The OBJECT plane of one pipeline, which AWS publishes as adjustable, with the
        // sentence the recorded listing states under its code — worded around what a caller
        // DEFINES in a pipeline rather than as the plain counted phrase of the rows below.
        quota("Number of objects per pipeline", 100.0)
            .code("L-68BE1CDF")
            .describe("The maximum number of objects that you can define per pipeline."),
        // The UTF-8 BYTE-SIZE plane of one whole object, the third row of that class, built
        // by the same constructor as the field planes above. The sentence the recorded
        // listing states under this code qualifies the part it measures: the bytes counted
        // for an object are the ones its FIELD NAMES take up as well, which the two field
        // rows' sentences qualify with nothing.
        utf8_bytes_plane("L-A7452F9F", "object", " (including field names)", 15_360.0),
        // The EC2-INSTANCE plane of one `Ec2Resource` object: how many instances one such
        // object may run, published as NOT adjustable. Its own published sentence is not
        // among the data available here, so it carries the sentence of its own CLASS as this
        // service words that class — the counted phrase its sourced `Number of …` rows are
        // published in ([`super::maximum_number_phrase`] with this service's closing stop),
        // which states the plane the name states — and it is replaced the moment the
        // sentence published under this code can be sourced.
        quota("Number of EC2 instances per Ec2Resource object", 1.0)
            .code("L-69A30F0F")
            .fixed()
            .describe(&format!(
                "{}.",
                maximum_number_phrase("EC2 instances per Ec2Resource object")
            )),
    ]
}
