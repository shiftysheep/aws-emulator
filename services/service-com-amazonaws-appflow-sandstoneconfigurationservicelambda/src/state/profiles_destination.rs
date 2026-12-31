// SPDX-License-Identifier: CC0-1.0

//! What a run DELIVERS to an Amazon Connect Customer Profiles destination: the records the
//! transfer read, handed to the service that owns the domain they are ingested into.
//!
//! A flow whose destination is Customer Profiles writes into "the unique name of the Connect
//! Customer Customer Profiles domain" and "the object specified in the Connect Customer
//! Customer Profiles flow destination"
//! (`smithy_query(query="shape", shape="CustomerProfilesDestinationProperties")`) — a domain
//! and a profile object type of ANOTHER service, which owns the profiles those records are
//! keyed onto, the object types they are read through and the dead-letter queue the ones it
//! cannot key are reported on. So nothing of that ingest happens here: the records are handed
//! to that service through the entry point its own model binds for taking objects in
//! (`BatchPutProfileObject`, `PUT
//! /domains/{DomainName}/profiles/objects/batch-put-profile-object`), and what comes back is
//! how many of them it took and how many it would not.
//!
//! The hop is the one every emulated service takes to another: the request is signed with the
//! credential the framework hands this service, through the tree's one in-process signer
//! (`service_common::in_process_sigv4`), and sent over the callback transport
//! ([`::smithy_server_runtime::EmbeddedEmulator::http_connector`]), which opens no socket,
//! resolves no name and reaches nothing outside this process. The only values that reach the
//! request are the domain the destination names (held to the destination service's own
//! grammar for a domain name before it can land in a path), the object type it names, the
//! Region (held to the ARN grammar's label form before it can land in an authority) and the
//! records themselves.
//!
//! A record the destination would not take is a PUT FAILURE of the run
//! (`ErrorInfo$putFailuresCount`, "the failure count for the attempted flow"), not a failure
//! of the transfer: the run still moved what it read. Only something that stops the delivery
//! as a whole — no such domain, a destination naming no object type, no Customer Profiles
//! answering at all — is a transfer that did not happen, which [`super::flow_run`] reports as
//! the run's modelled failure state.

use ::aws_smithy_runtime_api::client::http::HttpConnector;
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::CustomerProfilesDestinationProperties;

/// The signing name Customer Profiles authenticates a request under, which is also the
/// endpoint prefix it publishes and the namespace its ARNs carry (`sigv4Name` `profile`,
/// `awsService.endpointPrefix` `profile`, `smithy_query(query="service_info")` of that
/// service's model).
const PROFILES_SIGNING_NAME: &str = "profile";

/// The URI space Customer Profiles binds its batch object ingest under
/// (`BatchPutProfileObject`: `PUT
/// /domains/{DomainName}/profiles/objects/batch-put-profile-object`).
const BATCH_INGEST_SPACE: &str = "/profiles/objects/batch-put-profile-object";

/// The path Customer Profiles addresses one domain under, which the ingest hangs below
/// (`/domains/{DomainName}`).
const DOMAINS_SPACE: &str = "/domains";

/// The most objects ONE ingest call carries: `BatchPutProfileObjectRequest$Items` is
/// "a list of items to add to the domain", bounded to 1..10 by the destination service's own
/// model (`smithy_query(query="operation", operation="BatchPutProfileObject")`), so a run
/// delivering more records than that delivers them in batches of this size.
const MAX_OBJECTS_PER_INGEST: usize = 10;

/// The longest value Customer Profiles addresses a domain by (`name`, length 1..64).
const MAX_DOMAIN_NAME: usize = 64;

/// The status a refusal of an absent resource carries, and the error SHAPE it names
/// (`BatchPutProfileObject` models `ResourceNotFoundException` with `httpError` 404) — both
/// asked, so the router's own `404 UnknownService`, which is what an assembly with no
/// Customer Profiles mounted answers, is not read as an absent domain.
const NOT_FOUND_STATUS: u16 = 404;
const NOT_FOUND_SHAPE: &str = "ResourceNotFoundException";

/// The member of the ingest's answer listing the items the domain TOOK, and the one listing
/// the items it would not, each item correlated by the `Id` the request gave it
/// (`smithy_query(query="operation", operation="BatchPutProfileObject")`).
const SUCCESSFUL_MEMBER: &str = "Successful";
const FAILED_MEMBER: &str = "Failed";
const ITEM_ID_MEMBER: &str = "Id";

