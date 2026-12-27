// SPDX-License-Identifier: CC0-1.0

//! The UTILITIES the shared shell session performs ITSELF: the expression evaluator, the
//! options a program sets, the file utilities over the session's own tree, the text filters,
//! the directory it is in, `sleep`, `tee`, `printf`, `seq`, `test`, a nested `sh` program and
//! the `.` that reads one — moved out of the session's own file so each file stays inside this
//! project's own length limit; the commands themselves are unchanged.
//!
//! Each one's whole effect is inside the session and the tree it works over, which is what
//! makes it a command this process can perform at all ([`super::BUILT_IN_COMMANDS`],
//! [`super::VOLUME_COMMANDS`]), and [`ShellSession::run_built_in`] is what dispatches a
//! command name to the one that answers it.

use super::*;

impl ShellSession {
    /// Perform `expr`: write the VALUE of the expression its arguments make.
    ///
    /// The words are the expression — the shell has already expanded and split them — and what
    /// they come to is computed by the one evaluator this workspace has for such an expression
    /// ([`super::posix_shell_arithmetic`]), whose operators and integer semantics are this
    /// utility's own. The value is written on one line, and the status is the utility's: "0 if
    /// the expression is neither null nor 0", 1 when it is, and the status it answers an
    /// expression it cannot evaluate with ("2 — invalid expression") — a word that is neither an
    /// integer nor one of [`crate::posix_shell_numbers::EXPRESSION_OPERATORS`], an expression
    /// past the bounds a program's
    /// text is read under, one the grammar does not read, and one with no value at all, a
    /// division by zero among them.
    ///
    /// The words are a program's own text, so the text they make is held to the SAME bounds a
    /// line of that program is read under ([`within_parse_bounds`]) before anything parses it:
    /// reading an expression costs the grammar a level of recursion per group it nests, and that
    /// recursion is what those bounds keep in range.
    pub(super) fn run_expression(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let Some(value) = expression_value(arguments, &self.config.bounds) else {
            return self.config.statuses.syntax_error;
        };
        if !self.write_stdout(&format!("{value}\n"), redirections) {
            return self.config.statuses.failure;
        }
        if value == 0 {
            return self.config.statuses.failure;
        }
        self.config.statuses.success
    }

    /// Perform `set`: turn the shell OPTIONS its words name on (`-`) or off (`+`), for the
    /// options whose effect this session performs ([`ShellOption`]), and set the POSITIONAL
    /// PARAMETERS to the operands after them.
    ///
    /// `set` with no word at all writes "the names and values of all shell variables", which
    /// is what the utility does when it is given none. `set [--] [argument…]` sets the
    /// parameters: "the positional parameters shall be set to the arguments" (POSIX, `set`), so
    /// `$1` onwards, `$#` and `$@` then read the row the program just gave itself, while the
    /// name the program was invoked under (`$0`) is not a parameter and does not change. `--`
    /// ends the options whatever follows it, and the form carrying it and nothing else "shall
    /// unset the positional parameters" — which is how a script written as "start from no
    /// values" clears them. An option word with no letter at all, and one naming an option
    /// whose effect this session does not perform, fail closed as a command that could not be
    /// run, with no option changed and no parameter set: the words are read first and applied
    /// only once every one of them is an option this session performs, so a program is never
    /// left half-way between two sets of options.
    pub(super) fn run_set(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        if arguments.is_empty() {
            let written: String = self
                .variables
                .iter()
                .map(|(name, value)| format!("{name}={value}\n"))
                .collect();
            return if self.write_stdout(&written, redirections) {
                self.config.statuses.success
            } else {
                self.config.statuses.failure
            };
        }
        let mut changes: Vec<(ShellOption, bool)> = Vec::new();
        // The operands, for an invocation that carries any: `--` ends the options, and so does
        // the first word that is no option at all ("set a b c" sets three parameters).
        let mut operands: Option<Vec<String>> = None;
        let mut words = arguments.iter();
        while let Some(word) = words.next() {
            if word == OPTIONS_END {
                operands = Some(words.cloned().collect());
                break;
            }
            // `-` turns the options its letters name on and `+` turns them off, which is the
            // way round the utility is specified.
            let (on, letters) = match (word.strip_prefix('-'), word.strip_prefix('+')) {
                (Some(letters), _) => (true, letters),
                (_, Some(letters)) => (false, letters),
                _ => {
                    operands = Some(
                        ::std::iter::once(word.clone())
                            .chain(words.cloned())
                            .collect(),
                    );
                    break;
                }
            };
            if letters.is_empty() {
                return self.config.statuses.could_not_run;
            }
            for letter in letters.chars() {
                // `o` names the option by its long NAME, which is the word after this one —
                // wherever in the group the letter stands, so `-uo pipefail` sets both the
                // option its letter names and the one its name does. It is the only spelling
                // some options have.
                if letter == LONG_OPTION_LETTER {
                    let Some(option) = words.next().and_then(|named| option_named(named)) else {
                        return self.config.statuses.could_not_run;
                    };
                    changes.push((option, on));
                    continue;
                }
                let Some(option) = option_lettered(letter) else {
                    return self.config.statuses.could_not_run;
                };
                changes.push((option, on));
            }
        }
        // What the parameters would come to is weighed BEFORE anything changes, against the
        // same ceilings a variable this session holds is weighed against ([`Bounds`]): a row
        // past them is a command this session did not perform rather than a program left
        // holding part of what it asked for.
        if let Some(operands) = operands.as_ref() {
            let bytes: usize = operands.iter().map(String::len).sum();
            if operands.len() > self.config.bounds.session_variables
                || bytes > self.config.bounds.session_bytes
            {
                return self.config.statuses.could_not_run;
            }
        }
        for (option, on) in changes {
            match option {
                ShellOption::ErrExit => self.options.errexit = on,
                ShellOption::NoUnset => self.options.nounset = on,
                ShellOption::PipeFail => self.options.pipefail = on,
            }
        }
        if let Some(operands) = operands {
            self.set_positional_parameters(operands);
        }
        self.config.statuses.success
    }

