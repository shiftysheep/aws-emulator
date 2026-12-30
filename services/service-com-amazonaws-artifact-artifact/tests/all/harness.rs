// SPDX-License-Identifier: CC0-1.0

//! The one harness the report suites drive the artifact emulator through.
//!
//! Every suite goes over the router, so each case exercises routing, deserialization,
//! the handler, the persisted state and serialization — the same path a client takes.
//! The request helpers and the expected catalog live here rather than in one suite, so
//! two suites cannot disagree about what the service publishes.
//!
//! `report_workflow.rs` and `report_projection.rs` use it. The crate's other suites still
//! carry their own copies of the router bootstrap: each covers another resource and they
//! are being changed concurrently by other issues, so they are left to migrate with their
//! next edit rather than be rewritten from under their owners here. (No list of them is
//! kept here, so this comment cannot rot as suites are added or migrated — `tests/all.rs`
//! is the register.)

// Each suite uses the part of the harness its own rules need; an item no suite has
// reached yet is still part of the contract this file states.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::Value;
use service_com_amazonaws_artifact_artifact::EmulatedService;
use service_common::date_time_json::{date_time_text_with, FractionalSeconds};
use smithy_server_runtime::MultiServiceRouter;

/// Assert one `TimestampAttribute` member's wire form and answer the instant it names.
///
/// The ONE date-time FORM assertion of this crate's suites — the form is one service-wide
/// rule, so a suite checking a member's wire form builds on this rather than on a copy of
/// it: a JSON STRING (never restJson1's default epoch-seconds number) closed by `Z` that
/// the `date-time` format parses, and in one of this service's renderings of the instant it
/// names.
///
/// The WIDTH of the fractional-seconds component is not settled here, because it is not one
/// value service-wide: this service reports an instant it names itself at millisecond
/// precision (three digits, an instant on the second included) and a published
/// reporting-period boundary at the width the report that states it carries
/// (`crate::report_period_fraction`). Both are renderings of the instant the member names
/// — what this rejects is text that is neither, i.e. a rendering of some other instant or
/// of none. A suite that knows which record a member belongs to asserts that record's width
/// on top of this.
///
/// A suite's own extra expectations about the instant are asserted by the suite, over the
/// value this hands back.
pub fn assert_rendered_date_time(case: &str, member: &str, value: &Value) -> DateTime {
    assert!(
        !value.is_number(),
        "case {case:?}: {member} targets TimestampAttribute (@timestampFormat date-time), so it \
         must be an RFC 3339 string and never an epoch-seconds number, got {value:?}"
    );
    let text = value.as_str().unwrap_or_else(|| {
        panic!("case {case:?}: {member} must be an RFC 3339 date-time string, got {value:?}")
    });
    let parsed = DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!("case {case:?}: {member} must parse as a date-time ({error}), got {text:?}")
    });
    assert!(
        text.contains('T'),
        "case {case:?}: {member} must be an ISO-8601 date-time, got {text:?}"
    );
    assert!(
        text.ends_with('Z'),
        "case {case:?}: {member} must be a UTC date-time closed by Z, got {text:?}"
    );
    let renderings: Vec<String> = [FractionalSeconds::Milliseconds, FractionalSeconds::Canonical]
        .into_iter()
        .filter_map(|width| date_time_text_with(&parsed, width))
        .collect();
    assert!(
        !renderings.is_empty(),
        "case {case:?}: {member} must name a renderable instant, got {text:?}"
    );
    assert!(
        renderings.iter().any(|rendering| rendering == text),
        "case {case:?}: {member} must be one of this service's date-time renderings of the \
         instant it names, expected one of {renderings:?}, got {text:?}"
    );
    parsed
}

/// How many fractional-second digits one reported date-time carries — `0` for text with no
/// fractional group at all.
///
/// Here rather than in one suite because both the width suites read it: the width a member
/// carries is asserted by several rules (the service's own instants, and a published
/// reporting period's).
pub fn fraction_digits(text: &str) -> usize {
    text.rsplit_once('.')
        .map_or(0, |(_, tail)| tail.trim_end_matches('Z').len())
}

/// The endpoint host every request of this harness is addressed to — and therefore the
/// host an announced document URL names, since a document URL names the endpoint the
/// caller reached the emulator on.
pub const ENDPOINT: &str = "artifact.eu-west-1.amazonaws.com";

/// A document address a suite drives one of the document planes with: `path`, carrying
/// `query` (the receipt that authorises the fetch, decoded), SIGNED exactly as this service
/// signs the URLs it announces — addressed to [`ENDPOINT`], because that is the endpoint
/// this harness's requests reach the emulator on and so the one an announced URL names.
///
/// A document plane serves only the address it SIGNED (`state::document_url_signature`), so
/// a suite that drives one over a path or a receipt of its own — a path naming no published
/// object, a receipt nobody was issued — has to present a signature over that address, as
/// every announced URL does. Minted through the service's own signer, so a suite cannot
/// disagree with it about what an address is.
pub fn signed_document_url(path: &str, query: &[(&str, &str)]) -> String {
    service_com_amazonaws_artifact_artifact::state::presigned_document_url(
        ENDPOINT,
        path,
        query,
        std::time::SystemTime::now(),
        service_com_amazonaws_artifact_artifact::state::DOCUMENT_URL_TTL,
    )
}

/// That address as the request URI a client sends it on: its path and query, with the
/// endpoint the address names stripped off.
pub fn signed_document_uri(path: &str, query: &[(&str, &str)]) -> String {
    let url = signed_document_url(path, query);
    let rest = url
        .strip_prefix(&format!("https://{ENDPOINT}"))
        .unwrap_or_else(|| panic!("a signed document address names the endpoint, got {url:?}"));
    rest.to_string()
}

/// The text of `<name>…</name>` in `document`, or `None` when it carries no such element.
///
/// A document plane answers a refusal in the object store's own XML `<Error>` document — a
/// presigned address is followed by a plain HTTP client, which reads a refusal as XML — so
/// the suites that assert a refusal's `<Code>` and `<Message>` read them through this one
/// reader rather than each parsing the envelope its own way.
pub fn xml_element(document: &str, name: &str) -> Option<String> {
    document
        .split_once(&format!("<{name}>"))
        .and_then(|(_before, rest)| rest.split_once(&format!("</{name}>")))
        .map(|(text, _after)| text.to_string())
}

/// A SigV4 credential scope naming this service. It is what routes a request to the
/// artifact service; its region is the one the CALLER presented, which is not what an ARN
/// this service mints names (see [`HOME_REGION`]).
pub const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/artifact/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The region [`SIGNED_FOR_EU_WEST_1`] signs for.
pub const REGION: &str = "eu-west-1";

/// A credential scope whose region field does not have an AWS region's shape. It still
/// names the `artifact` signing name, so the request routes and the handler runs.
pub const SIGNED_FOR_A_MALFORMED_REGION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/not_a_region/artifact/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The Region every ARN this service mints names, whatever Region a request was signed
/// for: this service's endpoints are partitional, so a call reaches it in the partition's
/// one Region and the resources it reports are homed there
/// (`crate::state::SERVICE_REGION`).
pub const HOME_REGION: &str = "us-east-1";

