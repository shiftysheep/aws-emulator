// SPDX-License-Identifier: CC0-1.0

//! The shell forms a container's PROBE program is written in — the program a task definition
//! carries to check what its launch put in the container's environment and report it.
//!
//! A `secrets` entry's value reaches the container as an environment variable
//! ([`super::super::container_secrets`]), and what a workload does with one is decided by the
//! container's own program: a probe reads the variable, checks it against what the launch was
//! supposed to put there, reports what it found on its standard output — which the `awslogs`
//! driver delivers to the group the definition names — and exits with a status that says which
//! check failed. So the forms such a program is written in are the forms this session has to
//! PERFORM: a program that reached a form this session declines produces no exit status at all
//! ([`ContainerOutcome::Abandoned`]), and the task it belongs to is then left running with no
//! verdict for anything waiting on it.
//!
//! This is the one place those forms are pinned together, because they are what one program
//! uses at once: the guards (`if`, `[`, `case` over a quoted pattern built from a variable),
//! the status each guard leaves (`exit <n>`), the reports (`echo`, `printf`, the length form
//! `${#NAME}`), the ARITHMETIC a probe checks a number it read with (`let`), the
//! fields it splits a line into with the shell alone (`set --`) and the shell options a script
//! sets up front (`set -e`).

#[cfg(test)]
mod tests {
    use ::std::collections::BTreeMap;
    use ::std::sync::Arc;
    use ::std::time::{Duration, Instant};

    use super::super::super::container_filesystem::ContainerFilesystem;
    use super::super::super::container_logs::{CollectedOutput, ContainerOutput};
    use super::super::super::container_runtime::ContainerSignals;
    use super::super::super::{ContainerOutcome, ContainerProgram, ContainerShell};

    /// How long one session of these cases is given: well above what running a short program
    /// takes, and never reached by a program that ends.
    const SESSION_LIFETIME: Duration = Duration::from_secs(120);

    /// The whole document the probe's `WHOLE` variable carries, as a secret holding a
    /// credentials document states it, and the value its `JUST_KEY` variable carries — the
    /// value of one key of that document.
    const WHOLE: &str = r#"{"USERNAME":"probe-user","PASSWORD":"pa55w0rd-with-length"}"#;
    const JUST_KEY: &str = "pa55w0rd-with-length";

    /// The NUMBERS the arithmetic rows read out of their environment: a capability mask holding
    /// the bit those rows test (`0x80000`) and one that does not, each written the way a kernel
    /// writes such a mask ([`super::super::container_procfs::process_status`]), and the LINE a
    /// probe splits into fields to reach one of them — a field name and its value, as a procfs
    /// file writes a row.
    const MASK: &str = "00000000a80c25fb";
    const PLAIN_MASK: &str = "00000000a80425fb";
    const LINE: &str = "CapEff: 00000000a80c25fb";

