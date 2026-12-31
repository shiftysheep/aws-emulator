// SPDX-License-Identifier: CC0-1.0

//! How a job document's SUBSTITUTION PLACEHOLDERS are resolved into the document a
//! device is handed and a reader reports post-substitution.
//!
//! A job document carries placeholders of two kinds, and the service resolves BOTH when
//! it serves the resolved view:
//!
//! * `${aws:iot:parameter:<key>}` — resolved from the job's own `documentParameters`,
//!   "the values the job document's substitution parameters resolve to"
//!   (`CreateJobRequest$documentParameters`).
//! * `${aws:iot:package:<packageName>:version:<versionName>:attributes:<attributeKey>}`
//!   — resolved from the ATTRIBUTES of a package version the job is associated with
//!   through `destinationPackageVersions`, "the package version Amazon Resource Names
//!   (ARNs) that are installed on the device when the job successfully completes"
//!   (`smithy_query(query="doc",shape="CreateJobRequest",
//!   member="destinationPackageVersions")`). A version's `attributes` are "metadata that
//!   can be used to define a package version's configuration. For example, the S3 file
//!   location, configuration options that are being sent to the device or fleet"
//!   (`CreatePackageVersionRequest$attributes`) — which is exactly what such a
//!   placeholder stands for.
//!
//! The association is what makes a placeholder resolvable: only the versions the job
//! NAMES are consulted, so a placeholder naming a version the job is not associated
//! with — or an attribute the named version does not carry — is reported as written,
//! because nothing here knows what it resolves to. Both kinds resolve in ONE pass over
//! the document in this module, so every server of the resolved view (the reader of a
//! job's document and the copy a job's executions hand the device) resolves the same
//! placeholders the same way.
//!
//! A job document also carries a THIRD placeholder form, the pre-signed download URL
//! ([`PRESIGNED_URL_OPENERS`]), which stands for an S3 object the DEVICE fetches rather
//! than for a value the service substitutes from its own records. It is resolved only
//! into the copy a device is handed, against the role `presignedUrlConfig` names, and the
//! create that would deploy a document whose placeholders are malformed or whose objects
//! that role may not read is refused ([`unterminated_placeholder`],
//! [`role_cannot_read_placeholder_object`]).
//!
//! The document BEFORE substitution is the stored one, which is what a reader asked for
//! the pre-substitution view reports ([`super::RegisteredJob::document`]).

use super::*;

/// How AWS IoT's job-document substitution writes a parameter into a job document:
/// the parameter's key inside `${aws:iot:parameter:…}`.
const JOB_DOCUMENT_PARAMETER_OPEN: &str = "${aws:iot:parameter:";

/// How AWS IoT's Software Package Catalog writes a package version's ATTRIBUTE into a
/// job document: the package name, the version name and the attribute key inside
/// `${aws:iot:package:…}`, as
/// [`package_attribute_placeholder_key`] lays the three out.
const JOB_DOCUMENT_PACKAGE_OPEN: &str = "${aws:iot:package:";

/// The text a package-attribute placeholder carries between
/// [`JOB_DOCUMENT_PACKAGE_OPEN`] and its closing brace:
/// `<packageName>:version:<versionName>:attributes:<attributeKey>`.
///
/// It is the KEY one attribute of one package version is addressed by in a job document,
/// so building the bindings and scanning the document use this one spelling and cannot
/// disagree about it.
pub fn package_attribute_placeholder_key(
    package_name: &str,
    version_name: &str,
    attribute_key: &str,
) -> String {
    format!("{package_name}:version:{version_name}:attributes:{attribute_key}")
}

/// Every package-attribute placeholder a job's PACKAGE ASSOCIATION resolves, keyed by
/// the text [`package_attribute_placeholder_key`] spells.
///
/// `destination_package_versions` are package version ARNs, so the package and version
/// each one names are read out of the ARN
/// ([`::service_common::iot_jobs::package_version_from_arn`]) and looked up in the
/// catalog `packages` holds: every attribute of every version the job names becomes one
/// binding. An ARN that is not a package version ARN, and one naming a package or a
/// version the catalog does not hold, contributes nothing — there is no attribute value
/// to substitute — so a placeholder for it is left as written.
///
/// The bindings are bounded by the association itself: a job names at most
/// [`MAX_DESTINATION_PACKAGE_VERSIONS`] versions, and "the combined size of all the
/// attributes on a package version is limited to 3KB"
/// (`CreatePackageVersionRequest$attributes`).
pub fn job_package_attributes(
    packages: &BTreeMap<String, RegisteredPackage>,
    destination_package_versions: &[String],
) -> BTreeMap<String, String> {
    let mut bindings = BTreeMap::new();
    for arn in destination_package_versions {
        let Some((package_name, version_name)) =
            ::service_common::iot_jobs::package_version_from_arn(arn)
        else {
            continue;
        };
        let Some(version) = packages
            .get(package_name)
            .and_then(|package| package.versions.get(version_name))
        else {
            continue;
        };
        for (attribute_key, value) in &version.attributes {
            bindings.insert(
                package_attribute_placeholder_key(package_name, version_name, attribute_key),
                value.clone(),
            );
        }
    }
    bindings
}