/// What one delivery to a Customer Profiles destination came to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ProfilesDelivery {
    /// How many records the domain took in.
    pub ingested: i64,
    /// How many records it would not take — the run's put failures.
    pub put_failures: i64,
    /// The bytes of the records it took: what this destination had written to it.
    pub bytes_written: i64,
}

impl ProfilesDelivery {
    /// This delivery and `other` together, for a run writing to more than one destination.
    #[must_use]
    pub fn and(self, other: Self) -> Self {
        Self {
            ingested: self.ingested.saturating_add(other.ingested),
            put_failures: self.put_failures.saturating_add(other.put_failures),
            bytes_written: self.bytes_written.saturating_add(other.bytes_written),
        }
    }
}

/// Why a delivery could not be MADE at all, as the sentence the run reports.
///
/// Each names the role of the endpoint it is about and no caller-supplied text, for the
/// reason the rest of this service's run sentences do: `ExecutionMessage` admits only
/// `^[\s\w/!@#+=.-]*$` (`smithy_query(query="shape", shape="ExecutionMessage")`), which a
/// domain or object type name need not satisfy.
pub const NO_PROFILES_DOMAIN: &str =
    "The Amazon Connect Customer Profiles domain the destination names does not exist.";
pub const NO_PROFILE_OBJECT_TYPE: &str =
    "The destination names no profile object type for the records this flow run transfers.";
pub const PROFILES_REFUSED_RECORDS: &str =
    "The Amazon Connect Customer Profiles destination did not accept the records this flow run transferred.";
pub const PROFILES_UNREACHABLE: &str =
    "Amazon Connect Customer Profiles is not reachable from this emulator so the flow run was not performed.";

/// Deliver `objects` — the records this run read, each rendered as the JSON object the
/// destination service takes an object in as — to the domain and object type `destination`
/// names, answering what the delivery came to.
///
/// `Err` is the sentence the run reports for a delivery that could not be made at all; a
/// record the domain would not take is counted in [`ProfilesDelivery::put_failures`] instead,
/// because the transfer itself still happened.
///
/// Call it with NO state guard held — it awaits.
///
/// The hop is made over the CALLBACK rather than inside a borrowed request context, because the
/// run that delivers these records is work of this service rather than of the call that started
/// it ([`super::flow_run::perform_run`]).
pub async fn deliver_profile_objects(
    callback: &EmbeddedEmulator,
    region: &str,
    destination: &CustomerProfilesDestinationProperties,
    objects: &[String],
) -> Result<ProfilesDelivery, &'static str> {
    // A destination that names no object type names nothing to read the records THROUGH:
    // "PutProfileObject needs an ObjectType", so there is no ingest to make rather than one
    // that fails per record.
    let object_type_name = destination
        .object_type_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .ok_or(NO_PROFILE_OBJECT_TYPE)?;
    if !names_a_domain(&destination.domain_name) {
        return Err(NO_PROFILES_DOMAIN);
    }
    let Some(region) = ::service_common::arn::region_label(region) else {
        return Err(PROFILES_UNREACHABLE);
    };

    let mut delivered = ProfilesDelivery::default();
    // In batches of the size the destination's own model admits, so one run's records reach
    // it through the calls that service serves rather than through one oversized request.
    for (batch, records) in objects.chunks(MAX_OBJECTS_PER_INGEST).enumerate() {
        delivered = delivered.and(
            ingest_batch(
                callback,
                region,
                &destination.domain_name,
                object_type_name,
                batch,
                records,
            )
            .await?,
        );
    }
    Ok(delivered)
}

/// One `BatchPutProfileObject` call: `records` ingested into `domain_name` under
/// `object_type_name`, answering what that call came to.
///
/// `batch` is this call's position among the run's batches, which is what makes the `Id` of
/// every item of the run unique — "a unique identifier for this item in the batch request.
/// Used to correlate items in the response" — so a failure is correlated to the record it is
/// about.
async fn ingest_batch(
    callback: &EmbeddedEmulator,
    region: &str,
    domain_name: &str,
    object_type_name: &str,
    batch: usize,
    records: &[String],
) -> Result<ProfilesDelivery, &'static str> {
    let identified: Vec<(String, &String)> = records
        .iter()
        .enumerate()
        .map(|(position, object)| (item_id(batch, position), object))
        .collect();
    let body = ::serde_json::json!({
        "ObjectTypeName": object_type_name,
        "Items": identified
            .iter()
            .map(|(id, object)| ::serde_json::json!({ "Id": id, "Object": object }))
            .collect::<Vec<::serde_json::Value>>(),
    });
    let answer = ingest_call(callback, region, domain_name, &body).await?;
    let ingested: ::std::collections::BTreeSet<&str> = item_ids(&answer, SUCCESSFUL_MEMBER);
    let failed = item_ids(&answer, FAILED_MEMBER);
    let bytes_written: i64 = identified
        .iter()
        .filter(|(id, _)| ingested.contains(id.as_str()))
        .map(|(_, object)| object.len() as i64)
        .sum();
    Ok(ProfilesDelivery {
        ingested: ingested.len() as i64,
        put_failures: failed.len() as i64,
        bytes_written,
    })
}

