// SPDX-License-Identifier: CC0-1.0

//! The READ of the dataset's object DataBrew performs when a project is created over it.
//!
//! "Creates a new DataBrew project" (model: `CreateProject`) opens an interactive session over
//! the dataset the project names — a project IS the session a recipe is developed in, over the
//! rows of one dataset — so the object that dataset's `S3InputDefinition` addresses has to be
//! fetchable before the project can exist at all. DataBrew fetches it AS THE PROJECT'S ROLE
//! ("the Amazon Resource Name (ARN) of the IAM role to be assumed for this request", model:
//! `CreateProjectRequest$RoleArn`), so a key holding no object makes that fetch fail and the
//! create is refused with the sentence this module words — the role that was fetching, the
//! address it was fetching, and what the object store answered about it.
//!
//! Only what the object store ANSWERED grounds the refusal, which is the rule every
//! cross-service pre-condition in this tree follows: the store saying it holds nothing at that
//! address is such an answer ([`service_common::s3_object_read::ObjectRead::Absent`]); an
//! emulator with no object store to ask, an object that cannot be read through it and an answer
//! that could not be read are not, and they establish nothing.
//!
//! WHERE the read is addressed follows from the address: an `S3InputDefinition` carries a bucket
//! and a key and NO Region, so it is read at the endpoint that is "not an endpoint for any one
//! Region" ([`service_common::s3_object_read::read_object_wherever_it_lives`]), which serves a
//! bucket wherever it lives.

use ::service_common::s3_object_read::{read_object_wherever_it_lives, ObjectRead};

use crate::ops::types::{Input, S3Location};

/// The Amazon S3 call the session's fetch of the dataset's object is, which is therefore the
/// call a refusal of it names.
const PROJECT_SESSION_CALL: &str = "s3:GetObject";

/// What the object store answered about an address it holds nothing at, as the refusal states
/// it.
const NOT_FOUND_ANSWER: &str = "Not Found";

/// How many bytes of the object the read buffers.
///
/// Only whether the object is THERE decides this refusal — the rows are read when a session is
/// opened on the project, not when the project is made — so the read asks for the least an
/// object read can ask for rather than buffering a caller-sized body to answer a yes-or-no
/// question.
const EXISTENCE_PROBE_BYTES: usize = 1;

/// The Amazon S3 location the dataset's rows are read from, or `None` for a dataset that is not
/// defined over an object at all.
///
/// A dataset's `Input` is a union of the three places its rows come from (model: `Input`), and
/// only the `S3InputDefinition` addresses an object: one defined over a Glue Data Catalog table
/// or a JDBC database names no object to fetch. A definition carrying no `Key` addresses no
/// object either — the bucket alone is not an object address — so such a dataset has nothing
/// here to read.
#[must_use]
pub fn object_location(input: &Input) -> Option<&S3Location> {
    let location = input.s3_input_definition.as_ref()?;
    let key = location.key.as_deref().unwrap_or_default();
    (!location.bucket.trim().is_empty() && !key.trim().is_empty()).then_some(location)
}

/// Whether the fetch of the dataset's object a project's session makes is one the object store
/// ANSWERED it cannot serve — and the sentence stating it, as `CreateProject` words it.
///
/// `None` — create the project — for everything that is not the store saying it holds nothing at
/// that address, and for a dataset that is not defined over an object at all.
///
/// Call it with NO state guard held: it awaits.
pub async fn object_read_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    role_arn: &str,
    location: &S3Location,
) -> Option<String> {
    let key = location.key.clone().unwrap_or_default();
    let read = read_object_wherever_it_lives(
        ctx.callback(),
        &location.bucket,
        &key,
        None,
        EXISTENCE_PROBE_BYTES,
    )
    .await;
    match read {
        ObjectRead::Absent => Some(object_read_message(role_arn, &location.bucket, &key)),
        _ => None,
    }
}

