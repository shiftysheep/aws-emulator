// SPDX-License-Identifier: CC0-1.0

//! What a CLIENT SERVICE asks this one about a DATA INTEGRATION it has been pointed at.
//!
//! # The rule this module implements
//!
//! A DataIntegration is ingested FROM by other services: a client is handed its ARN and
//! is expected to pull the content it describes. Whether such an ARN names anything is
//! this service's to answer — it is the service that holds the resource — so a client
//! resolves the identifier here rather than deciding for itself what an ARN of this
//! vendor means.
//!
//! The lookup is the same one every `Get`/`Update`/`Delete` of a data integration makes
//! ([`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::data_integration_id`]):
//! the `Id` this service minted and the `Arn` built from it both address the resource, and
//! nothing else does — an ARN of another account, Region, partition, vendor or resource
//! type is matched in full against the stored one and therefore names no resource here.
//!
//! It only READS: no record is written, nothing is associated, and a client asking twice
//! is told the same thing. A client that goes on to ASSOCIATE itself with a resource of
//! this service does that through the seams that exist for it
//! ([`super::client_application_associations`], [`super::client_event_associations`]).
//!
//! No hop and no socket: the client reaches this seam in process, with none of its own
//! store's guards held, and the read is made under this store's lock alone.
//!
//! [`ComAmazonawsAppintegrationsAmazonappintegrationserviceState::data_integration_id`]:
//!     super::ComAmazonawsAppintegrationsAmazonappintegrationserviceState::data_integration_id

use super::{data_integration_not_found, service_state};

/// What this service answers a client's lookup of a data integration with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DataIntegrationLookup {
    /// This service holds the data integration, under the id it minted for it.
    Held(String),
    /// This service STATED it holds no data integration the identifier names, carrying the
    /// sentence it words its own `ResourceNotFoundException` with for that identifier.
    NoSuchDataIntegration(String),
    /// This service stated nothing at all: its store could not be reached. Evidence of
    /// nothing, so nothing may be refused for it.
    Unanswered,
}

/// Resolve the data integration `identifier` names.
///
/// Call it with NO guard of the calling service's store held: it locks this store.
pub fn lookup_data_integration<Eng: Send + Sync + 'static>(
    engine: &Eng,
    identifier: &str,
) -> DataIntegrationLookup {
    let Some(state) = service_state(engine) else {
        return DataIntegrationLookup::Unanswered;
    };
    let held = state.lock().data_integration_id(identifier);
    match held {
        Some(id) => DataIntegrationLookup::Held(id),
        None => {
            DataIntegrationLookup::NoSuchDataIntegration(data_integration_not_found(identifier))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{data_integration_arn, DataIntegrationRecord, INTEGRATION_TYPE_IMPORT};
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use std::time::SystemTime;

    /// An engine holding one data integration in `region` under `id`, as a create would
    /// have left it.
    fn engine_with_data_integration(
        region: &str,
        id: &str,
        name: &str,
    ) -> (Arc<::engine::InMemoryEngine>, String) {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        let arn = data_integration_arn(region, id);
        let state =
            service_state(&*engine).expect("the shared engine carries this service's store");
        state.lock().data_integrations.insert(
            id.to_string(),
            DataIntegrationRecord {
                id: id.to_string(),
                arn: arn.clone(),
                name: name.to_string(),
                description: None,
                kms_key: format!("arn:aws:kms:{region}:000000000000:key/abcd1234"),
                integration_type: INTEGRATION_TYPE_IMPORT.to_string(),
                source_uri: None,
                schedule_configuration: None,
                file_configuration: None,
                object_configuration: None,
                tags: BTreeMap::new(),
                client_token: None,
                created_time: SystemTime::UNIX_EPOCH,
                last_modified_time: SystemTime::UNIX_EPOCH,
            },
        );
        (engine, arn)
    }

    /// RULE: both identifier forms this service hands out — the id it minted and the ARN
    /// built from it — resolve to the one stored record, and the lookup writes nothing.
    #[test]
    fn a_client_resolves_a_data_integration_by_either_identifier_form() {
        for (case, region, id) in [
            ("an integration of this Region", "us-east-1", "11111111-2222-3333-4444-555555555555"),
            ("an integration of another Region", "eu-west-2", "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"),
        ] {
            let (engine, arn) = engine_with_data_integration(region, id, "held");
            for identifier in [arn.as_str(), id] {
                let answer = lookup_data_integration(&*engine, identifier);
                assert_eq!(
                    answer,
                    DataIntegrationLookup::Held(id.to_string()),
                    "case {case:?} by {identifier:?}: expected the held integration, got \
                     {answer:?}"
                );
            }
            let state = service_state(&*engine).expect("the store");
            let held = state.lock().data_integrations.len();
            assert_eq!(
                held, 1,
                "case {case:?}: a lookup writes nothing, got {held} stored integrations"
            );
        }
    }

    /// RULE: an identifier this service holds no data integration under is reported as
    /// exactly that, in this service's own not-found wording — an ARN of another account,
    /// Region, partition, vendor or resource type included.
    #[test]
    fn an_identifier_naming_no_data_integration_is_reported_as_not_found() {
        let id = "11111111-2222-3333-4444-555555555555";
        let (engine, _arn) = engine_with_data_integration("us-east-1", id, "held");
        let cases = [
            (
                "a deleted integration's ARN",
                data_integration_arn("us-east-1", "99999999-8888-7777-6666-555555555555"),
            ),
            (
                "the held id in another account",
                format!("arn:aws:app-integrations:us-east-1:123456789012:data-integration/{id}"),
            ),
            (
                "the held id in another Region",
                data_integration_arn("eu-west-2", id),
            ),
            (
                "the held id in another partition",
                format!("arn:aws-us-gov:app-integrations:us-east-1:000000000000:data-integration/{id}"),
            ),
            (
                "the held id under another vendor",
                format!("arn:aws:wisdom:us-east-1:000000000000:data-integration/{id}"),
            ),
            (
                "the held id under another resource type",
                format!("arn:aws:app-integrations:us-east-1:000000000000:event-integration/{id}"),
            ),
            ("the integration's NAME", "held".to_string()),
            ("an id this account never minted", "00000000-0000-0000-0000-000000000000".to_string()),
            ("an empty identifier", String::new()),
        ];
        for (case, identifier) in cases {
            let answer = lookup_data_integration(&*engine, &identifier);
            assert_eq!(
                answer,
                DataIntegrationLookup::NoSuchDataIntegration(data_integration_not_found(
                    &identifier
                )),
                "case {case:?}: expected this service's not-found sentence, got {answer:?}"
            );
        }
    }
}