/// A credential scope for `region`, in the shape SigV4 declares.
pub fn signed_for(region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/artifact/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// `AcceptanceType$EXPLICIT`, whose member doc in this service's Smithy model
/// (`smithy_query` shape=AcceptanceType) is "Require explicit click-through acceptance of
/// the Term associated with this Report."
pub const ACCEPTANCE_EXPLICIT: &str = "EXPLICIT";

/// `AcceptanceType$PASSTHROUGH`, whose member doc in the same model is "Do not require
/// explicit click-through acceptance of the Term associated with this Report".
pub const ACCEPTANCE_PASSTHROUGH: &str = "PASSTHROUGH";

/// One row of the service-owned catalog this emulator publishes.
///
/// `Copy`, so [`CATALOG`] can be assembled from the classes below in one constant: the table is
/// the UNION of the classes the published inventory holds, and the enumeration reports that
/// union in one order, so the rows are merged into it rather than transcribed twice.
#[derive(Clone, Copy)]
pub struct Expected {
    pub id: &'static str,
    pub name: &'static str,
    pub series: &'static str,
    pub category: &'static str,
    /// One of `AcceptanceType`'s values (`EXPLICIT` | `PASSTHROUGH`).
    pub acceptance_type: &'static str,
    /// How many fractional-second digits this report's PUBLISHED reporting-period
    /// boundaries are reported with — `3` for a row published at millisecond resolution
    /// and `0` for one published at second resolution. Catalog content of the row, which is
    /// why it is spelled per row here: the published catalog carries both, two rows whose
    /// boundaries fall on the same instant included.
    ///
    /// [`Expected::period_width_is_recorded`] says whether the corpus disclosed this row's
    /// width or the catalog inferred it.
    pub period_fraction_digits: usize,
    /// Whether a recording discloses the width above for this row. `false` marks a row whose
    /// published period text the corpus never showed, so the width beside it is the
    /// catalog's inference and this table only pins that the WIRE agrees with the stored
    /// record — not that the record is right.
    pub period_width_is_recorded: bool,
    /// Every published version of this report, ascending.
    pub versions: &'static [i64],
}

impl Expected {
    /// The newest version this report publishes — the one `ListReports` projects.
    pub fn latest(&self) -> i64 {
        self.versions
            .iter()
            .copied()
            .next_back()
            .expect("every catalog row publishes a version")
    }

    /// Whether downloading this report requires the explicit click-through acceptance of
    /// the term governing it — what its `AcceptanceType` says
    /// ([`ACCEPTANCE_EXPLICIT`] / [`ACCEPTANCE_PASSTHROUGH`]).
    pub fn requires_explicit_acceptance(&self) -> bool {
        self.acceptance_type == ACCEPTANCE_EXPLICIT
    }
}

/// A span of [`CATALOG`] for a rule a suite drives with a request per published VERSION, or
/// with an acceptance per row.
///
/// The published inventory holds hundreds of reports and, between them, more versions than
/// `state::TERM_GRANT_CAPACITY` admits grants, so a rule driven once per version over every row
/// would stop testing that rule and start testing the capacity one. The rows below are a SPAN
/// of what those rules generalise over instead: the first and the last entry of the
/// enumeration, a row of each of `AcceptanceType`'s values together with the shortest and the
/// longest publication run published under it, a row of each period width the catalog carries,
/// and one row of every publication series it holds.
pub fn catalog_span() -> Vec<&'static Expected> {
    let mut span: Vec<&'static Expected> = Vec::new();
    hold(&mut span, CATALOG.first());
    hold(&mut span, CATALOG.last());
    for class in [ACCEPTANCE_EXPLICIT, ACCEPTANCE_PASSTHROUGH] {
        let of_class = || CATALOG.iter().filter(move |row| row.acceptance_type == class);
        hold(&mut span, of_class().min_by_key(|row| row.versions.len()));
        hold(&mut span, of_class().max_by_key(|row| row.versions.len()));
    }
    for digits in [0usize, 3] {
        hold(
            &mut span,
            CATALOG
                .iter()
                .find(|row| row.period_fraction_digits == digits),
        );
    }
    let mut series: BTreeSet<&str> = BTreeSet::new();
    for row in CATALOG {
        if series.insert(row.series) {
            hold(&mut span, Some(row));
        }
    }
    span
}

/// Add `row` to `span` unless the span already holds that report.
fn hold(span: &mut Vec<&'static Expected>, row: Option<&'static Expected>) {
    if let Some(row) = row {
        if !span.iter().any(|held| held.id == row.id) {
            span.push(row);
        }
    }
}

/// A catalog row a suite drives the download gate through.
///
/// Every published report's download needs the receipt of an acceptance:
/// `GetReportRequest$termToken` is `@required`
/// (`smithy_query(query="operation",operation="GetReport")`), so the gate is not a property
/// of a row's `AcceptanceType` — which tells a client whether a click-through is asked of
/// the person downloading, and is catalog content of the report it is reported for — and any
/// published row exercises it.
pub fn a_gated_report() -> &'static Expected {
    CATALOG
        .first()
        .expect("the catalog publishes a report")
}

/// The series the catalog reports for a key whose published series no recording discloses:
/// the catalog's own label for those rows, which `src/state/keyed_reports.rs` states for the
/// whole class. Spelled here so a row reseeded into another class fails this table.
pub const KEYED_SERIES: &str = "AWS Artifact";

/// The version numbers a report publishes when the recorded key names its `N`-th: 1 up to
/// `N`, because `VersionAttribute` is `@range(min: 1)` and a report publishes every version
/// from its first to its newest
/// (`smithy_query(query="shape",shape="VersionAttribute")`).
const fn ascending<const N: usize>() -> [i64; N] {
    let mut published = [0i64; N];
    let mut index = 0usize;
    let mut version = 1i64;
    while index < N {
        published[index] = version;
        index += 1;
        version += 1;
    }
    published
}

/// The published version runs the rows below carry, one per length a recorded key reports.
const V1: [i64; 1] = ascending();
/// See [`V1`].
const V2: [i64; 2] = ascending();
/// See [`V1`].
const V3: [i64; 3] = ascending();
/// See [`V1`].
const V4: [i64; 4] = ascending();
/// See [`V1`].
const V5: [i64; 5] = ascending();
/// See [`V1`].
const V6: [i64; 6] = ascending();
/// See [`V1`].
const V7: [i64; 7] = ascending();
/// See [`V1`].
const V8: [i64; 8] = ascending();
/// See [`V1`].
const V9: [i64; 9] = ascending();
/// See [`V1`].
const V10: [i64; 10] = ascending();
/// See [`V1`].
const V12: [i64; 12] = ascending();
/// See [`V1`].
const V13: [i64; 13] = ascending();
/// See [`V1`].
const V14: [i64; 14] = ascending();
/// See [`V1`].
const V15: [i64; 15] = ascending();
/// See [`V1`].
const V16: [i64; 16] = ascending();
/// See [`V1`].
const V19: [i64; 19] = ascending();
/// See [`V1`].
const V20: [i64; 20] = ascending();
/// See [`V1`].
const V22: [i64; 22] = ascending();
/// See [`V1`].
const V23: [i64; 23] = ascending();
/// See [`V1`].
const V31: [i64; 31] = ascending();
/// See [`V1`].
const V32: [i64; 32] = ascending();
/// See [`V1`].
const V61: [i64; 61] = ascending();