/// The `Id` the run gives the `position`-th record of its `batch`-th batch: within the
/// `^[a-zA-Z0-9_-]+$` grammar and the 1..64 characters `BatchPutProfileObjectRequestItem$Id`
/// admits, and unique across the whole run.
fn item_id(batch: usize, position: usize) -> String {
    format!("r-{batch}-{position}")
}

/// The `Id`s one member of the answer lists.
fn item_ids<'answer>(
    answer: &'answer ::serde_json::Value,
    member: &str,
) -> ::std::collections::BTreeSet<&'answer str> {
    answer
        .get(member)
        .and_then(::serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.get(ITEM_ID_MEMBER)?.as_str())
        .collect()
}

/// Make the ingest call and answer the document it was served, or the sentence the run
/// reports for a delivery that could not be made.
async fn ingest_call(
    callback: &EmbeddedEmulator,
    region: &str,
    domain_name: &str,
    body: &::serde_json::Value,
) -> Result<::serde_json::Value, &'static str> {
    let host = format!("{PROFILES_SIGNING_NAME}.{region}.amazonaws.com");
    let payload = ::serde_json::to_vec(body).map_err(|_| PROFILES_UNREACHABLE)?;
    let Ok(mut request) = ::http::Request::builder()
        .method("PUT")
        .uri(format!(
            "https://{host}{DOMAINS_SPACE}/{domain_name}{BATCH_INGEST_SPACE}"
        ))
        .header("host", &host)
        .header("content-type", "application/json")
        .body(payload)
    else {
        return Err(PROFILES_UNREACHABLE);
    };
    // The emulator verifies every request signature, so this call carries one too: the
    // credential the framework hands this service, signed through the tree's one in-process
    // signer, under the signing name Customer Profiles authenticates.
    if ::service_common::in_process_sigv4::sign_callback_request(
        &mut request,
        PROFILES_SIGNING_NAME,
        region,
        callback,
    )
    .await
    .is_err()
    {
        return Err(PROFILES_UNREACHABLE);
    }
    let (parts, payload) = request.into_parts();
    let request = ::http::Request::from_parts(parts, SdkBody::from(::bytes::Bytes::from(payload)));
    let Ok(request) = ::aws_smithy_runtime_api::http::Request::try_from(request) else {
        return Err(PROFILES_UNREACHABLE);
    };
    let connector = callback.http_connector();
    let Ok(answer) = HttpConnector::call(&connector, request).await else {
        return Err(PROFILES_UNREACHABLE);
    };
    let status = answer.status().as_u16();
    if status == 200 {
        return answer
            .body()
            .bytes()
            .and_then(|bytes| ::serde_json::from_slice(bytes).ok())
            .ok_or(PROFILES_REFUSED_RECORDS);
    }
    // An answer the TRANSPORT itself refused is no answer from Customer Profiles: in an
    // assembly where no service claims the call, nothing was established about the domain —
    // the asymmetry the tree's one reading of that refusal states
    // (`service_common::in_process_refusal`).
    if ::service_common::in_process_refusal::is_transport_refusal(
        answer.body().bytes().unwrap_or_default(),
    ) {
        return Err(PROFILES_UNREACHABLE);
    }
    if status == NOT_FOUND_STATUS && named_error_shape(&answer).as_deref() == Some(NOT_FOUND_SHAPE)
    {
        return Err(NO_PROFILES_DOMAIN);
    }
    // Everything else Customer Profiles itself answered is a destination that refused the
    // records.
    Err(PROFILES_REFUSED_RECORDS)
}

