// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of rules the OWNING
//! crate pins over far wider tables.
//!
//! What it held, in one run: a placed standalone Fargate task settles — `Task$lastStatus` reaches
//! `STOPPED`, `Container$exitCode` is "the exit code returned from the container" and the line
//! its program wrote is delivered to the `awslogs` group and stream its `logConfiguration` names
//! — carried over a container whose `secrets` take one Secrets Manager document both whole and
//! through a json-key selector, with a selector naming a key the document does not state stopping
//! the task before its container runs.
//!
//! Each of those is pinned in process, over its own table, by the Amazon ECS crate:
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/one_shot_task_settles_whatever_it_holds.rs`
//! and `stopped_task_carries_its_containers_exit_status.rs` (the settle and the exit code),
//! `awslogs_task_runs_while_its_program_waits.rs` (the delivered line),
//! `container_secret_json_key_probe.rs` (the same probe of one document whole and through a
//! json-key selector, read off its `awslogs` stream) and `container_secret_selector_differential.rs`
//! (the absent key that stops the task). What is DROPPED is the one driving of those rows on the
//! started binary's front door.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a driving of rows the owning crate already carries is what that budget
//! buys least with.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