/// The rows of the catalog whose members this table spells OUT, one per row.
///
/// AWS Artifact has no `CreateReport`: the catalog is service-owned, so these rows are
/// the published report set. They are spelled out here, independently of the seed in
/// `src/state.rs`, so a changed or fabricated catalog fails these suites rather than
/// quietly redefining what they assert. Every row is a report a recording of a live
/// `ListReports` KEYS by ARN — that key is the publisher's own statement that the report
/// exists, at that many published versions, which is what admits the row; a row keyed by
/// anything else is an entry the service does not publish (see `programme_reports`,
/// `accessibility_reports` and `keyed_reports` in `src/state.rs`). Where the same recording
/// also discloses the published title, series and category of a key, the row carries those
/// published values; where it discloses none of them, the row carries what the catalog
/// states for the key — a title naming the report id, the [`KEYED_SERIES`] label and the
/// category most of the catalog carries — rather than being left out of the inventory.
///
/// A published title is spelled as it is published, punctuation included: the recorded
/// entry of the accessibility-conformance class is titled
/// "Accessibility Conformance Report (VPAT) - <product>", which `ShortStringAttribute`'s
/// `@pattern` (a bound on what a REQUEST may send) does not admit.
///
/// The rows differ along everything the rules generalise over: report series, category and
/// how many versions a report has (one, two, three, seven and ten), the width its published
/// reporting period is stated at (none and three digits), and how much of a row's published
/// identity the corpus discloses (a whole entry, an entry without its period text, and a key
/// whose acceptance class, category and document are named while its title and series are
/// the class's). The catalog holds every class AWS
/// publishes: one row per compliance programme, one row per product evaluated for
/// accessibility conformance (the `ACR` series), and the rows whose document is served only
/// once the term governing it has been accepted — so the table spans both of
/// `AcceptanceType`'s values. The ids are spelled as the recorded listing keys them, so a
/// row joins this table when a recording discloses the published identity behind one of
/// those keys.
const SPELLED: &[Expected] = &[
    Expected {
        id: "report-073F0fUCdVVNKJrF",
        name: "AWS Outposts Rack Information Security FAQ",
        series: "AWS Services",
        category: "Alignment Documents",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &[1, 2, 3],
    },
    Expected {
        id: "report-0QjvdIs6Bsw4uPxb",
        name: "Accessibility Conformance Report (VPAT) - Amazon Connect",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 3,
        period_width_is_recorded: false,
        versions: &[1, 2],
    },
    Expected {
        id: "report-0c1IXmudeXuTlHJJ",
        name: "Accessibility Conformance Report (VPAT) - Amazon Polly",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: true,
        versions: &[1, 2, 3],
    },
    // The rows the recorded listing KEYS without disclosing a published member of them: the
    // id and the version count below are read off the key
    // `arn:aws:artifact:us-east-1::report/<id>:<version>`, and the title, series, category,
    // acceptance class and period width are what the catalog states for such a key
    // (`src/state/keyed_reports.rs`). They are rows of this table because the enumeration has
    // to report them: a key the inventory drops is a 200 a client reads as "no such report".
    //
    // The first of them is a key whose recorded entry STATES two of its own members: the
    // replay of that entry reports its `category` as "Alignment Documents" and its
    // `acceptanceType` as disagreeing with the `PASSTHROUGH` this catalog served — and
    // `AcceptanceType` has exactly two values — while disclosing neither the document's title
    // nor its description, so the two members below are transcribed and the rest stay the
    // class's.
    Expected {
        id: "report-2qxiJVQcB8Y6i4h4",
        name: "AWS Artifact report report-2qxiJVQcB8Y6i4h4",
        series: KEYED_SERIES,
        category: "Alignment Documents",
        acceptance_type: "EXPLICIT",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V13,
    },
    Expected {
        id: "report-4y9GefzXYQ9Akd9A",
        name: "AWS Artifact report report-4y9GefzXYQ9Akd9A",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V5,
    },
    Expected {
        id: "report-5eevElBv6MyRmQsD",
        name: "United Arab Emirates (UAE) Information Assurance Regulation (IAR) \
               Compliance Assessment Report",
        series: "UAE TDRA IAR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: true,
        versions: &[1, 2, 3, 4, 5, 6, 7],
    },
    // The recorded catalog entry keyed `report-6V7DLoWXc5DU5VeM:2` discloses this report's
    // acceptance class (`EXPLICIT`), its category, two published versions and the document it
    // is published for (the AWS European Sovereign Cloud SOC 2 Type 1 report); it discloses
    // neither the period text nor the title, so the title beside it is how the class titles a
    // SOC document and the width is the catalog's own.
    Expected {
        id: "report-6V7DLoWXc5DU5VeM",
        name: "AWS European Sovereign Cloud SOC 2 Type 1 Report",
        series: "SOC 2",
        category: "Certifications and Attestations",
        acceptance_type: "EXPLICIT",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &[1, 2],
    },
    // The recorded catalog entries keyed `report-6tWXUYrEgWzLlxAR:9` and, in the later
    // recording of the same listing, `report-6tWXUYrEgWzLlxAR:10` disclose this report's
    // published identity: the title below, the `Healthcare` series, the `Alignment
    // Documents` category, ten published versions and the
    // `periodStart` of the ninth (`2026-04-21T00:00:00Z`, no fractional group), so the width
    // beside it is a recorded one. The entry keyed at the tenth version reports an
    // `acceptanceType` that is not `PASSTHROUGH`, and the enum has exactly two values, so
    // the acceptance below is `EXPLICIT`.
    Expected {
        id: "report-6tWXUYrEgWzLlxAR",
        name: "HDS Certification in English",
        series: "Healthcare",
        category: "Alignment Documents",
        acceptance_type: "EXPLICIT",
        period_fraction_digits: 0,
        period_width_is_recorded: true,
        versions: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10],
    },
    // The recorded catalog entry keyed `report-7e9Lry5mRqaZefUf:1` discloses a whole entry of
    // the per-product accessibility-conformance class: the title below, the `ACR` series, the
    // category, `PASSTHROUGH` acceptance, one published version, that class's published
    // description and a `periodStart` of `2024-11-01T00:00:00.000Z`.
    Expected {
        id: "report-7e9Lry5mRqaZefUf",
        name: "Accessibility Conformance Report (VPAT) - AWS Resource Explorer",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 3,
        period_width_is_recorded: true,
        versions: &[1],
    },
    Expected {
        id: "report-7g5j2DTVeNXWx7St",
        name: "Accessibility Conformance Report (VPAT) - AWS Transfer Family",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 3,
        period_width_is_recorded: true,
        versions: &[1],
    },
    // The recorded catalog entry keyed `report-8edLvaBFbvnQCR1L:1` discloses this report's
    // published identity: the title below — whose separator before the product evaluated is
    // U+00A0 NO-BREAK SPACE, as it is published — the `ACR` series, that class's published
    // description, one published version and a `periodStart` of `2025-07-01T00:00:00Z`, with
    // no fractional group, so the width beside it is a recorded one. Its category and
    // acceptance class are the members the replay of that entry reports no divergence on.
    Expected {
        id: "report-8edLvaBFbvnQCR1L",
        name: "Accessibility Conformance Report (VPAT) -\u{a0}AWS Batch",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: true,
        versions: &[1],
    },
    Expected {
        id: "report-9RNhIQWolrSBhJxz",
        name: "AWS Artifact report report-9RNhIQWolrSBhJxz",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V23,
    },
    // The recorded catalog keys `report-ACMviMe3x6fbaA9b:3`, `report-Cd8YrsCXl2dESBcz:2` and
    // `report-Ci1od57vfDdFobb2:1` name these three rows and disclose their version counts.
    // Each of those entries reports an `acceptanceType` that is not the click-through value
    // the catalog once served for it, and the enum has exactly two values, so the acceptance
    // beside each of them is `PASSTHROUGH`; the category is the record's too, which the same
    // replay reports no divergence on. The recording discloses no OTHER member of those
    // entries, so the titles, series and periods are the catalog's inference for the
    // certification programmes behind the keys, which is why their period width is not a
    // recorded one.
    Expected {
        id: "report-ACMviMe3x6fbaA9b",
        name: "AWS SOC 1 Type 2 Report",
        series: "SOC 1",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &[1, 2, 3],
    },
    // The recorded catalog entry keyed `report-AHwka8cgwSd8kbj5:2` discloses a whole entry of
    // the per-product accessibility-conformance class: the title below, the `ACR` series, the
    // category, `PASSTHROUGH` acceptance, a second published version, that class's published
    // description and a `periodStart` of `2023-12-01T00:00:00.000Z`.
    Expected {
        id: "report-AHwka8cgwSd8kbj5",
        name: "Accessibility Conformance Report (VPAT) - AWS Directory Service",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 3,
        period_width_is_recorded: true,
        versions: &[1, 2],
    },
    // The recorded catalog entry keyed `report-AgbrChD2I7XfDGTs:7` discloses this report's
    // whole published identity: the title below, the `ISO` series, the category,
    // `PASSTHROUGH` acceptance, `PUBLISHED` state, `PUBLIC` visibility, seven published
    // versions, the publisher's description and the validity the entry reports
    // (`periodStart` `2024-11-15T00:00:00Z`, `periodEnd` `2027-11-14T00:00:00Z`, so the
    // width beside it is a recorded one).
    Expected {
        id: "report-AgbrChD2I7XfDGTs",
        name: "ISO/IEC 42001:2023 Certificate",
        series: "ISO",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: true,
        versions: &V7,
    },
    // The recorded catalog entry keyed `report-CBwlYI1PGW4jKnah:2` discloses this report's
    // title, its `ISO` series, two published versions, `PUBLISHED` state, `PUBLIC` visibility,
    // its published description and a `periodStart` of `2023-07-24T00:00:00.000Z` — a recorded
    // width. It discloses neither the category nor the acceptance class, so those are the
    // catalog's inference for a certificate letter.
    Expected {
        id: "report-CBwlYI1PGW4jKnah",
        name: "ISO/IEC 20000-1:2018 Certificate letter with Scope",
        series: "ISO",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 3,
        period_width_is_recorded: true,
        versions: &[1, 2],
    },
    // The recorded catalog entry keyed `report-CKWRe4CwVxUEA8yg:2` discloses this report's
    // whole published identity: the title below, the series, the category, the acceptance
    // type, two published versions and a `periodStart` of `2023-06-01T00:00:00.000Z` — a
    // recorded width, and the only row of the catalog published on a mid-year cycle.
    Expected {
        id: "report-CKWRe4CwVxUEA8yg",
        name: "AWS User Guide to the European Banking Authority Guidelines and Bank of \
               Italy\u{2019}s Circular 285/2013",
        series: "Laws and Regulations",
        category: "Alignment Documents",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 3,
        period_width_is_recorded: true,
        versions: &[1, 2],
    },
    Expected {
        id: "report-Cd8YrsCXl2dESBcz",
        name: "AWS SOC 2 Type 2 Security, Availability, and Confidentiality Report",
        series: "SOC 2",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &[1, 2],
    },
    Expected {
        id: "report-Ci1od57vfDdFobb2",
        name: "AWS PCI DSS Attestation of Compliance (AOC) and Responsibility Summary",
        series: "PCI DSS",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &[1],
    },
    Expected {
        id: "report-DqSUP2IRJj2cKe6w",
        name: "AWS Artifact report report-DqSUP2IRJj2cKe6w",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V1,
    },
    // The recorded catalog entry keyed `report-DqUA3nN9SgiaZDRm:1` discloses this report's
    // whole published identity: the title below, the `ACR` series, the category,
    // `PASSTHROUGH` acceptance, one published version, that class's published description and
    // a `periodStart` of `2024-11-01T00:00:00.000Z`.
    Expected {
        id: "report-DqUA3nN9SgiaZDRm",
        name: "Accessibility Conformance Report (VPAT) - AWS Launch Wizard",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 3,
        period_width_is_recorded: true,
        versions: &[1],
    },
    Expected {
        id: "report-EDeEjVGX4MLA2dAZ",
        name: "AWS Artifact report report-EDeEjVGX4MLA2dAZ",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V1,
    },
    // The recorded catalog entry keyed `report-EoPCqoQjoEEMygkU:1` discloses this report's
    // whole published identity: the title below, the `ACR` series, the category, the
    // acceptance type, one published version and a `periodStart` of
    // `2024-11-01T00:00:00.000Z` — the same instant the UAE assessment above reports with no
    // fractional group at all.
    Expected {
        id: "report-EoPCqoQjoEEMygkU",
        name: "Accessibility Conformance Report (VPAT) - Amazon SageMaker Neo",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 3,
        period_width_is_recorded: true,
        versions: &[1],
    },
    Expected {
        id: "report-F4SvcHaoI6BDjNk7",
        name: "AWS Artifact report report-F4SvcHaoI6BDjNk7",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V7,
    },
    // The recorded catalog entry keyed `report-G1t3WuRDBH148xiD:1` discloses this report's
    // title, acceptance type, one published version and a `periodStart` of
    // `2025-07-01T00:00:00Z` — the mid-year batch of the per-product class. Its title
    // separates the template from the product with U+00A0 NO-BREAK SPACE, as published.
    Expected {
        id: "report-G1t3WuRDBH148xiD",
        name: "Accessibility Conformance Report (VPAT) -\u{a0}AWS Console Mobile \
               Application (ACMA) for Android",
        series: "ACR",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: true,
        versions: &[1],
    },
    Expected {
        id: "report-LIE0oFai46aosWjf",
        name: "AWS Artifact report report-LIE0oFai46aosWjf",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V61,
    },
    Expected {
        id: "report-Lp48Ohx8OLFSTTWT",
        name: "AWS Artifact report report-Lp48Ohx8OLFSTTWT",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V16,
    },
    Expected {
        id: "report-NLA8MHchjPXwUepK",
        name: "AWS Artifact report report-NLA8MHchjPXwUepK",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V4,
    },
    Expected {
        id: "report-NLRDCoa1e9TWSmU0",
        name: "AWS Artifact report report-NLRDCoa1e9TWSmU0",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V16,
    },
    Expected {
        id: "report-OFftmmcKOnaBCVxb",
        name: "AWS Artifact report report-OFftmmcKOnaBCVxb",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V3,
    },
    Expected {
        id: "report-PNCmhRXJDTe5l0na",
        name: "AWS Artifact report report-PNCmhRXJDTe5l0na",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V1,
    },
    Expected {
        id: "report-Qkuzy9w83mWdvBdQ",
        name: "AWS Artifact report report-Qkuzy9w83mWdvBdQ",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V2,
    },
    Expected {
        id: "report-Rc5aqCV2uF6KMfiX",
        name: "AWS Artifact report report-Rc5aqCV2uF6KMfiX",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V2,
    },
    Expected {
        id: "report-RnPJYy3ZfXeCO9tx",
        name: "AWS Artifact report report-RnPJYy3ZfXeCO9tx",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V5,
    },
    Expected {
        id: "report-S7DWZKRNsZRr2XhM",
        name: "AWS Artifact report report-S7DWZKRNsZRr2XhM",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V5,
    },
    Expected {
        id: "report-Uwv3bgJchwOtKyff",
        name: "AWS Artifact report report-Uwv3bgJchwOtKyff",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V6,
    },
    Expected {
        id: "report-YqH0I3h2duVCCe5N",
        name: "AWS Artifact report report-YqH0I3h2duVCCe5N",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V3,
    },
    Expected {
        id: "report-a0ZbPJTGOMtrezay",
        name: "AWS Artifact report report-a0ZbPJTGOMtrezay",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V16,
    },
    Expected {
        id: "report-dOnbHSbqi1Wpco4F",
        name: "AWS Artifact report report-dOnbHSbqi1Wpco4F",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V3,
    },
    Expected {
        id: "report-dnvDmaVUXFt5N4ZJ",
        name: "AWS Artifact report report-dnvDmaVUXFt5N4ZJ",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V20,
    },
    Expected {
        id: "report-dtu65Skvph7SOGMV",
        name: "AWS Artifact report report-dtu65Skvph7SOGMV",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V15,
    },
    Expected {
        id: "report-e6IIVwXArAieqo1R",
        name: "AWS Artifact report report-e6IIVwXArAieqo1R",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V4,
    },
    Expected {
        id: "report-f5YazP77z5C7Urto",
        name: "AWS Artifact report report-f5YazP77z5C7Urto",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V1,
    },
    Expected {
        id: "report-fKrDN0SZZokcr6rx",
        name: "AWS Artifact report report-fKrDN0SZZokcr6rx",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V32,
    },
    Expected {
        id: "report-ig8j78ju8n2l2d3o",
        name: "AWS Artifact report report-ig8j78ju8n2l2d3o",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V16,
    },
    Expected {
        id: "report-n0igy4PijhPKnsIF",
        name: "AWS Artifact report report-n0igy4PijhPKnsIF",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V22,
    },
    Expected {
        id: "report-nxC25NXo3fOkPSG3",
        name: "AWS Artifact report report-nxC25NXo3fOkPSG3",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V1,
    },
    Expected {
        id: "report-oCvIwaMbY3AkM3rz",
        name: "AWS Artifact report report-oCvIwaMbY3AkM3rz",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V1,
    },
    Expected {
        id: "report-oSb1cpkvkB2w1GDc",
        name: "AWS Artifact report report-oSb1cpkvkB2w1GDc",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V1,
    },
    Expected {
        id: "report-pMuIoxgVQUTXLcGa",
        name: "AWS Artifact report report-pMuIoxgVQUTXLcGa",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V31,
    },
    Expected {
        id: "report-tM4OILzSqSvXmk06",
        name: "AWS Artifact report report-tM4OILzSqSvXmk06",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V3,
    },
    Expected {
        id: "report-toXMAUq5hU4Vur08",
        name: "AWS Artifact report report-toXMAUq5hU4Vur08",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V14,
    },
    Expected {
        id: "report-vgfbgyx4XYCEhanh",
        name: "AWS Artifact report report-vgfbgyx4XYCEhanh",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V15,
    },
    Expected {
        id: "report-xyc0nJFcDsfKvSV7",
        name: "AWS Artifact report report-xyc0nJFcDsfKvSV7",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V9,
    },
    Expected {
        id: "report-yAXlZy0I5WGmD1TV",
        name: "AWS Artifact report report-yAXlZy0I5WGmD1TV",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
        versions: &V1,
    },
];