/// Resolve a job document's substitution placeholders with the values the job's own
/// parameters and its package association supply.
///
/// Every `${aws:iot:parameter:<key>}` whose key `parameters` has a value for, and every
/// `${aws:iot:package:…:attributes:<key>}` whose attribute `package_attributes` binds
/// ([`job_package_attributes`]), is replaced by that value; a placeholder nothing binds
/// is left exactly as written, because nothing here knows what it resolves to. The
/// result is what a reader reports for the resolved view of the document, while the
/// stored document itself is the view before substitution.
///
/// `Err` carries the length in bytes the resolved document reached, for a document whose
/// placeholders would expand it past [`MAX_JOB_DOCUMENT_BYTES`]: the growth is checked as
/// the document is built, so one value cannot make a reader allocate without bound.
pub fn resolve_job_document(
    document: &str,
    parameters: &BTreeMap<String, String>,
    package_attributes: &BTreeMap<String, String>,
) -> Result<String, usize> {
    // Each placeholder FORM with the values it resolves from. A form whose values are
    // empty resolves nothing, so a document carrying only those is reported as written.
    let forms: [(&str, &BTreeMap<String, String>); 2] = [
        (JOB_DOCUMENT_PARAMETER_OPEN, parameters),
        (JOB_DOCUMENT_PACKAGE_OPEN, package_attributes),
    ];
    if forms.iter().all(|(_, values)| values.is_empty()) {
        return Ok(document.to_string());
    }
    let mut resolved = String::with_capacity(document.len());
    let mut rest = document;
    // One pass over the document, always taking the placeholder that comes FIRST
    // whichever form it is written in, so a document mixing the two resolves both in
    // document order and a value a substitution writes is never rescanned.
    while let Some((open, opener, values)) = forms
        .iter()
        .filter(|(_, values)| !values.is_empty())
        .filter_map(|(opener, values)| rest.find(opener).map(|open| (open, *opener, *values)))
        .min_by_key(|(open, _, _)| *open)
    {
        let (before, placeholder) = rest.split_at(open);
        let key_onwards = &placeholder[opener.len()..];
        let Some(close) = key_onwards.find('}') else {
            // No closing brace: the rest of the document carries no placeholder of this
            // form at all, and none of another form can close either, so it is reported
            // as written.
            break;
        };
        resolved.push_str(before);
        match values.get(&key_onwards[..close]) {
            Some(value) => resolved.push_str(value),
            None => resolved.push_str(&placeholder[..opener.len() + close + 1]),
        }
        if resolved.len() > MAX_JOB_DOCUMENT_BYTES {
            return Err(resolved.len());
        }
        rest = &key_onwards[close + 1..];
    }
    resolved.push_str(rest);
    if resolved.len() > MAX_JOB_DOCUMENT_BYTES {
        return Err(resolved.len());
    }
    Ok(resolved)
}

/// How a substitution placeholder of ANY form OPENS, which is what makes a placeholder
/// recognisable before its own form is known.
const PLACEHOLDER_OPEN: &str = "${";

/// What CLOSES a substitution placeholder of any form.
const PLACEHOLDER_CLOSE: char = '}';

/// What ends the JSON string a placeholder is written INSIDE — a job document is a JSON
/// document, and a placeholder stands for a value in it, so a brace beyond the string
/// holding the opener closes no placeholder.
const JSON_STRING_DELIMITER: char = '"';

