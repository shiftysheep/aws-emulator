Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: 601cca9b323e177a9ebd9cb1e72f9e411e3b6174

# flow_dataset_load's header says `SendDataIntegrationEvent` is "this service's one loader of a dataset", while the sibling flow_target_write loads a dataset target from every settled run

_Filed: 2026-12-27T06:44:01Z_
_Operation: CreateDataIntegrationFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `601cca9b323e177a9ebd9cb1e72f9e411e3b6174`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/flow_dataset_load.rs` is the module that owns "what a LOAD of records into a data-lake dataset owes the flows that read that dataset", and its header states as a fact of this service that the event send is the only thing that ever loads a dataset. The sibling module `src/state/flow_target_write.rs` states the opposite about its own code and then does it: when a run of a flow whose target is a DATASET settles, `write_settled_run_target` calls the very same `begin_flow_runs_for_dataset_load`, and its doc says so explicitly — "the same rule, and the same site, as the load a send makes, because a load is a load whoever made it".

So a flow created by `CreateDataIntegrationFlow` with a DATASET target is a second loader of a dataset, and the module whose job is to say which loads exist denies it. The two sentences cannot both be true, and the one that is wrong is the one a maintainer of the dataset-load path reads first: it under-states the call sites of `begin_flow_runs_for_dataset_load` (and of `FlowSourceChange::DataWrittenIn`) by half, which is exactly the kind of census a later change to the chaining rule — two flows chained through one dataset — would be made against.

## Evidence

The claim, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state/flow_dataset_load.rs:16-20:
```
//! This service's one loader of a dataset is `SendDataIntegrationEvent`, whose accepted event
//! is loaded either into the dataset its own request names or into the dataset the service
//! keeps for its event type ([`super::ENTITY_EVENT_DATASETS`]) — which is why
//! [`ServiceState::event_loaded_dataset_arn`] answers for both and the runs follow from the
//! load the send reported rather than from the event type.
```

The contradiction in the same crate, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state/flow_target_write.rs:129-133:
```
    /// A DATASET target is LOADED here, which is a change at the data of that dataset and so
    /// begins one run of each flow of this instance reading it
    /// ([`Self::begin_flow_runs_for_dataset_load`]) — the same rule, and the same site, as the
    /// load a send makes, because a load is a load whoever made it. A flow chained onto the
    /// dataset a flow of its own instance writes therefore runs whenever that flow does.
```

…and the code under it, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state/flow_target_write.rs:164-172:
```
        if target.target_type == FLOW_ENDPOINT_TYPE_DATASET {
            if let Some(configuration) = target.dataset_target.as_ref() {
                self.begin_flow_runs_for_dataset_load(
                    instance_id,
                    &configuration.dataset_identifier,
                    at,
                );
            }
            return;
        }
```
reached from the clock's settlement pass (state.rs:2133-2135, `write_settled_run_target` called for each run `settle_due_flow_runs` settles), i.e. with no `SendDataIntegrationEvent` involved at all — the only send-driven call site is send_data_integration_event.rs:446 (`store.begin_flow_runs_for_dataset_load(&input.instance_id, &dataset_arn, now)`).

The flow whose settled run makes that second load is the one `CreateDataIntegrationFlow` stores (create_data_integration_flow.rs:293-322, which persists the target and then calls `store.start_due_flow_runs`).

Test coverage: tests/all/flow_target_write.rs and tests/all/flow_dataset_load_runs.rs exercise both loaders; neither asserts the "one loader" sentence, so correcting the header changes no response and no test.

## Steps to Reproduce

1. Read services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state/flow_dataset_load.rs:16 — "This service's one loader of a dataset is `SendDataIntegrationEvent`".
2. Read services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/state/flow_target_write.rs:129-133 and 164-172 — a settled run of a flow with a DATASET target calls `begin_flow_runs_for_dataset_load`, described there as "the same rule, and the same site, as the load a send makes, because a load is a load whoever made it".
3. Observe that the two statements disagree about how many loaders of a dataset this service has, and that the call site in flow_target_write.rs is reached from the clock's settlement pass (state.rs:2133-2135) rather than from any send.