/// The category most of the published catalog carries, which is what the catalog states for a
/// key whose published category no recording discloses.
const CERTIFICATIONS_CATEGORY: &str = "Certifications and Attestations";

/// One row of the class the recorded listing only KEYS: the id and the version count are the
/// publisher's own statement that the report exists at that many versions, and every other
/// member is what `src/state/keyed_reports.rs` states for such a key — a title naming the
/// report id, the [`KEYED_SERIES`] label, the category above, no click-through acceptance and
/// a period stated at second resolution.
///
/// The second form is a key whose recorded entry STATES its acceptance class: the replay of
/// that entry reports its `acceptanceType` as disagreeing with the `PASSTHROUGH` this catalog
/// served, and `AcceptanceType` is an enum of exactly two values
/// (`smithy_query(query="shape",shape="AcceptanceType")`), so the published value is
/// `EXPLICIT`. Everything else about such a key is still the class's.
///
/// A macro rather than a `const fn` so the title is `concat!`ed from the id at compile time:
/// the rows below are a transcription of recorded ARNs, so each is one line and says nothing
/// the key does not.
macro_rules! keyed_row {
    ($id:literal, $versions:expr) => {
        keyed_row!($id, $versions, ACCEPTANCE_PASSTHROUGH)
    };
    ($id:literal, $versions:expr, $acceptance:expr) => {
        Expected {
            id: $id,
            name: concat!("AWS Artifact report ", $id),
            series: KEYED_SERIES,
            category: CERTIFICATIONS_CATEGORY,
            acceptance_type: $acceptance,
            period_fraction_digits: 0,
            period_width_is_recorded: false,
            versions: $versions,
        }
    };
}