/// How AWS IoT's job-document substitution writes a PRE-SIGNED DOWNLOAD URL into a job
/// document: the S3 URL of the object inside `${aws:iot:s3-presigned-url:…}`, and the
/// `-v2` spelling of the same form.
///
/// Unlike the two forms above, the value such a placeholder stands for is not held in any
/// record of this service: it is a URL minted per document for the object the placeholder
/// NAMES, under the role `presignedUrlConfig` supplies
/// ([`resolve_presigned_url_placeholders`]).
const PRESIGNED_URL_OPENERS: [&str; 2] = [
    "${aws:iot:s3-presigned-url-v2:",
    "${aws:iot:s3-presigned-url:",
];

/// The sentence a create is refused with when the job document opens a placeholder it
/// never closes.
///
/// It is entirely fixed text — it names neither the placeholder nor its position — because
/// what it reports is that the document is malformed, which is a fact about the document
/// and not about any one value in it.
pub const UNTERMINATED_PLACEHOLDER_MESSAGE: &str =
    "One or more parameters or placeholders are not terminated.";

/// Whether `document` OPENS a substitution placeholder it never closes.
///
/// A placeholder runs from `${` to the first `}` after it, inside the JSON string that
/// holds the opener and carrying no second `${` of its own. So an opener whose closing
/// brace is missing — and one whose brace comes only after the string it sits in has ended
/// ([`JSON_STRING_DELIMITER`]) or after a FURTHER opener — is a placeholder the document
/// never terminated, and the device would be handed its literal text. A document that
/// opens none is well formed whatever else it carries.
#[must_use]
pub fn unterminated_placeholder(document: &str) -> bool {
    let mut rest = document;
    while let Some(open) = rest.find(PLACEHOLDER_OPEN) {
        let after = &rest[open + PLACEHOLDER_OPEN.len()..];
        // Where the placeholder's own text must have ENDED by: the value it stands for is
        // one JSON string, and a placeholder never nests.
        let boundary = after
            .find(JSON_STRING_DELIMITER)
            .into_iter()
            .chain(after.find(PLACEHOLDER_OPEN))
            .min();
        match after.find(PLACEHOLDER_CLOSE) {
            Some(close) if boundary.is_none_or(|limit| close < limit) => {
                rest = &after[close + PLACEHOLDER_CLOSE.len_utf8()..];
            }
            _ => return true,
        }
    }
    false
}

/// Every S3 URL a pre-signed-URL placeholder of `document` names, in document order.
///
/// The URLs ALONE, because that is what both callers of this reading need: the create
/// that authorizes each object against the job's role, and the resolution that mints a
/// download URL for it. A placeholder that is never closed contributes none — such a
/// document is refused by [`unterminated_placeholder`] before anything reads it — and the
/// count is bounded by the document's own length, which is held to
/// [`MAX_JOB_DOCUMENT_BYTES`].
#[must_use]
pub fn presigned_url_placeholders(document: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = document;
    while let Some((open, opener)) = next_presigned_opener(rest) {
        let url_onwards = &rest[open + opener.len()..];
        let Some(close) = url_onwards.find(PLACEHOLDER_CLOSE) else {
            break;
        };
        found.push(url_onwards[..close].to_string());
        rest = &url_onwards[close + PLACEHOLDER_CLOSE.len_utf8()..];
    }
    found
}

/// The FIRST pre-signed-URL placeholder `rest` opens: where it opens, and the opener it is
/// written with. The two spellings are scanned together so a document mixing them is read
/// in document order.
fn next_presigned_opener(rest: &str) -> Option<(usize, &'static str)> {
    PRESIGNED_URL_OPENERS
        .into_iter()
        .filter_map(|opener| rest.find(opener).map(|open| (open, opener)))
        .min_by_key(|(open, _)| *open)
}

/// The IAM action that reads one Amazon S3 object, which is what a device does with the
/// URL a pre-signed-URL placeholder resolves to.
const S3_GET_OBJECT_ACTION: &str = "s3:GetObject";

/// What AWS IoT answers a create whose pre-signed-URL placeholder names an object the
/// job's role may not read with: the role the request supplied and the S3 URL the document
/// carries, between the fixed clauses.
///
/// Both variable parts come from the request — `presignedUrlConfig.roleArn` and the URL
/// the offending placeholder names, verbatim as the document writes it — so the sentence
/// is a template and not one recorded value.
#[must_use]
pub fn presigned_url_permission_denied_message(role_arn: &str, s3_url: &str) -> String {
    format!("Permission denied when attempting to use role {role_arn} to access s3 url {s3_url}.")
}

