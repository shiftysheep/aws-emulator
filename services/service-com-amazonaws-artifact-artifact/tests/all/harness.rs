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
const V9: [i64; 9] = ascending();
/// See [`V1`].
const V13: [i64; 13] = ascending();
/// See [`V1`].
const V14: [i64; 14] = ascending();
/// See [`V1`].
const V15: [i64; 15] = ascending();
/// See [`V1`].
const V16: [i64; 16] = ascending();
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

/// The catalog the emulator serves, in the ascending report-id order `ListReports` uses.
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
pub const CATALOG: &[Expected] = &[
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
    Expected {
        id: "report-2qxiJVQcB8Y6i4h4",
        name: "AWS Artifact report report-2qxiJVQcB8Y6i4h4",
        series: KEYED_SERIES,
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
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
    // title, its `ISO` series, two published versions, `PUBLISHED` state and `PUBLIC`
    // visibility; it discloses neither the category nor the acceptance class nor the period
    // text, so those are the catalog's inference for a certificate letter and the width beside
    // it is not a recorded one.
    Expected {
        id: "report-CBwlYI1PGW4jKnah",
        name: "ISO/IEC 20000-1:2018 Certificate letter with Scope",
        series: "ISO",
        category: "Certifications and Attestations",
        acceptance_type: "PASSTHROUGH",
        period_fraction_digits: 0,
        period_width_is_recorded: false,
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