    /// Perform `shift`: drop the first `n` POSITIONAL PARAMETERS, so `$1` becomes what `$(n+1)`
    /// was — "the positional parameters shall be shifted" (POSIX, `shift`), with `n` being 1
    /// where the invocation names none.
    ///
    /// "If n is greater than $#, … the exit status shall be non-zero", and so is an operand
    /// that is no count at all; neither shifts anything, which is what leaves a loop written as
    /// "while there is a parameter left" reading the parameters it still has.
    pub(super) fn run_shift(&mut self, arguments: &[String]) -> i32 {
        if arguments.len() > 1 {
            return self.config.statuses.could_not_run;
        }
        let count = match arguments.first() {
            Some(operand) => match operand.parse::<usize>() {
                Ok(count) => count,
                Err(_) => return self.config.statuses.failure,
            },
            None => 1,
        };
        // The name the program was invoked under is not a parameter, so the parameters are
        // what follows it ([`ShellSession::with_arguments`]).
        let held = self.positional.len().saturating_sub(1);
        if count > held {
            return self.config.statuses.failure;
        }
        let kept: Vec<String> = self
            .positional
            .iter()
            .skip(1)
            .skip(count)
            .cloned()
            .collect();
        self.set_positional_parameters(kept);
        self.config.statuses.success
    }

    /// Perform `local`: declare each `name[=value]` operand a variable the FUNCTION being
    /// performed owns, so the value the session held for it is back in place once that
    /// invocation answers ([`LOCAL_COMMAND`]).
    ///
    /// The assignment itself is the ordinary one — the same writer every other assignment of a
    /// session goes through, so what it costs is charged and bounded exactly as any other value
    /// is — and a name given WITHOUT a value starts the invocation holding none, which is what
    /// makes `local n` followed by `n=$((n+1))` count from nothing rather than from whatever the
    /// program around it left. What the invocation puts back is recorded here and applied by
    /// [`ShellSession::run_function`]: the FIRST declaration of a name in one invocation is the
    /// one that records it, so declaring the same name twice still gives back the value the
    /// invocation found.
    ///
    /// Outside a function there is no invocation to give anything back to, so the declaration
    /// assigns and nothing more — which is what the enclosing program would have seen anyway.
    pub(super) fn run_local(&mut self, arguments: &[String]) -> i32 {
        for argument in arguments {
            let (name, value) = match argument.split_once('=') {
                Some((name, value)) => (name, Some(value.to_string())),
                None => (argument.as_str(), None),
            };
            // A word that names no variable at all declares nothing, which is a usage failure of
            // the built-in rather than a command the session could not run.
            if name.is_empty() {
                return self.config.statuses.failure;
            }
            let held = self.variables.get(name).cloned();
            if let Some(frame) = self.local_frames.last_mut() {
                if !frame.iter().any(|(declared, _)| declared == name) {
                    frame.push((name.to_string(), held));
                }
            }
            match value {
                Some(value) => {
                    if !self.set_variable(name.to_string(), value) {
                        return self.config.statuses.could_not_run;
                    }
                }
                None => self.unset_variable(name),
            }
        }
        self.config.statuses.success
    }

