// SPDX-License-Identifier: CC0-1.0

//! What an `exportArn` the caller supplies has to BE, read through the operations that
//! read one.
//!
//! The grammar is the shared one every service in this workspace reads a
//! caller-supplied resource ARN against (`service_common::arn`): six colon-separated
//! fields, a first field of literally `arn`, a non-empty partition, a vendor field
//! equal to this service's namespace and a non-empty resource — with the Region and
//! the account deliberately allowed to be empty, as AWS writes a partition-global or
//! account-less resource. On top of it this service adds its own part of the rule: the
//! modelled `ExportArn` length bound and a resource path whose last element is an
//! `export/<id>` pair with a non-empty id.
//!
//! The table below spans that grammar's dimensions — the field count, the `arn`
//! literal and its case, an empty partition, an empty and a differently cased vendor,
//! empty Region and account fields, and colons inside the resource — and drives each
//! row through `GetExport`, which separates "not an export ARN of this service"
//! (`InvalidParameterValueException`) from "an export ARN naming no stored export"
//! (`NoSuchExportException`). The round trip then drives the same reader with the ARN
//! `StartDomainExport` MINTS, so the form this service writes is a form it reads.

use serde_json::json;

use crate::domain_export_lifecycle::{
    call, emulator, emulator_with_domains, error_code, member, ok_call,
};

/// How `GetExport` answered one candidate `exportArn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// Not an export ARN of this service at all: refused on the parameter.
    NotAnExportArn,
    /// A well-formed export ARN of this service that names no stored export.
    NamesNoExport,
}

impl Verdict {
    /// The modelled error shape this verdict is reported as.
    fn error_code(self) -> &'static str {
        match self {
            Self::NotAnExportArn => "InvalidParameterValueException",
            Self::NamesNoExport => "NoSuchExportException",
        }
    }
}

/// One row of the grammar: a candidate value and what the service must make of it.
///
/// Every candidate is at least 20 characters, so the modelled `@length(20, 2048)` of
/// `ExportArn` (source: `smithy_query(query="shape", shape="ExportArn")`) is satisfied
/// and the ARN grammar is what answers.
const GRAMMAR: &[(&str, &str, Verdict)] = &[
    (
        "the `arn` literal in upper case names no ARN",
        "ARN:aws:sdb:us-west-2:000000000000:export/abc123",
        Verdict::NotAnExportArn,
    ),
    (
        "a candidate padded with surrounding space",
        " arn:aws:sdb:us-west-2:000000000000:export/abc123 ",
        Verdict::NotAnExportArn,
    ),
    (
        "an empty vendor field names no service",
        "arn:aws::us-west-2:000000000000:export/abc123",
        Verdict::NotAnExportArn,
    ),
    (
        "this service's namespace in upper case is another vendor",
        "arn:aws:SDB:us-west-2:000000000000:export/abc123",
        Verdict::NotAnExportArn,
    ),
    (
        "a vendor merely beginning with this service's namespace",
        "arn:aws:sdb-exports:us-west-2:000000000000:export/abc123",
        Verdict::NotAnExportArn,
    ),
    (
        "six fields whose resource field is empty",
        "arn:aws:sdb:us-west-2:000000000000:",
        Verdict::NotAnExportArn,
    ),
    (
        "seven fields, the seventh an `export:<id>` resource rather than `export/<id>`",
        "arn:aws:sdb:us-west-2:000000000000:export:abc123def456",
        Verdict::NotAnExportArn,
    ),
    (
        "an empty Region and account, as a partition-global resource is written",
        "arn:aws:sdb:::export/abc123def456789",
        Verdict::NamesNoExport,
    ),
    (
        "an empty Region alone",
        "arn:aws:sdb::000000000000:export/abc123def456",
        Verdict::NamesNoExport,
    ),
    (
        "an empty account alone",
        "arn:aws:sdb:eu-central-1::export/abc123def456",
        Verdict::NamesNoExport,
    ),
    (
        "a resource field carrying a colon of its own before the export element",
        "arn:aws:sdb:us-west-2:000000000000:domain/my:domain/export/abc123",
        Verdict::NamesNoExport,
    ),
    (
        "another partition's government ARN",
        "arn:aws-us-gov:sdb:us-gov-west-1:000000000000:export/abc123",
        Verdict::NamesNoExport,
    ),
];

/// Every row of [`GRAMMAR`], read through `GetExport`.
#[tokio::test]
async fn get_export_reads_an_export_arn_against_the_shared_arn_grammar() {
    let router = emulator();
    for (what, candidate, verdict) in GRAMMAR {
        let (status, body) = call(&router, "GetExport", &json!({ "exportArn": candidate })).await;
        assert_eq!(
            status, 400,
            "case {what}: expected HTTP 400 for {candidate:?}, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            verdict.error_code(),
            "case {what}: expected {expected} for {candidate:?}, got {body:?}",
            expected = verdict.error_code(),
        );
    }
}

/// The ARN `StartDomainExport` mints is read back by `GetExport` through that same
/// grammar, so what this service WRITES is a value it reads.
///
/// The domain names span the syntax the service admits — the documented minimum
/// length, a hyphenated name, an underscored one and a dotted one — so the resource
/// path the mint builds varies along the only part of it the caller chooses.
#[tokio::test]
async fn a_minted_export_arn_is_read_back_by_get_export() {
    let domains = ["dom", "my-domain", "order_items", "events.v2"];
    let router = emulator_with_domains(&domains);
    for domain in domains {
        let started = ok_call(
            &router,
            "StartDomainExport",
            &json!({ "domainName": domain, "s3Bucket": "roundtrip-bucket" }),
        )
        .await;
        let minted = member(&started, "exportArn")
            .unwrap_or_else(|| panic!("case {domain}: StartDomainExport answered no exportArn"));

        let reported = ok_call(&router, "GetExport", &json!({ "exportArn": &minted })).await;
        assert_eq!(
            member(&reported, "exportArn").as_deref(),
            Some(minted.as_str()),
            "case {domain}: expected GetExport to report the minted ARN {minted:?}, got \
             {reported:?}"
        );
        assert_eq!(
            member(&reported, "domainName").as_deref(),
            Some(domain),
            "case {domain}: expected GetExport to report the exported domain, got {reported:?}"
        );
    }
}