/// Whether the role `role_arn` names may NOT read the object the pre-signed-URL
/// placeholder `s3_url` names.
///
/// "The ARN of an IAM role that grants permission to download files from the S3 bucket
/// where the job data/updates are stored. The role must also grant permission for IoT to
/// download the files" (`PresignedUrlConfig$roleArn`): so both halves are asked, and both
/// are asked by the ONE reading of a role this service already has
/// ([`super::rule_action_role::role_bars_action`]) — the role's trust document first, then
/// the identity-based documents in force on it, capped by its permissions boundary. The
/// call is `s3:GetObject` on the object's own ARN, "for object operations,
/// `arn:aws:s3:::bucket_name/key`" (Amazon S3 User Guide, "Policies and permissions").
///
/// Nothing is barred on evidence this emulator does not have, exactly as that reading has
/// it: a URL that names no S3 object at all establishes nothing about the role, and
/// neither does an engine with no IAM store or a role ARN that store holds no role for.
#[must_use]
pub fn role_cannot_read_placeholder_object(
    iam_store: &super::rule_action_role::IamState,
    role_arn: &str,
    s3_url: &str,
) -> bool {
    let Some((bucket, key)) = ::service_common::s3_uri::url_object_address(s3_url) else {
        return false;
    };
    super::rule_action_role::role_bars_action(
        iam_store,
        role_arn,
        SERVICE_PRINCIPAL,
        S3_GET_OBJECT_ACTION,
        &format!("arn:aws:s3:::{bucket}/{key}"),
    )
}

/// The lifetime a job's pre-signed download URL is minted with when `presignedUrlConfig`
/// stated no span: 3600 seconds.
///
/// `PresignedUrlConfig$expiresInSec` states it — "How long (in seconds) pre-signed URLs
/// are valid. Valid values are 60 - 3600, the default value is 3600 seconds" — so it is
/// the service's documented default rather than a span chosen here. The RANGE that span is
/// held inside, and the holding itself, are this crate's one statement of them
/// ([`super::ota_updates::presigned_url_lifetime`]): only the default differs per member.
pub const DEFAULT_JOB_PRESIGNED_URL_EXPIRY_SEC: u64 = 3600;

/// Resolve every pre-signed-URL placeholder of `document` into a URL the DEVICE can fetch
/// the object it names from, and leave the rest of the document exactly as written.
///
/// This is the half of the job document that is not substituted from a record of this
/// service: the placeholder names an S3 object, and what replaces it is that object's own
/// address on the Amazon S3 THIS EMULATOR serves, pre-signed for `expires_in_sec` — so a
/// device that follows it downloads the very object a caller staged with `PutObject`
/// instead of leaving this emulator. The address and the signature are the framework's,
/// through the one pre-signed object URL this service mints
/// ([`super::thing_registration_reports::presigned_object_url`]), never written by hand.
///
/// A placeholder naming no S3 object at all is left AS WRITTEN: nothing here knows what
/// such a value resolves to, exactly as [`resolve_job_document`] leaves a placeholder
/// nothing binds.
///
/// `Err` carries the length in bytes the resolved document reached, for a document whose
/// minted URLs grow it past [`MAX_JOB_DOCUMENT_BYTES`] — each replacement is LONGER than
/// the placeholder it replaces, so the bound is checked as the document is built, exactly
/// as [`resolve_job_document`] checks its own. A device's copy is reported as
/// `iotjobsdataplane#JobExecution$jobDocument`, which that model declares `@length
/// 0..32768`, so a document that cannot be resolved inside the bound is refused rather
/// than stored on every targeted thing.
pub fn resolve_presigned_url_placeholders(
    document: &str,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    expires_in_sec: Option<i64>,
) -> Result<String, usize> {
    let mut resolved = String::with_capacity(document.len());
    let mut rest = document;
    while let Some((open, opener)) = next_presigned_opener(rest) {
        let (before, placeholder) = rest.split_at(open);
        let url_onwards = &placeholder[opener.len()..];
        let Some(close) = url_onwards.find(PLACEHOLDER_CLOSE) else {
            break;
        };
        resolved.push_str(before);
        let s3_url = &url_onwards[..close];
        let whole = opener.len() + close + PLACEHOLDER_CLOSE.len_utf8();
        match presigned_object_url(ctx, region, s3_url, expires_in_sec) {
            Some(minted) => resolved.push_str(&minted),
            None => resolved.push_str(&placeholder[..whole]),
        }
        if resolved.len() > MAX_JOB_DOCUMENT_BYTES {
            return Err(resolved.len());
        }
        rest = &url_onwards[close + PLACEHOLDER_CLOSE.len_utf8()..];
    }
    resolved.push_str(rest);
    if resolved.len() > MAX_JOB_DOCUMENT_BYTES {
        return Err(resolved.len());
    }
    Ok(resolved)
}