    /// `trap`: state WHAT this program does when a condition arises, and write the actions it
    /// has set.
    ///
    /// "trap [action condition…]" — "the shell shall … execute the specified action" on each
    /// condition the operands name. What this session can really reach is the program's own END
    /// ([`ShellSession::run_exit_trap`], the `EXIT` condition, which POSIX also spells `0`); the
    /// other conditions are SIGNALS, and nothing in this process sends one to a program it
    /// performs, so an action set on one is RECORDED — a program that reads its own traps back
    /// is answered with it — and never run. Nothing is invented for a signal nobody sent.
    ///
    /// Three forms, as the utility defines them:
    ///
    /// * `trap` and `trap -p [condition…]` write the actions set, each in the form a shell
    ///   writes one in (`trap -- 'action' CONDITION`), which is a form the shell reads back;
    /// * `trap action condition…` sets that action on each condition, and `trap - condition…`
    ///   puts each back to its default, which is to do nothing here;
    /// * `trap -l` writes the signal names this shell knows.
    ///
    /// A word that names no condition at all is the utility's own usage failure, reported the
    /// way a shell reports one (`trap: NAME: bad trap`), and nothing is set for that invocation.
    pub(super) fn run_trap(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let first = arguments.first().map(String::as_str);
        if first.is_none() || first == Some(TRAP_REPORT_OPTION) {
            return self.wrote_traps(&arguments[usize::from(first.is_some())..], redirections);
        }
        if first == Some(TRAP_LIST_OPTION) {
            let named: String = SIGNAL_CONDITIONS
                .iter()
                .map(|signal| format!("{signal}\n"))
                .collect();
            let wrote = self.write_stdout(&named, redirections);
            return self.answered_write(wrote);
        }
        let action = arguments.first().cloned().unwrap_or_default();
        let conditions = &arguments[1..];
        if conditions.is_empty() {
            let _ = self.write_stderr(
                &format!("{SHELL_NAME}: {TRAP_COMMAND}: usage: {TRAP_COMMAND} [-lp] [[action] condition ...]\n"),
                redirections,
            );
            return self.config.statuses.failure;
        }
        // Every condition is read BEFORE anything is set, so an invocation naming one this shell
        // does not know sets none of them — which is what a shell that refuses the usage does.
        let mut named: Vec<String> = Vec::with_capacity(conditions.len());
        for condition in conditions {
            let Some(condition) = trap_condition(condition) else {
                let _ = self.write_stderr(
                    &format!("{SHELL_NAME}: {TRAP_COMMAND}: {condition}: bad trap\n"),
                    redirections,
                );
                return self.config.statuses.failure;
            };
            named.push(condition);
        }
        for condition in named {
            // "If action is `-`, the shell shall reset each condition to its default value":
            // the program does nothing on it from now on.
            if action == TRAP_DEFAULT_ACTION {
                self.traps.remove(&condition);
                continue;
            }
            self.traps.insert(condition, action.clone());
        }
        self.config.statuses.success
    }

    /// Write the actions this program has set, for the conditions `named` — or for every one of
    /// them where the invocation named none ([`ShellSession::run_trap`]).
    fn wrote_traps(&mut self, named: &[String], redirections: &Redirections) -> i32 {
        let asked: Vec<String> = named.iter().filter_map(|word| trap_condition(word)).collect();
        let written: String = self
            .traps
            .iter()
            .filter(|(condition, _action)| {
                named.is_empty() || asked.iter().any(|asked| asked == *condition)
            })
            .map(|(condition, action)| format!("{TRAP_COMMAND} -- '{action}' {condition}\n"))
            .collect();
        if written.is_empty() {
            return self.config.statuses.success;
        }
        let wrote = self.write_stdout(&written, redirections);
        self.answered_write(wrote)
    }

    /// The status a built-in that WROTE something answers: its own success, and the failure of
    /// one whose write did not happen.
    fn answered_write(&self, wrote: bool) -> i32 {
        if wrote {
            self.config.statuses.success
        } else {
            self.config.statuses.failure
        }
    }

    /// Hold `operands` as this session's positional parameters, keeping the name the program
    /// was invoked under (`$0`), which is not one of them.    ///
    /// The one place those parameters are replaced, so `set` and `shift` leave a program
    /// reading one row of values rather than two notions of it.
    fn set_positional_parameters(&mut self, operands: Vec<String>) {
        let invoked_as = self.positional.first().cloned().unwrap_or_default();
        self.positional = ::std::iter::once(invoked_as).chain(operands).collect();
    }

    /// Perform one of the commands a session working over a TREE provides
    /// ([`VOLUME_COMMANDS`]) — a machine's ([`Self::in_volume`]) or its own working one
    /// ([`Self::with_file_utilities`]) — over that tree and nothing else.
    ///
    /// `printf` writes its format with its arguments substituted. `mkdir` makes a
    /// directory (`-p` makes the ones above it too), `touch` makes an empty file where the
    /// tree holds none, and `rm` removes a file (`-f` passes over one that is not there).
    /// `sync` flushes the tree, which has nothing pending in it.
    /// `ls` writes the names the tree holds at the paths it was given ([`Self::run_list`]).
    /// `tee` writes what it READS into each file it names and passes it on
    /// ([`Self::run_tee`]).
    /// `test`, and its `[` spelling, answers a question about the tree or about two values.
    /// `basename` and `dirname` write one COMPONENT of a path
    /// ([`Self::run_pathname_command`]).
    /// `sh -c` performs a program in THIS session, which is how a machine's init system
    /// runs one line of a script, `sh FILE` performs the script the tree holds at that path
    /// in the same way, `.` performs the commands of a file the tree holds in it
    /// ([`Self::run_dot`]), and `sleep` states the TIME the program took
    /// ([`Self::slept`]).
    pub(super) fn run_volume_command(
        &mut self,
        name: &str,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        match name {
            // The utilities that work over the session's FILES are the shared reading of them
            // ([`super::posix_shell_files`]), performed over this session's own tree.
            name if posix_shell_files::FILE_COMMANDS.contains(&name) => {
                self.run_files_command(name, arguments, redirections)
            }
            "printf" => self.run_printf(arguments, redirections),
            TEE_COMMAND => self.run_tee(arguments, redirections),
            "test" | "[" => self.run_test(name, arguments),
            name if crate::posix_shell_pathnames::PATHNAME_COMMANDS.contains(&name) => {
                self.run_pathname_command(name, arguments, redirections)
            }
            "sh" | "bash" => self.run_nested_program(arguments, redirections),
            "." | "source" => self.run_dot(arguments, redirections),
            "sleep" => self.run_sleep(arguments, redirections),
            _ => self.config.statuses.could_not_run,
        }
    }

