Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.personalizeevents#AmazonPersonalizeEvents
Issue-Commit: 2dd6570c6ffd3336d44851567eafa51251ec7870

# The crate README still says CreateEventTracker is a scaffolded 501 with no wire path, although it is implemented and registers the tracking id PutEvents resolves

_Filed: 2026-12-27T09:46:10Z_
_Operation: PutEvents | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2dd6570c6ffd3336d44851567eafa51251ec7870`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's README documents how the event trackers `PutEvents` / `PutActionInteractions` ingest through come into existence. Its "Seeding the event trackers and datasets this service ingests into" section correctly states that `CreateDataset` / `DeleteDataset` in the `personalize` control plane call this crate's registry seam over the shared engine, and then asserts that the tracker half of that path does not exist: "`CreateEventTracker` is still a scaffolded 501 there, so a tracker of its own has no wire path yet".

That is no longer true. `CreateEventTracker` is implemented, its own header says so, and it calls `register_event_tracker` on exactly this crate's store — the registry `PutEvents` reads in `event_trackers.get_mut(&input.tracking_id)` — before it keeps its own record. Cross-service router suites drive that create over the wire. The README therefore tells a reader of this crate that the only way to obtain a usable `trackingId` is in-process seeding (`state.lock().register_event_tracker(...)`), and points at an issue file as the reason, when the wire path it says is missing is the one the sibling suites already exercise. The same paragraph is internally odd for the same reason: it credits `DeleteEventTracker`-style withdrawal (`forget_event_tracker`) to the control plane while denying that anything there creates a tracker.

Nothing about the handlers' behaviour changes; the defect is that this crate's own account of how its primary target is created contradicts the code that creates it.

## Evidence

This crate's README, services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/README.md:134-139:

  "The Personalize control plane calls them over the SAME shared engine: `CreateDataset` registers the dataset ARN it mints (and the tracking id of an Action interactions dataset) and `DeleteDataset` forgets them, so a client talking to the running emulator creates its target over the wire. `CreateEventTracker` is still a scaffolded 501 there, so a tracker of its own has no wire path yet (filed as `issues/things-that-do-not-work/20261022T000000Z-personalize-control-plane-does-not-register-event-trackers-or-datasets-for-ingestion.md`)."

The operation it describes, services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_event_tracker.rs:3-7:

  "//! @op CreateEventTracker
   //! Implemented: creates an event tracker in a dataset group that already holds the Item
   //! interactions dataset its events are appended to, mints the tracking id its `PutEvents`
   //! ingestion is addressed by, and records that id in the registry Amazon Personalize
   //! Events resolves. This is the ONLY file to touch for this operation."

and the registration itself, create_event_tracker.rs:275-280:

  "if let Some(registry) = crate::state::ingestion_registry(&*self.engine) {
       if registry
           .lock()
           .register_event_tracker(&tracking_id, Some(input.dataset_group_arn.clone()))
           .is_none()"

That is the very map `PutEvents` resolves its target in — services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/src/ops/put_events.rs:215-217: "let tracker = event_trackers.get_mut(&input.tracking_id).ok_or_else(|| invalid_input(crate::state::invalid_tracking_id_message()))?" — and the seam this crate documents at src/state.rs:995-998 ("This is the ONLY way a tracker comes into existence: no modelled operation creates one, because a `trackingId` is minted by `CreateEventTracker` in the Personalize control plane.").

Test coverage proving the wire path exists: core/router/tests/all/cloudformation_personalize_estate.rs:76-80 — "Amazon Personalize EVENTS is mounted beside the control plane because the creates this suite drives write to it: `CreateDataset` and `CreateEventTracker` record the targets they mint in the ingestion registry that service reads" — plus core/router/tests/all/personalize_filter_activation_across_planes.rs:308 and personalize_filter_dataset_group_precondition.rs:290, which both call "CreateEventTracker" over the router. The 501 the README refers to survives in create_event_tracker.rs:177-181 only for a mount whose engine holds no state (`let Some(state) = crate::state::service_state(&*self.engine) else { ... not_implemented("CreateEventTracker") }`), not for a scaffolded operation.

## Steps to Reproduce

1. Read services/service-com-amazonaws-personalizeevents-amazonpersonalizeevents/README.md:134-139 and note the claim that `CreateEventTracker` is "still a scaffolded 501" so "a tracker of its own has no wire path yet".
2. Open services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/create_event_tracker.rs: the header (lines 3-7) says "Implemented: ... records that id in the registry Amazon Personalize Events resolves", there is no `//! SCAFFOLDED, NOT IMPLEMENTED:` marker, and lines 275-280 call `register_event_tracker(&tracking_id, Some(input.dataset_group_arn.clone()))` on this crate's store.
3. Grep the cross-service suites: `rg CreateEventTracker core/router/tests/all` lists personalize_filter_activation_across_planes.rs:308 and personalize_filter_dataset_group_precondition.rs:290 driving the create over the wire, and cloudformation_personalize_estate.rs:77 stating that `CreateEventTracker` records its tracking id in the ingestion registry.
4. Conclude that a reader following this crate's README still believes the only way to get a `trackingId` that `PutEvents` accepts is in-process `register_event_tracker` seeding, and is pointed at an issue file for a gap the quoted code and suites show is closed for the tracker create.
