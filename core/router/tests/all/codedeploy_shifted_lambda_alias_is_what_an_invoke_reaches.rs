// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! What it held — that an alias is a qualifier `Invoke` resolves per invocation, so once a
//! CodeDeploy deployment has shifted an alias, `GetAlias(...).FunctionVersion` and the
//! `X-Amz-Executed-Version` every form of an alias-qualified invocation reports name ONE
//! version, the AppSpec's `TargetVersion` — now lives in the CodeDeploy crate's own target,
//! beside the rest of that platform's suites, as
//! `services/service-com-amazonaws-codedeploy-codedeploy-20141006/tests/all/\
//! shifted_lambda_alias_is_what_an_invoke_reaches.rs`. It moved unchanged, rows and all: that
//! crate depends on AWS Lambda, so the suite still mounts the two services on ONE engine and
//! still drives each through its own front door.
//!
//! Why it moved: this one test target links every service crate of the workspace AND every
//! router suite, and the x86-64 release refuses to link a binary whose code reaches further
//! than the limit the merge gate measures — a binary that does not link blocks every release.
//! A suite the owning crate's own target can carry adds nothing to it. This file is kept as the
//! pointer to that home, so the next reader looking for the suite under this name finds it.