    /// Perform one of the utilities that write a COMPONENT of a path
    /// ([`crate::posix_shell_pathnames::PATHNAME_COMMANDS`]): the line it writes is the shared
    /// reading of that utility, and what the session adds is where that line goes.
    ///
    /// An invocation naming no path at all is the utility's own usage failure, which is the
    /// status it answers with and no line written; nothing of the tree is read for either
    /// utility, because both answer out of the operand's own text.
    pub(super) fn run_pathname_command(
        &mut self,
        name: &str,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        let Some(written) = crate::posix_shell_pathnames::written(name, arguments) else {
            return self.config.statuses.failure;
        };
        if self.write_stdout(&format!("{written}\n"), redirections) {
            self.config.statuses.success
        } else {
            self.config.statuses.failure
        }
    }

    /// Perform `cd`: change the directory the paths a program names without one are resolved
    /// against ([`Self::at`]).
    ///
    /// The operand is resolved against the directory the session is in now, so a relative
    /// operand walks from there, and the change happens only for a directory the tree HOLDS:
    /// a path it holds a file at is not a directory and a path it holds nothing at is not
    /// there, each reported in the wording the utility reports it in and leaving the session
    /// where it was. An invocation with no operand changes to the directory `HOME` names, and
    /// changes nothing at all for a session whose environment publishes none — "the default
    /// behavior is implementation-defined and no further action shall be taken"; `cd -`
    /// changes back to the directory before this one and writes it, as a shell does.
    ///
    /// A session whose tree is its own performs none of this, UNLESS its caller rooted that
    /// tree at a directory ([`ShellSession::rooted_at`]): the program is then in a directory of
    /// that tree and this changes which one.
    pub(super) fn run_change_directory(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        if self.volume.is_none() && self.tree_root.is_none() {
            return self.config.statuses.could_not_run;
        }
        let operand = change_directory_operand(arguments);
        let previous = operand == Some(PREVIOUS_DIRECTORY_OPERAND);
        let named = match operand {
            Some(PREVIOUS_DIRECTORY_OPERAND) => match self
                .variable(PREVIOUS_DIRECTORY_VARIABLE)
                .map(str::to_string)
            {
                Some(held) => held,
                None => {
                    let _ = self.write_stderr(&change_directory_no_previous(), redirections);
                    return self.config.statuses.failure;
                }
            },
            Some(named) => named.to_string(),
            None => match self
                .variable(HOME_VARIABLE)
                .filter(|held| !held.is_empty())
                .map(str::to_string)
            {
                Some(home) => home,
                None => return self.config.statuses.success,
            },
        };
        let target = self.at(&named);
        if self.tree_holds_file(&named) {
            let _ = self.write_stderr(&change_directory_not_a_directory(&named), redirections);
            return self.config.statuses.failure;
        }
        if !self.tree_holds_directory(&named) {
            let _ = self.write_stderr(&change_directory_not_found(&named), redirections);
            return self.config.statuses.failure;
        }
        // Where the session now IS, which is an absolute path whichever tree it works over:
        // the key [`ShellSession::at`] answers for an own tree is relative to that tree's root,
        // so the directory itself is that root and the key together.
        let target = self.directory_of(&target);
        let left = ::std::mem::replace(&mut self.working_directory, target.clone());
        let _ = self.set_variable(PREVIOUS_DIRECTORY_VARIABLE.to_string(), left);
        let _ = self.set_variable(WORKING_DIRECTORY_VARIABLE.to_string(), target.clone());
        if previous && !self.write_stdout(&format!("{target}\n"), redirections) {
            return self.config.statuses.failure;
        }
        self.config.statuses.success
    }

    /// Perform `pwd`: write the directory this session is in — "write the absolute pathname of
    /// the current working directory".
    pub(super) fn run_print_directory(&mut self, redirections: &Redirections) -> i32 {
        if self.volume.is_none() && self.tree_root.is_none() {
            return self.config.statuses.could_not_run;
        }
        let written = format!("{}\n", self.working_directory);
        if self.write_stdout(&written, redirections) {
            self.config.statuses.success
        } else {
            self.config.statuses.failure
        }
    }

    /// Perform one of the FILE utilities ([`posix_shell_files::FILE_COMMANDS`]) over this
    /// session's tree, and write what it produced through this session's own streams.
    ///
    /// WHAT each utility does and SAYS is the shared reading of it; what the session adds is
    /// where its files are ([`SessionFiles`]) and where its two streams go. `cat` with no
    /// operand reads STANDARD INPUT, which only the session can resolve — the file one was
    /// redirected from, or what the stage before it in a pipeline wrote.
    pub(super) fn run_files_command(
        &mut self,
        name: &str,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        let reads_input = name == "cat" && !posix_shell_files::names_an_operand(arguments);
        let input = if reads_input {
            match self.read_standard_input(name, redirections) {
                Ok(input) => Some(input),
                Err(status) => return status,
            }
        } else {
            None
        };
        let performed = {
            let mut files = SessionFiles { session: self };
            posix_shell_files::perform_file_command(
                name,
                arguments,
                &mut files,
                input.as_deref(),
            )
        };
        let Some(outcome) = performed else {
            return self.config.statuses.could_not_run;
        };
        if !outcome.errors.is_empty() {
            let _ = self.write_stderr(&outcome.errors, redirections);
        }
        if !outcome.output.is_empty() && !self.write_stdout(&outcome.output, redirections) {
            return self.config.statuses.failure;
        }
        if outcome.succeeded {
            self.config.statuses.success
        } else {
            self.config.statuses.failure
        }
    }