/// The keys of the recorded listing whose published identity no recording discloses at all.
///
/// Source: the `$.reports[arn="arn:aws:artifact:us-east-1::report/<id>:<version>"]` keys the
/// replay of the recorded `ListReports` body reports, quoted in the issue reports under
/// `issues/` that name them. Each key states exactly two facts — the `ReportId` and the newest
/// published version, from which every version from the first follows — so each row carries
/// those two and nothing more. They are rows of the catalog because the enumeration has to
/// report them: a key the inventory drops is a successful 200 a client reads as "no such
/// report".
///
/// The rows differ along what the enumeration generalises over: how many versions a report
/// publishes, every count from one to sixty-one the recorded keys name, and whether the
/// recorded entry states the acceptance class of its own document or none of its members at
/// all.
const KEYED_ROWS: &[Expected] = &[
    keyed_row!("report-0nXRsThNM4eHtuyn", &V4),
    keyed_row!("report-0rFcyFMKMKeV4r7E", &V1),
    keyed_row!("report-0tuV14iFC4pwSHN8", &V1),
    keyed_row!("report-1KaYpOBS1YqdkgLq", &V2),
    keyed_row!("report-1eeKakKqkqNogdxu", &V2),
    keyed_row!("report-1gzd64WKTKBTmkWL", &V1),
    keyed_row!("report-24ZPZtKtq4lXM7xK", &V1),
    keyed_row!("report-2CT7khLdHVukyFrr", &V2),
    keyed_row!("report-2eb6Lw3okRxAr46L", &V1),
    keyed_row!("report-2yywphQJLJKFJbqK", &V3),
    keyed_row!("report-3CyU4KfcUSoTTugQ", &V2),
    keyed_row!("report-3GPLgTvoK6hNNlCM", &V4),
    keyed_row!("report-3LgCBR1UcBMJrgZQ", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-3WVRBLePOhJq9Ps2", &V3, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-3aNG2JkvUOoRMJke", &V1),
    keyed_row!("report-3eT3e9E7lskzdfzg", &V2),
    keyed_row!("report-3uXXAP052cP70xWZ", &V2),
    keyed_row!("report-3vlDroh1ZfDCy54Z", &V2),
    keyed_row!("report-44fCKoiTqg5ukTmG", &V2),
    keyed_row!("report-4EOEHbrWabh3GXCc", &V4),
    keyed_row!("report-4PqLatIiw2rzPQ4r", &V2),
    keyed_row!("report-4Ti2BohPRQ2orMGi", &V9, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-4ZWXj1ySRufvzpvZ", &V2),
    keyed_row!("report-4bczfzeG1YlRAWWh", &V2),
    keyed_row!("report-4lTPw8JiQNeAMNr6", &V1),
    keyed_row!("report-4q124TUw3Unqqumi", &V5),
    keyed_row!("report-4yhjoely7xZEVoSJ", &V7),
    keyed_row!("report-5WYmKFxO0e7UFeZf", &V1),
    keyed_row!("report-6TPJASCatHU5f4Ee", &V3),
    keyed_row!("report-6VGZEmNyEh5RtVkI", &V1),
    keyed_row!("report-6an5Mwl7c0aIcuMW", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-6kppaB7Xqr53biLL", &V16, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-6lQxFXmgheGrxTyS", &V2),
    keyed_row!("report-6xdplykjRJbHIgym", &V1),
    keyed_row!("report-7CKH3Ut6fUqGOa5b", &V1),
    keyed_row!("report-7FWSUONRBMsiJt4d", &V1),
    keyed_row!("report-7Hqlu31FYzy6WpME", &V2),
    keyed_row!("report-7uLZ2776Z6xQ7MH5", &V1),
    keyed_row!("report-83oLlIW0DJFUJI5W", &V1),
    keyed_row!("report-89hNnK79CoCrDfPj", &V3),
    keyed_row!("report-8LtTmJefCJN9jTPx", &V1),
    keyed_row!("report-8UIPaR1wmWheUaKS", &V2),
    keyed_row!("report-8j2BiWbiRgJ8ko8V", &V1),
    keyed_row!("report-8tMAlk91hsGoE95s", &V2),
    keyed_row!("report-9QgRYt2G9bMBZoCM", &V5, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-9ohI1VfLJP8UQQAt", &V1),
    keyed_row!("report-9rOuhxSq0oC1FJho", &V3),
    keyed_row!("report-A3jx4mv7vqyL3ocP", &V1),
    keyed_row!("report-AJT6BTPRtqzJZcI8", &V3, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-B4mFXVKnwRbIzvqy", &V2),
    keyed_row!("report-BVAV6AAjv9T7d4ab", &V4),
    keyed_row!("report-BX6Qx9htxRicefQJ", &V2),
    keyed_row!("report-BunjwWEmIz0uBKZG", &V2),
    keyed_row!("report-CEVi8nHE9HNRoa7i", &V1),
    keyed_row!("report-CZRF1twa94yeXLbu", &V2),
    keyed_row!("report-ClfCtG1RHbGJOXYi", &V3),
    keyed_row!("report-CpMpZKkg0hZvBho8", &V2),
    keyed_row!("report-Cz5P9ecUeFN9nshB", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-DD1SyYGWGoJxCIQv", &V1),
    keyed_row!("report-DG7RK1e6cHgUh0Ss", &V2),
    keyed_row!("report-DHoJ12xBoTEJ8UAv", &V3),
    keyed_row!("report-Dp6XRFDdEkdWzThH", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-DqaUidbAUEASpTan", &V1),
    keyed_row!("report-EBdwoTy2hKP5yBsL", &V1),
    keyed_row!("report-EF7AoY17ksDEe5Ig", &V2),
    keyed_row!("report-EYlrJkQrqRbZFHs9", &V1),
    keyed_row!("report-EbeSHrwSFD35VSPj", &V6, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-EbkRyg8ZrFKqELAE", &V1),
    keyed_row!("report-Ee4EtE8iql0L2lvY", &V1),
    keyed_row!("report-Ej5ZeunrMGbkLr44", &V5),
    keyed_row!("report-Ek8gUzpBx0XsvGXi", &V2),
    keyed_row!("report-EqmQhOuWvrxgehaj", &V6),
    keyed_row!("report-F8MUiGlrespwdMAP", &V2),
    keyed_row!("report-FafQSyPAGQGN01IS", &V2),
    keyed_row!("report-GPgCvOpdYAXj0Dhs", &V1),
    keyed_row!("report-GUjPwj5aoYBp5bmz", &V2),
    keyed_row!("report-H54AWYvvCyD2eg3u", &V5),
    keyed_row!("report-H7LJssDJFhd4CyDX", &V1),
    keyed_row!("report-HDnyY89Xu5CWmbG1", &V19),
    keyed_row!("report-HGvDhm69Sixsb6i5", &V7, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-HIIDfXs8KNQp29dd", &V1),
    keyed_row!("report-HQCgRQx66KQ5cWZP", &V2),
    keyed_row!("report-HWd27Vwo1kAuzBe9", &V2),
    keyed_row!("report-HZw1r3Ecaki6VSJ3", &V1),
    keyed_row!("report-HbTPKmdoXsXJHDub", &V2),
    keyed_row!("report-IIj9QiLe6GaK4wVM", &V1),
    keyed_row!("report-J5ppzAs19et6dOR0", &V5, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-JIE5Y57zGd662kkX", &V2),
    keyed_row!("report-JTBYALnB4EUTTl3l", &V2),
    keyed_row!("report-JUiEHe1YLyokvmOT", &V7, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-K2mlT6jJvst0H25i", &V2),
    keyed_row!("report-KI3Zsvr52MEXAVlz", &V1),
    keyed_row!("report-KTqi76HDRY1fHhy6", &V1),
    keyed_row!("report-KWVJzcrPHzKJhwab", &V7, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-Kf03HDbkLHLXcfA4", &V2),
    keyed_row!("report-Ki98xlDeQ6UO5xPL", &V2),
    keyed_row!("report-KtuQZIUoTnZq8MOi", &V5),
    keyed_row!("report-LDd0By2OZSsD1Nqj", &V3),
    keyed_row!("report-LJQxjAd6H3rJu35l", &V2),
    keyed_row!("report-LbEfCUQNhNArdDB6", &V2),
    keyed_row!("report-LefDR4dJ4lJEmzjG", &V3),
    keyed_row!("report-Lq21PTxTKoffz9dx", &V1),
    keyed_row!("report-LqJU7iEXG3nJwhUz", &V3),
    keyed_row!("report-MBGyvhVdl463zGof", &V1),
    keyed_row!("report-MRIuy1WmVmqjrux8", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-MXvCagfD6qCK5pNM", &V1),
    keyed_row!("report-MdhLgcBQiscT8hml", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-MeHokp29POlUzMnK", &V1),
    keyed_row!("report-MthAhY4cKE5QA8HX", &V2),
    keyed_row!("report-N48y6n8tIBuRI8Ej", &V1),
    keyed_row!("report-NIOYxJahsTrC5WMf", &V2),
    keyed_row!("report-NL2fTxSlrjqznJHU", &V1),
    keyed_row!("report-NOTJxZ7TZTfPgmPR", &V1),
    keyed_row!("report-NY8wUqBmuSKmLgcn", &V3),
    keyed_row!("report-NYqi5FLTSQAAMj0V", &V3),
    keyed_row!("report-Nh3K6O7k01l695OG", &V2),
    keyed_row!("report-O7LQJpryTmkr6u0c", &V1),
    keyed_row!("report-Ob7TiHQQaUgYUB0H", &V2),
    keyed_row!("report-OszIdbbOGw9P6tRD", &V3),
    keyed_row!("report-P4znPOcS3jytpZrX", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-P70QCzswAHRD2Jj8", &V1),
    keyed_row!("report-PQ50Z4y13n1sj4s9", &V1),
    keyed_row!("report-PTdYK3WweXDcW7W5", &V2),
    keyed_row!("report-PaRtRcGNsYau1Rrt", &V3),
    keyed_row!("report-PayOnUkvk9Y2XAZi", &V2),
    keyed_row!("report-PbK908vvJuKyJKk2", &V2),
    keyed_row!("report-PwXC5myJ6mNqc6v0", &V7),
    keyed_row!("report-QCDzgwqwIbbNNKdK", &V2),
    keyed_row!("report-QTrovNMeJT8Zlg0b", &V2),
    keyed_row!("report-QjrDZyWBNdeRQc4f", &V2),
    keyed_row!("report-QsSAxv9WCa68SIyV", &V12, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-RY5JIU5pTHNnvOje", &V1),
    keyed_row!("report-RjDQnj7Q7S3NFknv", &V2),
    keyed_row!("report-Rv5133Q0g5Ze0eVs", &V2),
    keyed_row!("report-RyIfVM32zPhZMGzp", &V2),
    keyed_row!("report-S4E5EGfz4cX6aH7D", &V1),
    keyed_row!("report-SCV12VPg8gC1fEjW", &V2),
    keyed_row!("report-SKRnQ7WHSwhC3efI", &V10, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-SWA5kcRC9fnNZcSg", &V2),
    keyed_row!("report-T4ECGzOigCheipJH", &V2),
    keyed_row!("report-TBRRKNR4C1BYqnmT", &V4),
    keyed_row!("report-TSkTnyWEGCcAHsjv", &V3),
    keyed_row!("report-TcvSGRnPZceYZUwY", &V4),
    keyed_row!("report-ThIlbrCitE0sFjof", &V2),
    keyed_row!("report-TlGE8aucf2QFHn8k", &V2),
    keyed_row!("report-TtBg0vUvRlVfQh7H", &V3),
    keyed_row!("report-TydM32Slo2Jj0FsW", &V1, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-U1PowM2ecV8Zfzqr", &V2),
    keyed_row!("report-U8hPICAumbq7a9u4", &V3),
    keyed_row!("report-UKMojZFx3nADqRcA", &V2),
    keyed_row!("report-UWYeZiCCOjSozoHp", &V1),
    keyed_row!("report-V4EkrY5Sxp39dwOR", &V3),
    keyed_row!("report-VSxyOnartQVOqW85", &V4),
    keyed_row!("report-Vfr8Y45ouKtQdt1V", &V3),
    keyed_row!("report-VlH1oWduNuG7ncL5", &V3),
    keyed_row!("report-VzFxwQ4ogqmEqb3W", &V3, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-W3Ooqt5BJESdzbDL", &V2),
    keyed_row!("report-W5B93hxouET9lzMw", &V8),
    keyed_row!("report-WJRmOxo8GPEGkiZJ", &V2),
    keyed_row!("report-WS9XVhH5hrmfOtJS", &V1, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-WoflnbjUdczWV2lA", &V2),
    keyed_row!("report-WpMe61lYrdTd0doV", &V2),
    keyed_row!("report-WtNGJncJd5dJfots", &V1),
    keyed_row!("report-XTDmcJKsXVA71RG8", &V8),
    keyed_row!("report-XTE5UzgaEMA0LjI3", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-XZHr3C8afZMRNzdZ", &V2),
    keyed_row!("report-XmUk0xwijRcp70wr", &V2),
    keyed_row!("report-YEEV1IRVnOBI1AMM", &V1),
    keyed_row!("report-YMcWWdJZGqYM33LG", &V3),
    keyed_row!("report-YdblcvOwIeTB27cu", &V2),
    keyed_row!("report-YfGXyiyqNPLxI5OA", &V1),
    keyed_row!("report-YiPben2dA7qVux4U", &V2),
    keyed_row!("report-YxuubDeDGHzEupWw", &V2),
    keyed_row!("report-Z7bOphnVM1r4jQTl", &V1),
    keyed_row!("report-Z7s3iVXIVIOI1JEe", &V3),
    keyed_row!("report-ZUNeHKqF0G8fRjwL", &V2),
    keyed_row!("report-ZZ9Qlzf0gWAWHWzD", &V6, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-ZbRrnc3OiKd3FVHO", &V2),
    keyed_row!("report-a6tS156TXTsXrGrO", &V2),
    keyed_row!("report-aDU2C0cHl35Is7Db", &V2),
    keyed_row!("report-aMXBoQYPOwR8MSII", &V2),
    keyed_row!("report-aiCTCNzFJWsF42OF", &V2),
    keyed_row!("report-bA0mmMy7nszywnJT", &V1),
    keyed_row!("report-bELGA86nBZdR8443", &V3),
    keyed_row!("report-bNpznyxweZ6YwBxz", &V2),
    keyed_row!("report-bOqOjh9leLi5O4r9", &V4),
    keyed_row!("report-bRypYjLJGeJaYATH", &V3),
    keyed_row!("report-bq8kQk7PjUuQ9G3G", &V1),
    keyed_row!("report-bvgfoMFqmW48CORY", &V4),
    keyed_row!("report-bvilcWbCieSZtPYD", &V3),
    keyed_row!("report-c47eIZCNC0FV1mUn", &V2),
    keyed_row!("report-cHvmaq85alGukOmY", &V2),
    keyed_row!("report-cJBUbCHDn2xqsdFX", &V1),
    keyed_row!("report-cLy1LmDP9oRbihcU", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-cXAInZUUNiaQrHi3", &V3),
    keyed_row!("report-cffbCyy2FKTkaVF5", &V2),
    keyed_row!("report-ch0pyOPuewNjmPUT", &V7, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-chLp9VMjfQ72a76K", &V2),
    keyed_row!("report-ciB6EKvuFl1nyjJ1", &V3),
    keyed_row!("report-ciUunXV5IQ3z0nzu", &V2),
    keyed_row!("report-cnqPDbH0i4NqaVQX", &V2),
    keyed_row!("report-cp74W78yBO03AJAw", &V1),
    keyed_row!("report-d62sCvqV7p7hBZMh", &V2),
    keyed_row!("report-dM2DyqRxFw8lMM3f", &V3),
    keyed_row!("report-dST6fl4NKBPmkCrx", &V1),
    keyed_row!("report-dUtenFtM6pDO6Nkm", &V1),
    keyed_row!("report-dgOaKJIrRelnvZi6", &V3, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-dv7twXv4bDeclrTV", &V14, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-dy6YBt6IcR3Dp8bS", &V2),
    keyed_row!("report-e0iuVnJbqV4xoUo5", &V1),
    keyed_row!("report-eIy4YWoJYS44gAf3", &V2),
    keyed_row!("report-eLdiFo07BpfbFcoF", &V7, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-eYzT3bFdWL0cjypK", &V4, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-eZCJpd5Z7RyNC7ww", &V2),
    keyed_row!("report-ebEd6KxeRf8EqWWL", &V1, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-edRfnZ0cm4xfP7vZ", &V5, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-ef4hmg0zJwZJDi2w", &V5),
    keyed_row!("report-evp1RHMtP7kWiyL9", &V1),
    keyed_row!("report-eyxwI5MsHW5pBw0e", &V3),
    keyed_row!("report-fJd7KDIX67raRM6m", &V3),
    keyed_row!("report-fPCrq8zz10tV0q4v", &V3),
    keyed_row!("report-fgGU7JtUdC1LckyN", &V2),
    keyed_row!("report-fxSOclIRTU683LRi", &V2),
    keyed_row!("report-fxSrVMtvq9NlyCIR", &V1),
    keyed_row!("report-fyoHzfcXsPFLYZnu", &V3),
    keyed_row!("report-fzA2AVhGtk9xjo9H", &V3),
    keyed_row!("report-g87fnPBB9F1JEfOd", &V2),
    keyed_row!("report-gBumuZ1bvkVDzIO5", &V3),
    keyed_row!("report-gSP5hSyf4UVfY9ZG", &V1),
    keyed_row!("report-gXkH7vPXbN3U1No2", &V3),
    keyed_row!("report-gszYQeECtaIXtmyy", &V2),
    keyed_row!("report-h5fNSvlRyleMft3K", &V13, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-has7JrJVGDNSzPbH", &V2),
    keyed_row!("report-hicO7wX1GjQpguhJ", &V2),
    keyed_row!("report-hogbvRkN8Ctp7UD0", &V2),
    keyed_row!("report-hsfkDDH4Iw1Kfl9Z", &V3),
    keyed_row!("report-i4jo4KVME4jx2nx6", &V1),
    keyed_row!("report-iEn6LmqFJHTBUFQO", &V2),
    keyed_row!("report-iJDVwy3MOW8H3l8t", &V1),
    keyed_row!("report-iV304fa7ojz5Z7gO", &V1),
    keyed_row!("report-iaJlwLidh8G7FH1l", &V5, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-iaXV1sJeCqyrCFW6", &V2),
    keyed_row!("report-j0IQG0qI30ZZWbGE", &V2),
    keyed_row!("report-j0njCWKzIkitsQH4", &V2),
    keyed_row!("report-j4aW4jFhIwjKYdJY", &V1, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-jCh7Eg7KBex9mjkd", &V1),
    keyed_row!("report-jE6IF2pkPGlN2v2d", &V3),
    keyed_row!("report-jKuc2m68IArKzq0t", &V4),
    keyed_row!("report-jMbBltPB32I0CMCb", &V2),
    keyed_row!("report-jP6wls2qHFheonvr", &V2),
    keyed_row!("report-jSxnAo3tUDNxKzdH", &V3, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-jWMOCMsgPKDuwUPz", &V1),
    keyed_row!("report-ji0rGbHrPdVL4vjp", &V1),
    keyed_row!("report-jrqsTcQxraZpWrYi", &V2),
    keyed_row!("report-jxN7ZDUbzVt6KMrh", &V2),
    keyed_row!("report-kAP0NjviekruXzgl", &V1, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-kOqYq4G23tSP0n6r", &V8),
    keyed_row!("report-kXjtxMhAeiPyykZR", &V2),
    keyed_row!("report-kXmFhY73ctDidFSw", &V1),
    keyed_row!("report-kx9mwMUQVlBamPKC", &V3),
    keyed_row!("report-kyxa7LsVsBRY8crK", &V3),
    keyed_row!("report-lOMjvvfRJ1znCKLl", &V3),
    keyed_row!("report-lgKSOxcQ8pkaIw9m", &V1),
    keyed_row!("report-lmozjOdaizHOT94L", &V2),
    keyed_row!("report-lmqxOlRdugJGbixe", &V1),
    keyed_row!("report-ltS2629UQyndPYrl", &V2),
    keyed_row!("report-mS2tONnKyQGI1IEQ", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-mWujhqAOVVVzc4wh", &V3),
    keyed_row!("report-mu1k0RToQyZW1lYQ", &V10, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-mzgi7ShXDDs84cGv", &V2),
    keyed_row!("report-n3ZlzplAztH4qEFe", &V7, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-n6NbQLqKfiylKXEs", &V1),
    keyed_row!("report-nJT0Z2WinD3RjVSx", &V3),
    keyed_row!("report-nM059OeyEiopTrYI", &V2),
    keyed_row!("report-ncuaYT2mcXKxxRdd", &V3),
    keyed_row!("report-noCL0PToBiV4yiU8", &V2),
    keyed_row!("report-ntMbELYfqBgPj1e7", &V5),
    keyed_row!("report-oCQtM7woxojqqtHO", &V2),
    keyed_row!("report-oCcjqXBIWHy3KSWK", &V1),
    keyed_row!("report-oYcgbv1seQVrp9tX", &V1),
    keyed_row!("report-ocpEEFGK4WGYbaB7", &V1),
    keyed_row!("report-olr58rqzAJGiy8o7", &V3),
    keyed_row!("report-omCU3goUJ2zDtjbO", &V1),
    keyed_row!("report-osDtLEuv40bG48JG", &V1),
    keyed_row!("report-p3ufgDXkGFzJ2s7N", &V2),
    keyed_row!("report-ph0cHJ4iwVA7T85N", &V2),
    keyed_row!("report-pq2I8OA5RgrnaQkZ", &V3),
    keyed_row!("report-pwbZf2sc9XK0z0qE", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-pxnobLX5ReD3dQcR", &V1),
    keyed_row!("report-qMaSmeX6tU9KQazK", &V2),
    keyed_row!("report-qepmWWhWrw1X97PF", &V3),
    keyed_row!("report-qiAAqaGiwmthtqrj", &V7, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-qixceEBYcpYqTCDM", &V6),
    keyed_row!("report-qrgIcVpyheC5OcAs", &V1),
    keyed_row!("report-qvOkjsXFQGG1qjU8", &V2),
    keyed_row!("report-rMDWmYBjORsOeLLy", &V1),
    keyed_row!("report-rRDulIpGxIDiNo9G", &V2),
    keyed_row!("report-rY5fYsZpmJFEYyJP", &V2),
    keyed_row!("report-rYgmKfdUALFPNLpH", &V2),
    keyed_row!("report-rdeQ9sV6KVvQXAm0", &V2),
    keyed_row!("report-s6TqIZNr392ei837", &V2),
    keyed_row!("report-sOIQDUOtbMZ0CPVT", &V2),
    keyed_row!("report-stmcllz3DAmjFOho", &V2),
    keyed_row!("report-tLlIyjyC6gj9G8WO", &V7),
    keyed_row!("report-tLlazxXSKkYGcjfr", &V1),
    keyed_row!("report-tNs9IIrc6Quo61yh", &V9, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-tQN2Z2hlb3pFUHXb", &V6),
    keyed_row!("report-tauPTaW6WL8GJVpe", &V1, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-tbDAQKWwlqkR5FSH", &V2),
    keyed_row!("report-tkDkkennACJyo947", &V2),
    keyed_row!("report-tkZCYZo2EFRvN4CQ", &V2),
    keyed_row!("report-tlvhUR7XnEIeWl5g", &V2),
    keyed_row!("report-tnOKge442rb7NsU3", &V2),
    keyed_row!("report-tomrQHgeEhawiQES", &V1),
    keyed_row!("report-tpsd0m7A0hj5wbti", &V2),
    keyed_row!("report-u6z31Y4IJvELnSLj", &V3),
    keyed_row!("report-u9fg024i17r0xdQR", &V1),
    keyed_row!("report-u9ocM6OwYB2G0LY2", &V1),
    keyed_row!("report-uF1bHH25VdfArhco", &V2),
    keyed_row!("report-uPg7m70RzvxYIyCb", &V2),
    keyed_row!("report-ufEN8CjKPMfO8LgV", &V2),
    keyed_row!("report-uknD6G2Ryi8r3st1", &V2),
    keyed_row!("report-urV2duY1cYNSkKNA", &V2),
    keyed_row!("report-uu2aZjKAVFFl5eiS", &V2),
    keyed_row!("report-uv1MakxlmH2o2hLO", &V2),
    keyed_row!("report-uxerNzS4DB5rdPCo", &V2),
    keyed_row!("report-vAguRu6AEdVKkSIk", &V1),
    keyed_row!("report-vByqiLBXq4SVZ8ka", &V2),
    keyed_row!("report-vStMy6lNdLhFpIQP", &V1),
    keyed_row!("report-vWopFcAfHagL7JeS", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-vZ3odsbqWC8qmaHo", &V13),
    keyed_row!("report-vsFjS1j7sKj9Laad", &V15),
    keyed_row!("report-vxrKwgkgZyQh2VCm", &V2),
    keyed_row!("report-w8DRpEhX3kWgaAQ6", &V1),
    keyed_row!("report-wS0zhF1QtjE85yeg", &V2),
    keyed_row!("report-wlhEcjoLMHAllcG8", &V1),
    keyed_row!("report-wmHAjleJinaIRSYe", &V4),
    keyed_row!("report-x8ojj9tNHOu9dp75", &V5),
    keyed_row!("report-xiW5xMAuxgIpGA7j", &V3),
    keyed_row!("report-xpzAaTTcNdkl5Unu", &V2),
    keyed_row!("report-xsVIjIsKCgd6wiaU", &V1),
    keyed_row!("report-xwQFCodDSiTDhGD5", &V1),
    keyed_row!("report-yIOqFlLpFxE5im0M", &V1),
    keyed_row!("report-yKLSWTooYgxo02rF", &V2),
    keyed_row!("report-yLlybNTKIYnku6KT", &V1),
    keyed_row!("report-yO6Kzy3KtcJ0I7fr", &V2, ACCEPTANCE_EXPLICIT),
    keyed_row!("report-yZz0ZTvWGSn0WlX2", &V3),
    keyed_row!("report-yfCv2903JMsRkyEi", &V2),
    keyed_row!("report-zFn3ydDJOyL8kJ96", &V1),
    keyed_row!("report-zPO5YApHRAVa3Rwl", &V1),
    keyed_row!("report-zwmfu2DoodFPZ4bY", &V5, ACCEPTANCE_EXPLICIT),
];

/// How many reports the published inventory holds: the union of the classes above.
const CATALOG_LEN: usize = SPELLED.len() + KEYED_ROWS.len();

/// The catalog the emulator serves, in the ascending report-id order `ListReports` uses.
///
/// The UNION of [`SPELLED`] and [`KEYED_ROWS`] — a report belongs to the published inventory
/// whichever of them transcribes its key — sorted the way the store keys it, by `ReportId`
/// byte for byte, which is the total order the enumeration walks.
pub const CATALOG: &[Expected] = &MERGED;

/// See [`CATALOG`].
static MERGED: [Expected; CATALOG_LEN] = merged();

/// [`SPELLED`] and [`KEYED_ROWS`] as one table in `ReportId` order.
///
/// A merge of two sorted runs: each class transcribes the recorded keys in the order the
/// recording lists them, which is that same order.
const fn merged() -> [Expected; CATALOG_LEN] {
    let mut rows = [SPELLED[0]; CATALOG_LEN];
    let mut spelled = 0;
    let mut keyed = 0;
    let mut at = 0;
    while at < CATALOG_LEN {
        let from_spelled = if spelled == SPELLED.len() {
            false
        } else if keyed == KEYED_ROWS.len() {
            true
        } else {
            precedes(SPELLED[spelled].id, KEYED_ROWS[keyed].id)
        };
        if from_spelled {
            rows[at] = SPELLED[spelled];
            spelled += 1;
        } else {
            rows[at] = KEYED_ROWS[keyed];
            keyed += 1;
        }
        at += 1;
    }
    rows
}

/// Whether `left` sorts before `right` the way the store's `BTreeMap` keyed by `ReportId`
/// orders them: byte by byte, the shorter of two common prefixes first.
const fn precedes(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    let mut index = 0;
    while index < left.len() && index < right.len() {
        if left[index] != right[index] {
            return left[index] < right[index];
        }
        index += 1;
    }
    left.len() < right.len()
}

/// One emulator over `engine`, so a suite can reach the same store the handler reads —
/// the secret its pagination cursors are sealed under, for instance.
pub fn emulator_on(engine: Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One emulator: a router carrying only this service, over one shared engine.
pub fn emulator() -> MultiServiceRouter {
    emulator_on(Arc::new(engine::InMemoryEngine::new()))
}

/// What the emulator answered: the HTTP status, the `x-amzn-errortype` header a restJson1
/// client resolves an error shape from, and the JSON body.
pub struct Answer {
    pub status: u16,
    /// The `x-amzn-errortype` header, or the empty string when the answer carries none —
    /// which is every success. Carried here so a suite asserting the SHAPE a refusal
    /// travels in does not need a sender of its own.
    pub error_type: String,
    pub body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    pub fn error_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }

    /// The `reports` list a paginated report operation returns.
    pub fn reports(&self) -> &[Value] {
        self.body["reports"].as_array().map_or(&[], |items| items)
    }

    /// The `nextToken` the answer carries, if any.
    pub fn next_token(&self) -> Option<String> {
        self.body["nextToken"].as_str().map(str::to_string)
    }
}

pub async fn get(router: &MultiServiceRouter, uri: &str) -> Answer {
    get_signed(router, uri, SIGNED_FOR_EU_WEST_1).await
}

/// One request under ANY method, with the body that method carries: the sender a suite
/// needs for a write, a removal or a read alike, so no suite grows a second copy of the
/// request builder. `get` above is this one specialised to a read.
pub async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Bytes) -> Answer {
    send_signed(router, method, uri, body, Some(SIGNED_FOR_EU_WEST_1)).await
}

/// The ONE request builder of this harness: `method` and `uri`, the body that method
/// carries, and the credential scope to present — `None` for a request that presents none
/// at all, which is a request a client can make and which the service still has to answer
/// from its own state.
pub async fn send_signed(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Bytes,
    authorization: Option<&str>,
) -> Answer {
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", ENDPOINT);
    if !body.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    if let Some(scope) = authorization {
        builder = builder.header("authorization", scope);
    }
    let request = builder
        .body(body)
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = error_type_of(&response);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// The `x-amzn-errortype` header of one answer, or the empty string when it carries none.
fn error_type_of(response: &::http::Response<Bytes>) -> String {
    response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

pub async fn get_signed(router: &MultiServiceRouter, uri: &str, authorization: &str) -> Answer {
    send_signed(router, "GET", uri, Bytes::new(), Some(authorization)).await
}

/// `InquiryStatus`'s non-terminal value — the status `CreateComplianceInquiry` answers its
/// 202 with, and the one the clock takes an inquiry off once its processing is due to be
/// over.
pub const INQUIRY_PROCESSING: &str = "PROCESSING";

/// How long a suite waits for the transition the CLOCK owes an inquiry before giving up.
///
/// Generous on purpose: it bounds the wait on a CONDITION, not the span itself
/// (`crate::state::INQUIRY_PROCESSING_SPAN`), so a loaded or slow host cannot turn the wait
/// into a failure.
pub const SETTLE_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(30);

/// How long one turn of the settle poll rests before looking again.
///
/// `std::thread::sleep` rather than `tokio::time::sleep`: the workspace pins tokio without
/// its `time` feature.
const SETTLE_POLL_INTERVAL: ::std::time::Duration = ::std::time::Duration::from_millis(20);

/// `GetComplianceInquiryMetadata` for one inquiry.
pub async fn get_compliance_inquiry_metadata(
    router: &MultiServiceRouter,
    inquiry_id: &str,
) -> Answer {
    get(
        router,
        &format!("/v1/compliance-inquiry/getMetadata?complianceInquiryId={inquiry_id}"),
    )
    .await
}

/// Wait until `inquiry_id`'s processing is OVER — until a metadata read reports any
/// `InquiryStatus` but [`INQUIRY_PROCESSING`] — and answer the status it settled to.
///
/// The ONE place this crate's suites wait out the transition the clock owes an inquiry: the
/// handlers store the due instant rather than sleeping, so a suite that needs a settled
/// inquiry (an export, for instance, which is refused while one is still being processed)
/// polls for that CONDITION instead of resting for a fixed span. `case` names the row that
/// is waiting.
pub async fn settled_inquiry_status(
    router: &MultiServiceRouter,
    case: &str,
    inquiry_id: &str,
) -> String {
    let deadline = ::std::time::Instant::now() + SETTLE_DEADLINE;
    loop {
        let answer = get_compliance_inquiry_metadata(router, inquiry_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: the metadata read must be served while waiting for the inquiry to \
             settle, got {} with {:?}",
            answer.status, answer.body
        );
        let status = answer.body["complianceInquiryDetail"]["status"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if status != INQUIRY_PROCESSING {
            return status;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the inquiry must leave {INQUIRY_PROCESSING:?}, got {status:?}"
        );
        ::std::thread::sleep(SETTLE_POLL_INTERVAL);
    }
}

pub async fn list_reports(router: &MultiServiceRouter, query: &str) -> Answer {
    get(router, &format!("/v1/report/list{query}")).await
}

/// A case label for one page size, for a suite walking the catalog at several of them.
pub fn page_size_case(max_results: Option<i32>) -> String {
    match max_results {
        None => "maxResults absent".to_string(),
        Some(size) => format!("maxResults={size}"),
    }
}

/// Every entry of ONE whole walk of `ListReports` at `max_results`, in the order the pages
/// reported them, each paired with the 1-based page it came on.
///
/// The ONE catalog walker of this crate's suites: a suite asserting about the entries, the
/// pages they arrive on, or how a page size changes them builds on this rather than on a
/// copy of the paging loop. It asserts only what makes the walk a walk — every page is
/// served, a page holds at most `maxResults` entries, and the walk terminates — so each
/// suite's own rule is asserted over what it hands back.
pub async fn walk_reports(
    router: &MultiServiceRouter,
    case: &str,
    max_results: Option<i32>,
) -> Vec<(usize, Value)> {
    let mut entries: Vec<(usize, Value)> = Vec::new();
    let mut token: Option<String> = None;
    let mut page = 0usize;
    loop {
        page += 1;
        assert!(
            page <= CATALOG.len() + 1,
            "case {case:?}: a walk of {} reports must terminate, got {page} pages",
            CATALOG.len()
        );
        let mut query = String::new();
        if let Some(size) = max_results {
            query.push_str(&format!("?maxResults={size}"));
        }
        if let Some(value) = token.as_deref() {
            query.push(if query.is_empty() { '?' } else { '&' });
            query.push_str(&format!("nextToken={value}"));
        }
        let answer = list_reports(router, &query).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: page {page} of the enumeration must be served, got {} with {:?}",
            answer.status, answer.body
        );
        if let Some(size) = max_results {
            assert!(
                i32::try_from(answer.reports().len()).unwrap_or(i32::MAX) <= size,
                "case {case:?}: page {page} is cut at maxResults, got {} entries",
                answer.reports().len()
            );
        }
        for summary in answer.reports() {
            entries.push((page, summary.clone()));
        }
        match answer.next_token() {
            None => break,
            Some(issued) => token = Some(issued),
        }
    }
    entries
}

pub async fn list_report_versions(router: &MultiServiceRouter, query: &str) -> Answer {
    get(router, &format!("/v1/report/listVersions{query}")).await
}

pub async fn get_report_metadata(router: &MultiServiceRouter, query: &str) -> Answer {
    get(router, &format!("/v1/report/getMetadata{query}")).await
}

pub async fn get_term_for_report(router: &MultiServiceRouter, query: &str) -> Answer {
    get(router, &format!("/v1/report/getTermForReport{query}")).await
}

pub async fn get_report(router: &MultiServiceRouter, query: &str) -> Answer {
    get(router, &format!("/v1/report/get{query}")).await
}

/// What following an announced document URL served: the status, the content type and the
/// raw bytes — a document is not JSON, so it is kept as bytes rather than parsed.
pub struct Served {
    pub status: u16,
    pub content_type: String,
    pub bytes: Bytes,
}

/// Follow a `documentPresignedUrl` the service announced, exactly as a client does:
/// addressed to the endpoint that URL names ([`ENDPOINT`]) and with NO credential of any
/// kind, since the URL carries the token that authorises the fetch.
///
/// Asserts the announcement is absolute and names this service's own endpoint, so the URL a
/// suite follows is the one a client could follow; `case` names the row that announced it.
pub async fn follow_announced_url(
    router: &MultiServiceRouter,
    case: &str,
    url: &str,
) -> Served {
    let rest = url
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("case {case}: an announced URL is absolute, got {url:?}"));
    let (host, path_and_query) = rest
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case}: an announced URL carries a path, got {url:?}"));
    assert_eq!(
        host, ENDPOINT,
        "case {case}: an announced URL must name the endpoint the caller reached, got {url:?}"
    );

    let request = ::http::Request::builder()
        .method("GET")
        .uri(format!("/{path_and_query}"))
        .header("host", ENDPOINT)
        .body(Bytes::new())
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Served {
        status,
        content_type,
        bytes: response.into_body(),
    }
}