/// Whether `domain_name` is a value Customer Profiles addresses a domain BY: that service's
/// `name` grammar, `^[a-zA-Z0-9_-]+$` over 1..64 characters
/// (`smithy_query(query="operation", operation="BatchPutProfileObject")`).
///
/// A destination's own `domainName` is only `^\S+$`
/// (`smithy_query(query="shape", shape="CustomerProfilesDestinationProperties")`), so a flow
/// may name a value outside that grammar — which names no domain of the destination service,
/// and is also the one value of the request that lands in a URI path.
fn names_a_domain(domain_name: &str) -> bool {
    !domain_name.is_empty()
        && domain_name.len() <= MAX_DOMAIN_NAME
        && domain_name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

/// The error SHAPE a rendered failure names, read from the two places a JSON failure carries
/// it — the header a REST client resolves the shape from, and the body's own discriminator —
/// through the tree's one reading of them (`service_common::error_type_locator`).
fn named_error_shape(answer: &::aws_smithy_runtime_api::http::Response) -> Option<String> {
    let raw = match answer
        .headers()
        .get(::service_common::error_type_locator::ERROR_TYPE_HEADER)
    {
        Some(header) => header.to_string(),
        None => ::serde_json::from_slice::<::serde_json::Value>(answer.body().bytes()?)
            .ok()?
            .get(::service_common::error_type_locator::SHAPE_DISCRIMINATOR)?
            .as_str()?
            .to_string(),
    };
    let without_suffix = raw.split(':').next().unwrap_or(&raw);
    Some(::service_common::error_type_locator::shape_named(without_suffix).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the value a destination names its domain by reaches the destination service only
    /// when it is a value that service addresses a domain by — its own `name` grammar,
    /// `^[a-zA-Z0-9_-]+$` over 1..64 characters.
    ///
    /// The rows differ along the form the value arrives in: the plain names that grammar
    /// admits, values carrying a character outside it (a path separator, a dot, a space, an
    /// escape), the empty value, and the longest admitted name beside one past it.
    #[test]
    fn a_destination_names_a_domain_only_within_the_destinations_own_grammar() {
        let longest = "d".repeat(MAX_DOMAIN_NAME);
        let past = "d".repeat(MAX_DOMAIN_NAME + 1);
        let rows: [(&str, &str, bool); 10] = [
            ("a plain name", "tickets", true),
            ("one carrying digits, underscores and hyphens", "tickets_2026-a", true),
            ("the longest name the grammar admits", longest.as_str(), true),
            ("one past that length", past.as_str(), false),
            ("one carrying a path separator", "tickets/other", false),
            ("one carrying a dot", "tickets.store", false),
            ("one carrying a space", "two words", false),
            ("one carrying an escape", "tickets%2Fother", false),
            ("one carrying a colon", "tickets:store", false),
            ("no value at all", "", false),
        ];
        for (case, domain_name, expected) in rows {
            let actual = names_a_domain(domain_name);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {domain_name:?} to name a domain {expected}, got \
                 {actual}"
            );
        }
    }

    /// RULE: every record of one run carries an `Id` of its own, within the grammar and length
    /// `BatchPutProfileObjectRequestItem$Id` admits, so a per-record failure is correlated to
    /// the record it is about.
    #[test]
    fn every_record_of_one_run_is_identified_once() {
        let mut seen = ::std::collections::BTreeSet::new();
        for batch in 0..12usize {
            for position in 0..MAX_OBJECTS_PER_INGEST {
                let id = item_id(batch, position);
                assert!(
                    !id.is_empty() && id.len() <= MAX_DOMAIN_NAME,
                    "case batch {batch} position {position}: expected 1..64 characters, got \
                     {id:?}"
                );
                assert!(
                    id.bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-'),
                    "case batch {batch} position {position}: expected the item-id grammar, got \
                     {id:?}"
                );
                assert!(
                    seen.insert(id.clone()),
                    "case batch {batch} position {position}: expected {id:?} to be unique in \
                     the run"
                );
            }
        }
    }

    /// RULE: the items one member of the answer lists are read off that member's own `Id`s,
    /// which is what counts the records the domain took and the ones it would not.
    #[test]
    fn the_answer_is_counted_by_the_item_ids_it_carries() {
        let answer = ::serde_json::json!({
            "Successful": [
                { "Id": "r-0-0", "ProfileObjectUniqueKey": "k1" },
                { "Id": "r-0-2", "ProfileObjectUniqueKey": "k2" },
            ],
            "Failed": [
                { "Id": "r-0-1", "Code": 400, "Message": "no key" },
                { "ProfileObjectUniqueKey": "no id at all" },
            ],
        });
        let rows: [(&str, &str, Vec<&str>); 3] = [
            ("the items taken", SUCCESSFUL_MEMBER, vec!["r-0-0", "r-0-2"]),
            ("the items refused", FAILED_MEMBER, vec!["r-0-1"]),
            ("a member the answer does not carry", "Absent", Vec::new()),
        ];
        for (case, member, expected) in rows {
            let actual: Vec<&str> = item_ids(&answer, member).into_iter().collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