    /// Perform one of the TEXT FILTERS ([`TEXT_FILTER_COMMANDS`]) over its one input: the file
    /// it names, or standard input.
    ///
    /// What it writes is what [`super::posix_shell_text_filters`] computed over those bytes —
    /// a digest, a count, a selection — and nothing of the invocation is interpreted here. An
    /// option or operand form that module does not perform is a command this session could not
    /// run, a file the tree holds none of is reported the way the file utilities report one,
    /// and a filter with no input at all could not run either: there is no terminal behind
    /// standard input here.
    pub(super) fn run_text_filter(
        &mut self,
        name: &str,
        arguments: &[String],
        redirections: &Redirections,
    ) -> i32 {
        let Some(filter) = Filter::read(name, arguments) else {
            return self.config.statuses.could_not_run;
        };
        // The file operand is read as the BYTES it holds, which is what a file of a machine's
        // storage holds: the utilities whose answer follows from those bytes compute over them
        // ([`super::posix_shell_text_filters::Filter::perform_over`]), so a file an object
        // transfer left digests to the object's own digest. Standard input is read the same
        // way, since the FILE a redirection names is the same file a named operand is; a
        // here-document and the stage before this command in a pipeline carry this session's
        // own text, so their bytes are that text's.
        let (label, input) = match filter.file() {
            Some(path) => match self.read_path_bytes_up_to(path, filter.input_byte_extent()) {
                Some(held) => (path.to_string(), held),
                None => {
                    let _ = self.write_stderr(
                        &format!("{name}: {path}: No such file or directory\n"),
                        redirections,
                    );
                    return self.config.statuses.failure;
                }
            },
            None => match self.read_standard_input_bytes(name, redirections) {
                Ok(input) => (STANDARD_INPUT_LABEL.to_string(), input),
                Err(status) => return status,
            },
        };
        let written = match filter.perform_over(&label, &input) {
            Ok(performed) => performed,
            // An input the utility cannot compute over: what it writes about it goes to
            // standard error, and nothing is written to standard output.
            Err(refusal) => {
                let _ = self.write_stderr(&format!("{refusal}\n"), redirections);
                return self.config.statuses.failure;
            }
        };
        if !self.write_stdout(&written.written, redirections) {
            return self.config.statuses.failure;
        }
        // The status of a utility that reports a SELECTION is that selection
        // ([`super::posix_shell_text_filters::Selection`]), which is what an `if` around such
        // a command branches on; every other one answers success for an input it computed
        // over.
        if written.selected == Some(false) {
            return self.config.statuses.failure;
        }
        self.config.statuses.success
    }

    /// `awk`: run the PROGRAM the invocation carries over its one input — the file it named, or
    /// standard input.
    ///
    /// The program's text and the input are read out of this session (its tree, the stage before
    /// it in a pipeline), and what the program MEANS is the language implementation's
    /// ([`super::super::posix_shell_awk`]), whose containment and bounds are stated there. An
    /// invocation or a program that module performs nothing of is a command this session could
    /// not run; a program it ran answers on both streams with the status it exited with.
    pub(super) fn run_awk(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let Some(invocation) = AwkInvocation::read(arguments) else {
            return self.config.statuses.could_not_run;
        };
        // `-f progfile` reads the program out of a file of this session's tree, exactly as a
        // file operand's input is read below.
        let program = match (invocation.program_file(), invocation.program()) {
            (Some(path), _) => match self.read_path(path) {
                Some(held) => held,
                None => {
                    let _ = self.write_stderr(
                        &format!("{AWK_COMMAND}: can't open file {path}\n"),
                        redirections,
                    );
                    return self.config.statuses.failure;
                }
            },
            (None, Some(program)) => program.to_string(),
            (None, None) => return self.config.statuses.could_not_run,
        };
        let input = match invocation.input_file() {
            Some(path) => match self.read_path(path) {
                Some(held) => held,
                None => {
                    let _ = self.write_stderr(
                        &format!("{AWK_COMMAND}: can't open file {path}\n"),
                        redirections,
                    );
                    return self.config.statuses.failure;
                }
            },
            None => match self.read_standard_input(AWK_COMMAND, redirections) {
                Ok(input) => input,
                // There is no terminal behind standard input here, so a program given none
                // reads NOTHING AT ALL: an empty input, which is also what a program with only
                // a `BEGIN` action reads. A redirection naming a file the tree holds nothing at
                // is the utility's own failure and keeps it.
                Err(status) if status == self.config.statuses.could_not_run => String::new(),
                Err(status) => return status,
            },
        };
        let Some(run) = awk_performed(&invocation, &program, &input) else {
            return self.config.statuses.could_not_run;
        };
        if !run.errors.is_empty() {
            let _ = self.write_stderr(&run.errors, redirections);
        }
        if !run.output.is_empty() && !self.write_stdout(&run.output, redirections) {
            return self.config.statuses.failure;
        }
        run.status
    }