/// The sentence `CreateProject` refuses with when the dataset's object cannot be fetched: the
/// role the fetch was made as, the call it made, the address it addressed and what the object
/// store answered about it.
#[must_use]
pub fn object_read_message(role_arn: &str, bucket: &str, key: &str) -> String {
    format!(
        "{role_arn} received an error when calling {PROJECT_SESSION_CALL} for location \
         s3://{bucket}/{key}. Error: {NOT_FOUND_ANSWER}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{DataCatalogInputDefinition, DatabaseInputDefinition};

    /// What a row states for a dataset that addresses NO object at all, in place of the bucket
    /// and the key an object-backed one states.
    const NO_ADDRESS: &str = "";

    /// One row of the table below: a dataset's `Input`, and the address a project's session
    /// fetches for it ([`NO_ADDRESS`] in both halves where it fetches nothing).
    struct Row {
        case: &'static str,
        input: Input,
        bucket: &'static str,
        key: &'static str,
    }

    /// RULE: only a dataset defined over an Amazon S3 OBJECT — a bucket and a key — has an
    /// object a project's session fetches; one defined over a catalog table, over a JDBC
    /// database, or over a bucket with no key names no object to fetch.
    ///
    /// The rows span what the rule generalises over: which member of the union the dataset's
    /// `Input` selects, and whether the S3 definition carries a key at all.
    #[test]
    fn only_an_object_address_is_fetched() {
        let rows: &[Row] = &[
            Row {
                case: "an object of a bucket",
                input: Input {
                    s3_input_definition: Some(S3Location {
                        bucket: "brew-drops".to_string(),
                        key: Some("drops/turbines.csv".to_string()),
                        bucket_owner: None,
                    }),
                    ..Input::default()
                },
                bucket: "brew-drops",
                key: "drops/turbines.csv",
            },
            Row {
                case: "a key nested under several prefixes",
                input: Input {
                    s3_input_definition: Some(S3Location {
                        bucket: "brew-drops".to_string(),
                        key: Some("a/b/c/d.json".to_string()),
                        bucket_owner: None,
                    }),
                    ..Input::default()
                },
                bucket: "brew-drops",
                key: "a/b/c/d.json",
            },
            Row {
                case: "a bucket with no key, which addresses no object",
                input: Input {
                    s3_input_definition: Some(S3Location {
                        bucket: "brew-drops".to_string(),
                        key: None,
                        bucket_owner: None,
                    }),
                    ..Input::default()
                },
                bucket: NO_ADDRESS,
                key: NO_ADDRESS,
            },
            Row {
                case: "a bucket with a blank key",
                input: Input {
                    s3_input_definition: Some(S3Location {
                        bucket: "brew-drops".to_string(),
                        key: Some("   ".to_string()),
                        bucket_owner: None,
                    }),
                    ..Input::default()
                },
                bucket: NO_ADDRESS,
                key: NO_ADDRESS,
            },
            Row {
                case: "a Glue Data Catalog table",
                input: Input {
                    data_catalog_input_definition: Some(DataCatalogInputDefinition {
                        catalog_id: None,
                        database_name: "wind".to_string(),
                        table_name: "turbines".to_string(),
                        temp_directory: None,
                    }),
                    ..Input::default()
                },
                bucket: NO_ADDRESS,
                key: NO_ADDRESS,
            },
            Row {
                case: "a JDBC database",
                input: Input {
                    database_input_definition: Some(DatabaseInputDefinition {
                        glue_connection_name: "wind".to_string(),
                        database_table_name: Some("turbines".to_string()),
                        temp_directory: None,
                        query_string: None,
                    }),
                    ..Input::default()
                },
                bucket: NO_ADDRESS,
                key: NO_ADDRESS,
            },
            Row {
                case: "an input selecting nothing",
                input: Input::default(),
                bucket: NO_ADDRESS,
                key: NO_ADDRESS,
            },
        ];
        for row in rows {
            let located = object_location(&row.input);
            let actual_bucket = located.map(|location| location.bucket.as_str());
            let actual_key = located.and_then(|location| location.key.as_deref());
            let expected_bucket = (row.bucket != NO_ADDRESS).then_some(row.bucket);
            let expected_key = (row.key != NO_ADDRESS).then_some(row.key);
            assert_eq!(
                actual_bucket, expected_bucket,
                "case {:?}: expected the bucket {expected_bucket:?}, got {actual_bucket:?}",
                row.case
            );
            assert_eq!(
                actual_key, expected_key,
                "case {:?}: expected the key {expected_key:?}, got {actual_key:?}",
                row.case
            );
        }
    }

    /// RULE: the refusal names the ROLE the fetch was made as, the call, the `s3://` address it
    /// addressed and what the object store answered — every variable part taken from the request
    /// and from the dataset's own definition.
    #[test]
    fn the_refusal_names_the_role_and_the_address() {
        // (the case, the role, the bucket, the key)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a role of this account over a nested key",
                "arn:aws:iam::000000000000:role/brew",
                "brew-drops",
                "drops/turbines.csv",
            ),
            (
                "another role over another bucket's key",
                "arn:aws:iam::000000000000:role/sim2real-dbp-role",
                "sim2real-dbp-bucket",
                "inbound/readings.json",
            ),
        ];
        for (case, role, bucket, key) in rows {
            let actual = object_read_message(role, bucket, key);
            let expected = format!(
                "{role} received an error when calling s3:GetObject for location \
                 s3://{bucket}/{key}. Error: Not Found"
            );
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
