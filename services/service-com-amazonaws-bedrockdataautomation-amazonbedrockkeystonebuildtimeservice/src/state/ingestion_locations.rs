// SPDX-License-Identifier: CC0-1.0

//! Whether the Amazon S3 locations an ingestion submission names are locations this
//! account's object store HOLDS.
//!
//! RULE. `InvokeDataAutomationLibraryIngestionJob` is handed Amazon S3 locations — the
//! prefix its results go under (`outputConfiguration.s3Uri`) and, where the submission
//! reads its entities from an object rather than from an inline payload, that object
//! (`inputConfiguration.s3Object.s3Uri`). A location the job does not USE is no
//! pre-condition of the submission at all. The modelled `S3Uri`
//! (`smithy_query(query="shape",shape="S3Uri")`) constrains only the FORM of such a value,
//! `^s3://[a-z0-9][\.\-a-z0-9]{1,61}[a-z0-9](/.*)?$`, so the constraint walk that runs
//! ahead of the handler can say a value is a well-formed `s3://` URI and nothing more.
//! Whether that URI addresses anything is a question the OBJECT STORE answers, and a
//! submission pointed at a location no object store holds is one the service refuses as
//! carrying an invalid input parameter
//! ([`super::library_ingestion::INVALID_INGESTION_INPUT_MESSAGE`]) rather than accepting
//! and minting a job for.
//!
//! WHICH question each of the two locations asks is decided by what the job DOES with it, the
//! rule single-homed in [`super::s3_location`]: the input object is a location the job READS,
//! so it has to name an object the store HOLDS — a key nothing holds is nothing to ingest —
//! while the output prefix is a location the job WRITES, so its BUCKET is what has to be
//! there, the object under it not being there yet.
//!
//! NEITHER question is asked here: both are the tree's one reading of them, reached through
//! this crate's single home for an S3 location — whether an object is there
//! ([`super::s3_location::object_is_absent`]) and whether the place a job writes into is
//! ([`super::s3_location::location_is_absent`]) — so this service's two submissions resolve a
//! location they both name exactly alike. Each is put over the in-process callback every
//! cross-service call of an emulated service is made over ([`::service_common::s3_client`]):
//! no socket is opened, no name is resolved and nothing outside this process is reachable
//! from it, and the caller's value reaches it only as a bucket name and a key.
//!
//! A refusal has to be GROUNDED in what the object store answered: only S3 itself reporting
//! that it holds nothing there refuses the submission. An emulator assembled with no
//! object store to ask, or any other answer, leaves the submission admitted — nothing is
//! then known about the location and it is not the caller's request that is at fault. This is
//! the same reading of a cross-service answer the rest of this emulator's bucket
//! pre-conditions follow, because it is the SAME reading: the one classification of what an
//! object store's answer establishes.

use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::{InputConfiguration, OutputConfiguration};

/// One Amazon S3 location a submission names, carrying the QUESTION the job's use of it asks
/// of the object store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmittedLocation<'a> {
    /// A location the job READS, which has to name an object the store holds.
    Read(&'a str),
    /// A location the job WRITES, whose bucket has to be one the store holds.
    Written(&'a str),
}

impl<'a> SubmittedLocation<'a> {
    /// The `s3://` value this location was submitted as.
    #[must_use]
    pub fn s3_uri(self) -> &'a str {
        match self {
            Self::Read(s3_uri) | Self::Written(s3_uri) => s3_uri,
        }
    }
}

/// The Amazon S3 locations one submission names, in the order they are asked about: the
/// output prefix every submission carries, then the input object when it reads one.
///
/// A submission whose source is an `inlinePayload` carries its entities in the request
/// itself and so names no input location — and that holds however the request spells it:
/// where BOTH members are filled the job ingests the inline payload
/// ([`super::ingested_payload::resolve`]), so the object beside it is a location the job
/// never reads and nothing is asked about it. `outputConfiguration` is modelled `@required`
/// with a `@required` `s3Uri`, so there is always one location to ask about.
#[must_use]
pub fn submitted_locations<'a>(
    input_configuration: &'a InputConfiguration,
    output_configuration: &'a OutputConfiguration,
) -> Vec<SubmittedLocation<'a>> {
    let mut locations = vec![SubmittedLocation::Written(
        output_configuration.s3_uri.as_str(),
    )];
    // The object is a location the job READS only when it is the payload's source: where the
    // request carries an inline payload beside it, that payload is what the job ingests.
    let read = input_configuration
        .s3_object
        .as_ref()
        .filter(|_| input_configuration.inline_payload.is_none());
    if let Some(object) = read {
        locations.push(SubmittedLocation::Read(object.s3_uri.as_str()));
    }
    locations
}

/// The first of `locations` the object store ANSWERED it does not hold — no object at a
/// location the job reads, no bucket for one it writes — or `None` when every one of them may
/// be used.
///
/// Asked location by location so the first grounded refusal is the one reported.
pub async fn unusable_location<'a>(
    callback: &EmbeddedEmulator,
    region: &str,
    locations: impl IntoIterator<Item = SubmittedLocation<'a>>,
) -> Option<&'a str> {
    for location in locations {
        let unheld = match location {
            // What the job READS has to be there as an OBJECT: the tree's one reading of it.
            SubmittedLocation::Read(s3_uri) => {
                super::s3_location::object_is_absent(callback, region, s3_uri).await
            }
            // What the job WRITES has to have its BUCKET there, the object under it not
            // being there yet: the same one reading, which this service's optimization
            // submission asks of its own output location.
            SubmittedLocation::Written(s3_uri) => {
                super::s3_location::location_is_absent(callback, region, s3_uri).await
            }
        };
        if unheld {
            return Some(location.s3_uri());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the locations a submission names are the output prefix and, only when the
    /// submission reads an object, that object — each carrying the question the job's use of
    /// it asks: an object for what it reads, a bucket for what it writes.
    #[test]
    fn a_submission_names_its_output_and_any_input_object() {
        let output = OutputConfiguration {
            s3_uri: "s3://output-bucket/out/".to_string(),
        };
        let inline_only = InputConfiguration::default();
        assert_eq!(
            submitted_locations(&inline_only, &output),
            vec![SubmittedLocation::Written("s3://output-bucket/out/")],
            "case \"a submission with no input object\": only the output location is named, as \
             a location the job writes"
        );
        let both_arms = InputConfiguration {
            s3_object: Some(crate::ops::types::S3Object {
                s3_uri: "s3://input-bucket/beside-the-payload.json".to_string(),
                version: None,
            }),
            inline_payload: Some(crate::ops::types::InlinePayload::deleteEntitiesInfo(
                crate::ops::types::DeleteEntitiesInfo {
                    entity_ids: vec!["vocab-1".to_string()],
                },
            )),
        };
        assert_eq!(
            submitted_locations(&both_arms, &output),
            vec![SubmittedLocation::Written("s3://output-bucket/out/")],
            "case \"a submission carrying both arms\": the job ingests the inline payload, so \
             the object beside it is no location it reads"
        );
        let from_object = InputConfiguration {
            s3_object: Some(crate::ops::types::S3Object {
                s3_uri: "s3://input-bucket/entities.json".to_string(),
                version: None,
            }),
            inline_payload: None,
        };
        assert_eq!(
            submitted_locations(&from_object, &output),
            vec![
                SubmittedLocation::Written("s3://output-bucket/out/"),
                SubmittedLocation::Read("s3://input-bucket/entities.json"),
            ],
            "case \"a submission reading an object\": both locations are named, the input one \
             as a location the job reads"
        );
    }
}
