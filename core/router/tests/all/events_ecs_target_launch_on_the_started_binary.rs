// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the OWNING
//! crate pins in process over a wider table.
//!
//! What it held: the `iam:PassRole` launch differential of two Amazon ECS task targets of one
//! EventBridge rule, driven against the built binary on its own TLS port with every call signed
//! as an SDK signs one — both targets stored by `PutTargets`, each matching event launching the
//! task of the target whose role carries both `ecs:RunTask` and the hand-over grant and nothing
//! for the otherwise identical target whose role lacks it, the overrides each launch received,
//! and the `awslogs` stream per launched container.
//!
//! Where the rule is pinned: its own header named the owning crate's in-process driving of it
//! over a wider table of grant wordings —
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/\
//! ecs_target_pass_role_differential_logs.rs` and its siblings — which is where those wordings
//! belong; the ECS suites of this directory pin what a launched task and its `awslogs` delivery
//! come to on the assembled router.
//!
//! What is NOT retained, stated plainly: this suite's own axis — the differential taken on the
//! emulator a client actually starts, where the running process verifies each request's signature
//! at its own front door and makes the delivery's `ecs:RunTask`, `logs:CreateLogStream` and
//! `logs:PutLogEvents` against itself.
//!
//! Why this module is empty rather than absent: this crate's one integration-test target links
//! every service crate of the workspace and every suite of this directory, and the x86-64 release
//! refuses to link a binary whose code reaches further than the limit the merge gate measures —
//! a binary that does not link blocks every release, and the gate refuses every fix while it is
//! over. A second driving, on the heaviest harness in this directory, of a rule the owning crate
//! pins over a wider table is the coverage that costs that binary the most and buys the least,
//! which is what the husks this file's own header named gave up for the same budget. What is left
//! is this file, and only because the fixer tool set that wrote it can write a file but not remove
//! one; `automod` declares it as an empty module, which runs no test.