    /// One row: how the shell is invoked, the program text, the lines the session must deliver
    /// and the status the container's run must report.
    #[derive(Debug)]
    struct ProbeCase {
        case: &'static str,
        /// The words of the vector BEFORE the program text: the shell and the options it is
        /// given, as a task definition's `command` spells them.
        invocation: &'static [&'static str],
        program: String,
        lines: Vec<String>,
        status: i32,
    }

    /// How a probe's own shell is invoked in the rows that are not about the invocation: the
    /// spelling a task definition's `command` carries most often.
    const SHELL: &[&str] = &["sh", "-c"];

    /// RULE: every form a container's probe program is written in is PERFORMED by its session,
    /// so the program ends with a status of its own and the container reports it — whichever of
    /// its guards decided that status, and however the vector that carries it spells the shell's
    /// own options.
    ///
    /// The rows span what the rule generalises over: which guard form the program is written
    /// with (`if`/`then`/`fi`, an and-or list over `[`, a `case` whose pattern is literal text,
    /// one whose pattern is built from a variable, one whose pattern begins with a brace, the
    /// `let` command over a number it read), what
    /// it reports (a variable's value, its LENGTH, a composed line, a field it split a line
    /// into with the shell's own positional parameters), which status it ends with — the success
    /// of a program whose checks all held and the code of each check that did not — and HOW the
    /// shell is invoked over it: the program option on its own, bundled with the other short
    /// options of the same word, and written as separate words.
    #[tokio::test]
    async fn a_session_performs_every_form_a_probe_program_is_written_in() {
        let cases: Vec<ProbeCase> = vec![
            ProbeCase {
                case: "the whole probe: guards, a report of both values and their lengths",
                invocation: SHELL,
                program: "set -e\n\
                     if [ -z \"$JUST_KEY\" ]; then exit 4; fi\n\
                     case \"$WHOLE\" in {*) ;; *) exit 5;; esac\n\
                     if [ \"$JUST_KEY\" = \"$WHOLE\" ]; then exit 3; fi\n\
                     case \"$WHOLE\" in *\"\\\"PASSWORD\\\":\\\"$JUST_KEY\\\"\"*) ;; *) exit 8;; esac\n\
                     echo \"marker just_key_len=${#JUST_KEY} whole_len=${#WHOLE}\"\n\
                     exit 0\n"
                    .to_string(),
                lines: vec![format!(
                    "marker just_key_len={} whole_len={}",
                    JUST_KEY.chars().count(),
                    WHOLE.chars().count()
                )],
                status: 0,
            },
            ProbeCase {
                case: "a pattern beginning with a brace, written quoted",
                invocation: SHELL,
                program: "case \"$WHOLE\" in \"{\"*) echo object;; *) exit 5;; esac".to_string(),
                lines: vec!["object".to_string()],
                status: 0,
            },
            ProbeCase {
                case: "a pattern beginning with a brace, written in single quotes",
                invocation: SHELL,
                program: "case \"$WHOLE\" in '{'*) echo object;; *) exit 5;; esac".to_string(),
                lines: vec!["object".to_string()],
                status: 0,
            },
            ProbeCase {
                case: "a guard that leaves its own status when the selection did not happen",
                invocation: SHELL,
                program: "case \"$WHOLE\" in *\"\\\"PASSWORD\\\":\\\"$WHOLE\\\"\"*) ;; \
                          *) exit 8;; esac"
                    .to_string(),
                lines: Vec::new(),
                status: 8,
            },
            ProbeCase {
                case: "an and-or list over the test utility, reporting with printf",
                invocation: SHELL,
                program: "[ -n \"$JUST_KEY\" ] || exit 4\n\
                          [ \"$JUST_KEY\" != \"$WHOLE\" ] || exit 3\n\
                          printf 'just_key_len=%s whole_len=%s\\n' \"${#JUST_KEY}\" \
                          \"${#WHOLE}\"\n"
                    .to_string(),
                lines: vec![format!(
                    "just_key_len={} whole_len={}",
                    JUST_KEY.chars().count(),
                    WHOLE.chars().count()
                )],
                status: 0,
            },
            ProbeCase {
                case: "a guard whose variable is empty, which leaves the code of that check",
                invocation: SHELL,
                program: "if [ -z \"$ABSENT\" ]; then exit 4; fi\necho reached\n".to_string(),
                lines: Vec::new(),
                status: 4,
            },
            ProbeCase {
                case: "the containment check written as a pipeline into the text filter",
                invocation: SHELL,
                program: "printf '%s' \"$WHOLE\" | grep -q \"\\\"PASSWORD\\\":\\\"$JUST_KEY\\\"\" \
                          || exit 8\n\
                          echo selected\n"
                    .to_string(),
                lines: vec!["selected".to_string()],
                status: 0,
            },
            ProbeCase {
                case: "the length taken through the counting filter rather than the length form",
                invocation: SHELL,
                program: "printf '%s' \"$JUST_KEY\" | wc -c\n".to_string(),
                lines: vec![JUST_KEY.len().to_string()],
                status: 0,
            },
            // The INVOCATION rows: the same program, handed to the shell the ways a `command`
            // spells the shell's own options.
            ProbeCase {
                case: "the program option bundled with the option a script sets up front",
                invocation: &["sh", "-ec"],
                program: "echo \"selected=$JUST_KEY\"\nexit 0\n".to_string(),
                lines: vec![format!("selected={JUST_KEY}")],
                status: 0,
            },
            ProbeCase {
                case: "the program option bundled behind two other short options",
                invocation: &["sh", "-euc"],
                program: "echo \"selected=$JUST_KEY\"\n".to_string(),
                lines: vec![format!("selected={JUST_KEY}")],
                status: 0,
            },
            ProbeCase {
                case: "the same bundle on the shell named by its path",
                invocation: &["/bin/sh", "-ec"],
                program: "[ -n \"$JUST_KEY\" ] || exit 4\necho selected\n".to_string(),
                lines: vec!["selected".to_string()],
                status: 0,
            },
            ProbeCase {
                case: "those options written as separate words",
                invocation: &["sh", "-e", "-c"],
                program: "echo \"selected=$JUST_KEY\"\n".to_string(),
                lines: vec![format!("selected={JUST_KEY}")],
                status: 0,
            },
            ProbeCase {
                case: "a bundle whose program the guard inside it refuses",
                invocation: &["sh", "-ec"],
                program: "[ -n \"$ABSENT\" ] || exit 4\necho reached\n".to_string(),
                lines: Vec::new(),
                status: 4,
            },
            // The ARITHMETIC rows: a probe that reads a NUMBER out of its environment — a
            // bitmask, a count, a size — checks it with the shell's own arithmetic, as a
            // command of its own (`let`) rather than inside a word, and splits the line it read
            // into fields with the shell alone (`set --`).
            ProbeCase {
                case: "a bit test written as the let command, which holds",
                invocation: SHELL,
                program: "if let \"0x$MASK & 0x80000\"; then echo held; else exit 7; fi\n"
                    .to_string(),
                lines: vec!["held".to_string()],
                status: 0,
            },
            ProbeCase {
                case: "the same bit test over a mask that does not hold the bit",
                invocation: SHELL,
                program: "if let \"0x$PLAIN_MASK & 0x80000\"; then exit 6; else exit 7; fi\n"
                    .to_string(),
                lines: Vec::new(),
                status: 7,
            },
            ProbeCase {
                case: "the status that command leaves on its own",
                invocation: SHELL,
                program: "let \"0x$PLAIN_MASK & 0x80000\"\necho \"status=$?\"\n".to_string(),
                lines: vec!["status=1".to_string()],
                status: 0,
            },
            ProbeCase {
                case: "an expression that ASSIGNS, read back as a word",
                invocation: SHELL,
                program: "let \"bits = 0x$MASK & 0x80000\"\necho \"bits=$bits\"\n".to_string(),
                lines: vec!["bits=524288".to_string()],
                status: 0,
            },
            ProbeCase {
                case: "two expressions, whose status is the LAST one's",
                invocation: SHELL,
                program: "let \"bits = 0x$MASK & 0x80000\" \"held = bits != 0\"\n\
                          echo \"held=$held\"\n"
                    .to_string(),
                lines: vec!["held=1".to_string()],
                status: 0,
            },
            ProbeCase {
                case: "its own status for a last expression that comes to zero",
                invocation: SHELL,
                program: "let \"0x$PLAIN_MASK & 0x80000\" || exit 7\necho reached\n".to_string(),
                lines: Vec::new(),
                status: 7,
            },
            ProbeCase {
                case: "the field a line is split into with the shell's positional parameters",
                invocation: SHELL,
                program: "set -- $LINE\nif [ \"$#\" != \"2\" ]; then exit 5; fi\n\
                          echo \"field=$2\"\n"
                    .to_string(),
                lines: vec![format!("field={MASK}")],
                status: 0,
            },
            ProbeCase {
                case: "those fields carried into the arithmetic",
                invocation: SHELL,
                program: "set -- $LINE\nif let \"0x$2 & 0x80000\"; then echo held; else exit 7; fi\n"
                    .to_string(),
                lines: vec!["held".to_string()],
                status: 0,
            },
        ];
        for row in cases {
            let collected = Arc::new(CollectedOutput::default());
            let mut environment = BTreeMap::new();
            environment.insert("WHOLE".to_string(), WHOLE.to_string());
            environment.insert("JUST_KEY".to_string(), JUST_KEY.to_string());
            environment.insert("MASK".to_string(), MASK.to_string());
            environment.insert("PLAIN_MASK".to_string(), PLAIN_MASK.to_string());
            environment.insert("LINE".to_string(), LINE.to_string());
            let mut shell = ContainerShell::new(
                environment,
                Arc::new(ContainerOutput::collecting(Arc::clone(&collected))),
                Arc::new(ContainerSignals::new()),
                Instant::now() + SESSION_LIFETIME,
                ContainerFilesystem::new(Some("/app"), Vec::new()),
                None,
            );
            let mut argv: Vec<String> =
                row.invocation.iter().map(|word| (*word).to_string()).collect();
            argv.push(row.program.clone());
            let program = ContainerProgram::resolve(None, Some(&argv))
                .unwrap_or_else(|| panic!("case {:?}: the vector names a program", row.case));
            let outcome = shell.run(&program).await;
            assert_eq!(
                outcome,
                ContainerOutcome::Exited(row.status),
                "case {:?}: expected the run of {:?} to end with {}, got {outcome:?} ({:?}) for \
                 {:?}",
                row.case,
                row.invocation,
                row.status,
                shell.run_detail(),
                row.program
            );
            let delivered = collected.take();
            assert_eq!(
                delivered, row.lines,
                "case {:?}: expected the container to write {:?}, got {delivered:?}",
                row.case, row.lines
            );
        }
    }
}