    /// `sleep`: the time the program asked to take, added to what this session has slept
    /// ([`Self::slept`]).
    ///
    /// No thread waits for it. This session performs a program's commands in process and
    /// has no clock of its own to spend, so what a `sleep` states is the TIME THE PROGRAM
    /// TOOK: the caller whose API reports a duration, or converges a submitted task on one,
    /// honours it, and a caller that reports no duration performs the sleep in no time at
    /// all. What one program may ask for in total is bounded ([`Bounds::sleep_seconds`]).
    ///
    /// "The sleep utility shall suspend execution for at least the integral number of
    /// seconds specified by the time operand": a time this command cannot read is the
    /// utility's own usage failure, and so is a missing operand.
    ///
    /// A wait that takes the program past the time the environment it runs in ALLOWS it
    /// ([`ShellSession::allowing_time`]) is where that environment ENDS it: the program
    /// never comes back from this wait, so nothing after it is performed and what it had
    /// written before it is all it ever wrote.
    ///
    /// A wait it DID come back from is reported to that environment where it asked to be told
    /// ([`ShellSession::reporting_waits`]), with the tree the program had written by then.
    pub(super) fn run_sleep(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let Some(operand) = arguments.iter().find(|argument| !argument.starts_with('-')) else {
            let _ = self.write_stderr("sleep: missing operand\n", redirections);
            return self.config.statuses.failure;
        };
        let Some(seconds) = stated_seconds(operand) else {
            let _ = self.write_stderr(
                &format!("sleep: invalid time interval '{operand}'\n"),
                redirections,
            );
            return self.config.statuses.failure;
        };
        let asked = ::std::time::Duration::try_from_secs_f64(seconds)
            .unwrap_or(::std::time::Duration::ZERO);
        let ceiling = ::std::time::Duration::from_secs(self.config.bounds.sleep_seconds);
        // This command only WAITED: it is one of the program's commands, and one that did
        // no work at all ([`ShellSession::waited_commands`]).
        self.waited_commands = self.waited_commands.saturating_add(1);
        self.slept = self.slept.saturating_add(asked).min(ceiling);
        if let Some(allowed) = self
            .allowed_time()
            .filter(|allowed| self.slept > *allowed)
        {
            // The program got no further than this allowance, so that is the time it took:
            // the wait it asked for beyond the deadline is time it never reached.
            self.slept = allowed;
            self.end_for_time();
            return super::ENDED_FOR_TIME_STATUS;
        }
        // The wait was TAKEN: the environment this session runs in is told so, with the tree
        // the program had written by now — what the machine holds while the program waits,
        // for a caller that reports it ([`ShellSession::reporting_waits`]).
        self.report_wait();
        self.config.statuses.success
    }

    /// `tee`: "copy standard input to each OUTPUT FILE and also to standard output".
    ///
    /// What it reads is its standard input ([`Self::read_standard_input`]) — a here-document,
    /// a file an input redirection named, or what the stage before it in a pipeline wrote —
    /// and it is written into every file operand, from the start or APPENDED for `-a`
    /// ("append the output to the files"), and then passed on. A write the tree will not take
    /// is reported in the utility's own wording and the command answers failure, without
    /// stopping the files after it.
    pub(super) fn run_tee(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let append = arguments
            .iter()
            .any(|argument| argument == "-a" || argument == "--append");
        let paths: Vec<String> = arguments
            .iter()
            .filter(|argument| !argument.starts_with('-'))
            .cloned()
            .collect();
        let input = match self.read_standard_input(TEE_COMMAND, redirections) {
            Ok(input) => input,
            Err(status) => return status,
        };
        let mut status = self.config.statuses.success;
        for path in paths {
            if !self.write_path(&path, &input, append) {
                let _ = self.write_stderr(
                    &format!("{TEE_COMMAND}: {path}: Cannot write to file\n"),
                    redirections,
                );
                status = self.config.statuses.failure;
            }
        }
        if !self.write_stdout(&input, redirections) {
            status = self.config.statuses.failure;
        }
        status
    }

    /// `printf`: the format with its arguments substituted, on standard output.
    ///
    /// What one format writes is the workspace's one reading of a `printf` format
    /// ([`crate::posix_shell_printf::printf_formatted`]) — its conversions with the flags, the
    /// field width and the precision each states, reused while arguments remain — so a
    /// program that renders a value writes the same text whichever session performs it. A
    /// format carrying a conversion or an escape that reading performs nothing of writes
    /// NOTHING and answers failure: the utility ran and refused the format.
    pub(super) fn run_printf(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let Some((format, rest)) = arguments.split_first() else {
            let _ = self.write_stderr("printf: usage: printf format [arguments]\n", redirections);
            return self.config.statuses.failure;
        };
        let Some(text) = crate::posix_shell_printf::printf_formatted(format, rest) else {
            let _ = self.write_stderr(
                &format!("printf: {format}: invalid format\n"),
                redirections,
            );
            return self.config.statuses.failure;
        };
        if self.write_stdout(&text, redirections) {
            self.config.statuses.success
        } else {
            self.config.statuses.failure
        }
    }