/// The location a DEVICE downloads the object the S3 URL `s3_url` names from: that
/// object's own address on the Amazon S3 this emulator serves, pre-signed for the job's
/// span.
///
/// The URL a placeholder carries is a label only as far as the OBJECT it names goes
/// ([`::service_common::s3_uri::url_object_address`], which reads every spelling of an S3
/// object URL); the address handed to the device is minted by the one pre-signed object URL
/// this service mints, so nothing of the caller's URL is ever a destination.
///
/// `None` for a value that names no S3 object, which is no location a device could fetch
/// from.
fn presigned_object_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    s3_url: &str,
    expires_in_sec: Option<i64>,
) -> Option<String> {
    let (bucket, key) = ::service_common::s3_uri::url_object_address(s3_url)?;
    Some(super::thing_registration_reports::presigned_object_url(
        ctx,
        &bucket,
        &key,
        Some(region),
        None,
        super::ota_updates::presigned_url_lifetime(
            expires_in_sec,
            DEFAULT_JOB_PRESIGNED_URL_EXPIRY_SEC,
        ),
    ))
}

/// The job document the `documentSource` URL `document_source` names, read out of the
/// Amazon S3 this emulator serves, or `None` when nothing answered for it.
///
/// "An S3 link, or S3 object URL, to the job document" (`CreateJobRequest$documentSource`):
/// the job's document IS the content of that object, so it is FETCHED — a job created this
/// way has the same document a job created with `document` has, which is what makes its
/// executions carry one and its readers report one. The read is this tree's one read of an
/// Amazon S3 object ([`::service_common::s3_object_read::read_object`]), made over the
/// emulator's own in-process transport, so it opens no socket, resolves no name and serves
/// the very object a caller staged with `PutObject`. It is bounded by
/// [`MAX_JOB_DOCUMENT_BYTES`], the most a job document may ever hold.
///
/// `None` for a value that names no S3 object, for an object the store answered it does not
/// hold or may not serve, and for bytes that are not text — in each case this emulator holds
/// no document for the job, and reports none rather than inventing one.
pub async fn document_at_source(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    document_source: &str,
) -> Option<String> {
    let (bucket, key) = ::service_common::s3_uri::url_object_address(document_source)?;
    match ::service_common::s3_object_read::read_object(
        ctx.callback(),
        region,
        &bucket,
        &key,
        None,
        MAX_JOB_DOCUMENT_BYTES,
    )
    .await
    {
        ::service_common::s3_object_read::ObjectRead::Served(bytes) => String::from_utf8(bytes).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a placeholder runs from `${` to the first `}` inside the JSON string that
    /// holds it, so a document that opens one and never closes it — including one whose
    /// brace only follows the end of that string or a further opener — is malformed
    /// whichever form it is written in, and one that closes every opener it writes is well
    /// formed.
    #[test]
    fn an_opener_with_no_closing_brace_is_an_unterminated_placeholder() {
        // The rows span what the rule generalises over: the placeholder FORM (parameter,
        // package attribute, pre-signed URL, and a form this service does not resolve at
        // all), whether the opener is closed, where the unterminated opener sits, and a
        // document carrying no placeholder at all.
        let rows: &[(&str, &str, bool)] = &[
            ("a document with no placeholder", r#"{"operation":"reboot"}"#, false),
            ("an empty document", "", false),
            (
                "a closed parameter placeholder",
                r#"{"v":"${aws:iot:parameter:version}"}"#,
                false,
            ),
            (
                "a closed package-attribute placeholder",
                r#"{"u":"${aws:iot:package:fw:version:1.0:attributes:url}"}"#,
                false,
            ),
            (
                "a closed pre-signed URL placeholder",
                r#"{"u":"${aws:iot:s3-presigned-url-v2:https://s3.us-east-1.amazonaws.com/b/k}"}"#,
                false,
            ),
            (
                "two closed placeholders of different forms",
                r#"{"a":"${aws:iot:parameter:v}","b":"${aws:iot:s3-presigned-url:https://s3.us-east-1.amazonaws.com/b/k}"}"#,
                false,
            ),
            (
                "an unterminated pre-signed URL placeholder",
                r#"{"u":"${aws:iot:s3-presigned-url-v2:https://s3.us-east-1.amazonaws.com/b/k"}"#,
                true,
            ),
            (
                "an unterminated parameter placeholder",
                r#"{"v":"${aws:iot:parameter:version"}"#,
                true,
            ),
            (
                "an opener of a form this service resolves nothing for",
                r#"{"v":"${aws:iot:thing:thingName"}"#,
                true,
            ),
            (
                "an opener at the very end of the document",
                r#"{"v":"${aws:iot:parameter:version"#,
                true,
            ),
            (
                "a closed placeholder followed by an unterminated one",
                r#"{"a":"${aws:iot:parameter:v}","b":"${aws:iot:parameter:w"}"#,
                true,
            ),
            (
                "an unterminated placeholder whose brace only follows a further opener",
                r#"{"a":"${aws:iot:parameter:v${aws:iot:parameter:w}"}"#,
                true,
            ),
        ];
        for (case, document, expected) in rows {
            let actual = unterminated_placeholder(document);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected unterminated_placeholder to be {expected}, got {actual}"
            );
        }
    }

    /// RULE: every pre-signed-URL placeholder of a document names one S3 URL, and both
    /// spellings of the form are read, in document order.
    #[test]
    fn every_presigned_placeholder_of_a_document_is_read_in_order() {
        // The rows span the spelling of the form, how many placeholders one document
        // carries, the S3 URL spelling each one names, and a document carrying
        // placeholders of the OTHER forms, which this reading contributes none for.
        let rows: &[(&str, &str, &[&str])] = &[
            ("a document with no placeholder", r#"{"op":"reboot"}"#, &[]),
            (
                "only placeholders of the substituted forms",
                r#"{"v":"${aws:iot:parameter:version}"}"#,
                &[],
            ),
            (
                "one v2 placeholder",
                r#"{"u":"${aws:iot:s3-presigned-url-v2:https://s3.us-east-1.amazonaws.com/pail/one}"}"#,
                &["https://s3.us-east-1.amazonaws.com/pail/one"],
            ),
            (
                "one placeholder in the original spelling",
                r#"{"u":"${aws:iot:s3-presigned-url:s3://pail/one}"}"#,
                &["s3://pail/one"],
            ),
            (
                "two placeholders, mixed spellings, in document order",
                r#"{"a":"${aws:iot:s3-presigned-url-v2:https://pail.s3.us-east-1.amazonaws.com/a}","b":"${aws:iot:s3-presigned-url:https://s3.us-east-1.amazonaws.com/pail/b}"}"#,
                &[
                    "https://pail.s3.us-east-1.amazonaws.com/a",
                    "https://s3.us-east-1.amazonaws.com/pail/b",
                ],
            ),
        ];
        for (case, document, expected) in rows {
            let actual = presigned_url_placeholders(document);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the span a pre-signed URL is minted for is the one the create asked for, held
    /// inside the range the member publishes, and the documented default for a create that
    /// asked for none.
    #[test]
    fn the_presigned_url_span_is_the_requested_one_inside_the_published_range() {
        // The rows span each published bound, a value between them, one past each bound,
        // a negative value and an absent member.
        let rows: &[(&str, Option<i64>, u64)] = &[
            ("no span stated", None, DEFAULT_JOB_PRESIGNED_URL_EXPIRY_SEC),
            (
                "the shortest span the member admits",
                Some(60),
                super::super::ota_updates::MIN_PRESIGNED_URL_EXPIRY_SEC,
            ),
            (
                "the longest span the member admits",
                Some(3600),
                super::super::ota_updates::MAX_PRESIGNED_URL_EXPIRY_SEC,
            ),
            ("a span between the bounds", Some(600), 600),
            (
                "one second under the shortest",
                Some(59),
                super::super::ota_updates::MIN_PRESIGNED_URL_EXPIRY_SEC,
            ),
            (
                "one second over the longest",
                Some(3601),
                super::super::ota_updates::MAX_PRESIGNED_URL_EXPIRY_SEC,
            ),
            (
                "a negative span",
                Some(-1),
                super::super::ota_updates::MIN_PRESIGNED_URL_EXPIRY_SEC,
            ),
        ];
        for (case, asked, expected) in rows {
            let actual = super::super::ota_updates::presigned_url_lifetime(
                *asked,
                DEFAULT_JOB_PRESIGNED_URL_EXPIRY_SEC,
            )
            .as_secs();
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected} seconds, got {actual}"
            );
        }
    }
}
