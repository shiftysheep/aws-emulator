// SPDX-License-Identifier: CC0-1.0

//! Amazon Connect Voice ID's published default-quota catalog.

use super::*;

/// One plane of Amazon Connect Voice ID: how many of a thing the plane the count is taken
/// on may hold.
///
/// Voice ID publishes its planes as a count of what the plane holds followed by the plane
/// the count is taken on, and every member of such a row but that counted thing, the plane
/// and the limit is the same across the class: the `QuotaName` is `<what is counted> per
/// <plane>`, the limit is counted in the countable `None` unit, AWS publishes the row as
/// adjustable, and the `Description` states the same count as a sentence — the counted
/// thing, what a caller may DO with it and the plane it is counted on, closed with a full
/// stop. Those are the quota's PUBLISHED members, so one constructor fills them and two rows
/// of the class cannot drift apart.
///
/// `held` is the counted phrase as the row's SENTENCE publishes it, including the verb that
/// sentence states (the watchlists, jobs and sessions a caller may HAVE, the speakers it may
/// ENROLL), because the verb belongs to the row rather than to the class.
///
/// SOURCE: the recorded default-quota listing of `voiceid`, which states this name form, the
/// sentence of each row of the class it states one for, and the limit of each row below.
fn voice_id_held_plane(counted: &str, held: &str, plane: &str, limit: f64) -> QuotaRow {
    quota(format!("{counted} per {plane}"), limit)
        .describe(&format!("The maximum number of {held} per {plane}."))
}

/// One PER-DOMAIN plane of Amazon Connect Voice ID: how many of a thing one Voice ID
/// domain may hold — the plane most of this catalog's rows are counted on.
///
/// The LIMIT is not a fact of the class: it belongs to the one plane the row is published
/// for, so it is passed per row and a row whose own limit no source available here states
/// is left unpublished rather than filled in from a neighbour's.
fn voice_id_domain_plane(counted: &str, held: &str, limit: f64) -> QuotaRow {
    voice_id_held_plane(counted, held, "domain", limit)
}

/// One plane of Amazon Connect Voice ID counted on something OTHER than a domain: how many
/// of a thing one batch job of the named kind may carry, or one watchlist may hold.
///
/// Voice ID publishes such a plane the way it publishes a domain's — the count, then the
/// thing the count is taken on — and the rest of the row is what the per-domain class
/// carries: the countable `None` unit and an adjustable limit.
///
/// THE SENTENCE IS THE ONE MEMBER NO SOURCE AVAILABLE HERE STATES for these rows. The
/// recorded listing states that each publishes one, and a row that published none would make
/// a quota AWS describes look undescribed, so each carries its own counted phrase worded as
/// the per-domain class above is worded, around the plane the count is taken on — a choice of
/// this catalog rather than a published fact, marked here and replaced the moment the row's
/// own sentence can be sourced, which is why the suites that pin these rows assert nothing
/// about it.
///
/// SOURCE: the recorded default-quota listing of `voiceid`, which states this name form and
/// the limit of each row below.
fn voice_id_counted_plane(counted: &str, plane: &str, limit: f64) -> QuotaRow {
    voice_id_held_plane(counted, &lowercased(counted), plane, limit)
}

/// `counted` with its first character in LOWER case, the rest as written: the plane's own
/// counted phrase as it reads inside a sentence rather than at the head of a quota name.
fn lowercased(counted: &str) -> String {
    let mut letters = counted.chars();
    match letters.next() {
        Some(first) => first.to_lowercase().collect::<String>() + letters.as_str(),
        None => String::new(),
    }
}

/// Amazon Connect Voice ID's published default-quota catalog.
///
/// SOURCE: AWS's published Service Quotas data for the `voiceid` service code (what `aws
/// service-quotas list-aws-default-service-quotas --service-code voiceid` reports, which is
/// the "Quotas" page of the Amazon Connect Administrator Guide), and the recorded
/// default-quota listing of that code for which `QuotaCode` names which plane, what its
/// limit is and what sentence it publishes.
///
/// Every row is published under the `L-` code AWS mints for it, in code order. The rest of
/// that listing's codes name no plane this catalog can cite — the code is the only thing
/// that says which plane a row is published for — so they are left to the
/// default-quota-set gap rather than bound to a plane guessed at here.
pub(in crate::state) fn voice_id_quotas() -> Vec<QuotaRow> {
    vec![
        // The WATCHLIST plane of a domain, published under the code the recorded listing
        // states the plane, the limit and the row's own sentence of.
        voice_id_domain_plane("Watchlists", "watchlists you can have", 3.0).code("L-3790424B"),
        // The FRAUDSTER-REGISTRATION jobs a domain may have RUNNING at once, published under
        // the code that listing states the plane, the unit, the limit and the adjustability
        // of. Its own sentence is not among that listing's data, so the row carries the
        // sentence of its own CLASS as this service words a job plane of a domain — the form
        // the enrollment-job row below is published in — marked here and replaced the moment
        // its own sentence can be sourced.
        voice_id_domain_plane(
            "Active fraudster registration jobs",
            "active fraudster registration jobs you can have",
            1.0,
        )
        .code("L-38B73369"),
        // The fraudster-registration requests ONE registration job may carry, published
        // under the code that listing states the plane and the limit of.
        voice_id_counted_plane(
            "Fraudster registration requests",
            "fraudster registration job",
            500.0,
        )
        .code("L-429DC46D"),
        // The speaker-enrollment jobs a domain may have RUNNING at once, published under the
        // code the recorded listing states the plane, the limit and the row's own sentence
        // of.
        voice_id_domain_plane(
            "Active speaker enrollment jobs",
            "active speaker enrollment jobs you can have",
            1.0,
        )
        .code("L-55441DAB"),
        // The SPEAKER plane of a domain, whose sentence states what a caller does with the
        // speakers it counts — enrol them — rather than hold them.
        voice_id_domain_plane("Speakers", "speakers you can enroll", 100_000.0)
            .code("L-65FE7850"),
        // The FRAUDSTER plane of one WATCHLIST, published under the code the recorded
        // listing states the plane, the limit and the row's own sentence of — the one plane
        // of this catalog counted on a watchlist rather than on a domain or a batch job.
        voice_id_held_plane("Fraudsters", "fraudsters you can have", "watchlist", 500.0)
            .code("L-6DD2993B"),
        // The speaker-enrollment requests ONE enrollment job may carry, published under the
        // code the recorded listing states the plane and the limit of.
        voice_id_counted_plane(
            "Speaker enrollment requests",
            "speaker enrollment job",
            10_000.0,
        )
        .code("L-9EB99B73"),
        // The DOMAIN plane of a Region, published under the code the recorded listing states
        // the plane, the limit, the adjustability and the row's own sentence of — the one
        // row of this catalog counted on the Region rather than on a domain, so its name and
        // its sentence name that plane instead.
        quota("Domains per region", 3.0)
            .code("L-CF9F1A9B")
            .describe("The maximum number of domains you can create in this account per region."),
        // The streaming sessions one domain may have ACTIVE at once, published under the code
        // that listing states the plane, the limit and the row's own sentence of.
        voice_id_domain_plane(
            "Active streaming sessions",
            "active streaming sessions you can have",
            50.0,
        )
        .code("L-F4849009"),
    ]
}