    /// `seq`: the numbers from the first operand to the last, in steps of the increment
    /// between them, one per line — "seq LAST", "seq FIRST LAST" and "seq FIRST INCREMENT
    /// LAST", which is the form a program written as "try this a few times" iterates over.
    ///
    /// WHAT one invocation writes is this workspace's one reading of that utility
    /// ([`crate::posix_shell_numbers::sequence_written`]), which is also what bounds how many
    /// numbers it writes: a form that reading performs nothing of — a non-integer operand, an
    /// option it does not read, a sequence past its bound — is the same closed failure here,
    /// with nothing written.
    pub(super) fn run_sequence(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let Some(text) = crate::posix_shell_numbers::sequence_written(arguments) else {
            return self.config.statuses.could_not_run;
        };
        if self.write_stdout(&text, redirections) {
            self.config.statuses.success
        } else {
            self.config.statuses.failure
        }
    }

    /// `yes`: its operands joined by a space, written on a line over and over — "repeatedly
    /// output a line with all specified STRING(s), or 'y'" — which is how a program generates a
    /// pattern of a stated size without a file to read one from.
    ///
    /// The utility writes "until killed", and what kills it is the reader at the other end of
    /// its stream: this session materialises what one stage of a pipeline hands the next, so
    /// the repetition stops where that stage can take no more, and never past
    /// [`MAX_REPEATED_OUTPUT_BYTES`] ([`repeated_text`], which cuts the last repetition
    /// wherever the reader stopped).
    pub(super) fn run_repeat(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let string = if arguments.is_empty() {
            DEFAULT_REPEATED_STRING.to_string()
        } else {
            arguments.join(" ")
        };
        let text = repeated_text(&string, self.repetition_room(redirections));
        if self.write_stdout(&text, redirections) {
            self.config.statuses.success
        } else {
            self.config.statuses.failure
        }
    }

    /// How many bytes [`Self::run_repeat`] may write: what the stream it writes into can still
    /// take, which for a stage of a pipeline is the room left in the capture collecting it
    /// ([`Bounds::substitution_bytes`]) and for every other stream is this session's own ceiling
    /// ([`MAX_REPEATED_OUTPUT_BYTES`]).
    fn repetition_room(&self, redirections: &Redirections) -> usize {
        // A command whose own output is redirected writes to that file rather than to the
        // capture, so the capture's room is not what stops it there.
        let piped = (redirections.out.is_none() && !redirections.out_to_error)
            .then(|| self.captures.last())
            .flatten()
            .map(|capture| capture.limit.saturating_sub(capture.held.len()));
        piped
            .unwrap_or(MAX_REPEATED_OUTPUT_BYTES)
            .min(MAX_REPEATED_OUTPUT_BYTES)
    }

    /// `test` / `[`: the question its arguments ask, answered as a status — success for
    /// true, failure for false.
    ///
    /// The questions answered are the ones a boot script asks: whether the tree holds a
    /// path (`-e`), a file (`-f`), a directory (`-d`) or a file with something in it
    /// (`-s`), whether a string is empty (`-z`) or not (`-n`), whether two strings are
    /// equal (`=`, `!=`), and how two integers compare (`-eq`, `-ne`, `-lt`, `-le`, `-gt`,
    /// `-ge`). A single argument is true when it is not empty. A form outside that set is
    /// one this command does not answer, which is reported as a command that could not run
    /// rather than as a false answer.
    pub(super) fn run_test(&mut self, name: &str, arguments: &[String]) -> i32 {
        let mut arguments = arguments.to_vec();
        if name == "[" {
            // The `[` spelling is the same utility, and its last argument is the closing
            // bracket rather than part of the question.
            if arguments.last().map(String::as_str) != Some("]") {
                return self.config.statuses.could_not_run;
            }
            arguments.pop();
        }
        let negated = arguments.first().map(String::as_str) == Some("!");
        if negated {
            arguments.remove(0);
        }
        let Some(answer) = self.test_answer(&arguments) else {
            return self.config.statuses.could_not_run;
        };
        if answer != negated {
            self.config.statuses.success
        } else {
            self.config.statuses.failure
        }
    }

    /// [`Self::run_test`]'s reading of the question, or `None` for a form it does not
    /// answer.
    ///
    /// The questions about a FILE are the shared reading of them
    /// ([`posix_shell_files::file_test_answer`]) over this session's own tree, and the
    /// questions about VALUES are the same wherever the utility is performed
    /// ([`value_test_answer`]).
    pub(super) fn test_answer(&mut self, arguments: &[String]) -> Option<bool> {
        let answered = {
            let files = SessionFiles { session: self };
            posix_shell_files::file_test_answer(arguments, &files)
        };
        answered.or_else(|| value_test_answer(arguments))
    }

    /// `sh -c PROGRAM` (and `bash -c`), and `sh FILE`: the program performed in THIS
    /// session, under the same bounds and against the same tree and variables.
    ///
    /// `sh FILE` is the other way a program of an environment with storage is written — a
    /// script the commands before it left in the tree — so the text performed is read out of
    /// the SAME tree ([`Self::read_path`]) and nothing else: no host path is opened for it,
    /// and a path the tree holds no file for is reported the way a shell reports a script it
    /// cannot open, with the status it exits with.
    ///
    /// It counts against the same budget and the same DEPTH a command substitution does
    /// ([`Bounds::substitutions`], [`Bounds::substitution_depth`]): a nested shell is the
    /// other way one program can run another, so what bounds this module's own recursion has
    /// to count both. That accounting is [`Self::run_script_text`]'s, which is the ONE place a
    /// program of this session runs another — it checks the budget and the depth and CHARGES
    /// them around the run, so a program that invokes itself (a script running `sh` on its own
    /// path) ends on that bound rather than on this module's own recursion.
    ///
    /// Any other invocation — a login shell, an interactive one, an option this session has
    /// nothing to apply — needs something this session does not have, so it is a command that
    /// could not run.
    ///
    /// One invocation is not such a case: a shell invoked with NO operand at all. "If there
    /// are no operands and the -c option is not specified, the -s option shall be assumed" —
    /// the shell reads its commands from STANDARD INPUT — so the text it is given there is the
    /// program it performs: the here-document, the file an input redirection names, or what the
    /// stage before it in a pipeline wrote ([`Self::standard_input`]). A session handed none of
    /// those has an input already at end of file, so no command of it runs and the status is
    /// the one a shell that executed none exits with: "the exit status shall be that of the
    /// last command executed", or success where no command was. It is the program a minimal
    /// image whose own command is a shell declares, so a container of one ends exactly as it
    /// does on a node with no terminal attached.
    pub(super) fn run_nested_program(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let Some((first, rest)) = arguments.split_first() else {
            // The program is this shell's own standard input, which the budget and the
            // depth are charged around exactly as they are for an `sh -c` program.
            return match self.standard_input(redirections) {
                Some(program) => self.run_script_text(&program, vec![SHELL_NAME.to_string()]),
                None => self.config.statuses.success,
            };
        };
        // The POSITIONAL PARAMETERS the nested program is given, which is what the operands
        // after the program are: `sh -c PROGRAM NAME ARG…` names the program text, then the
        // NAME that program is invoked under and the arguments after it, and `sh FILE ARG…`
        // gives the script its own path as the name it was invoked under.
        let (program, nested_arguments) = if first == "-c" {
            match rest.split_first() {
                Some((program, operands)) => {
                    // The FIRST operand after the program text is the NAME the program was
                    // invoked under — `$0` — and the ones after it are its `$1`, `$2`, …; an
                    // invocation that names none leaves the shell's own name as `$0`.
                    let mut named = Vec::with_capacity(operands.len().max(1));
                    if operands.is_empty() {
                        named.push(SHELL_NAME.to_string());
                    } else {
                        named.extend(operands.iter().cloned());
                    }
                    (program.clone(), named)
                }
                None => return self.config.statuses.could_not_run,
            }
        } else if first.starts_with('-') {
            return self.config.statuses.could_not_run;
        } else {
            match self.read_path(first) {
                Some(text) => {
                    let mut named = vec![first.clone()];
                    named.extend(rest.iter().cloned());
                    (text, named)
                }
                None => {
                    let _ = self.write_stderr(
                        &format!("sh: {first}: No such file or directory\n"),
                        redirections,
                    );
                    return self.config.statuses.could_not_run;
                }
            }
        };
        // The budget and the depth are checked and CHARGED where the nested program is run
        // ([`Self::run_script_text`]), so there is no second reading of them here to fall out
        // of step with it.
        self.run_script_text(&program, nested_arguments)
    }

    /// `. FILE` (and its bash `source` spelling): the commands of a file the tree holds,
    /// performed in THIS session.
    ///
    /// The dot utility is specified to "execute commands from the file in the current
    /// environment", so the variables the file's own assignments set are the session's once
    /// it has run — which is how a program reads a file of assignments the environment
    /// published to it, a distribution's release file or a tool's profile script. The file
    /// is read out of the tree this session works over and out of nothing else: there is no
    /// search path here, and no host path, so a path the tree holds no file for is one this
    /// utility could not read — reported on standard error, with the status the utility
    /// answers for a file it could not read rather than with the file's own.
    ///
    /// It runs another program in this session, so it spends the same budget and counts
    /// against the same DEPTH an `sh -c` program does ([`Self::run_nested_program`]): a file
    /// that sources itself is bounded by them.
    pub(super) fn run_dot(&mut self, arguments: &[String], redirections: &Redirections) -> i32 {
        let Some(path) = arguments.first() else {
            let _ = self.write_stderr(".: filename argument required\n", redirections);
            return self.config.statuses.failure;
        };
        let Some(contents) = self.read_path(path) else {
            let _ = self.write_stderr(
                &format!(".: {path}: No such file or directory\n"),
                redirections,
            );
            return self.config.statuses.failure;
        };
        if self.substitutions_left == 0
            || self.nesting_depth() >= self.config.bounds.substitution_depth
        {
            return self.config.statuses.could_not_run;
        }
        self.substitutions_left = self.substitutions_left.saturating_sub(1);
        self.nested_programs = self.nested_programs.saturating_add(1);
        let status = self.run_program(&contents);
        self.nested_programs = self.nested_programs.saturating_sub(1);
        status
    }
}
