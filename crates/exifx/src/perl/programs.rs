// SPDX-License-Identifier: GPL-3.0-or-later
//! Programs that are started by `system`, `exec`, `` `command` `` and pipes. Perl uses a shell only if this is needed.

use super::stream::flush_all;
use super::{objects, system, PStr, Sv};
use crate::engine::files::path;
use std::fs::File;
use std::io;
use std::process::{Child, Command};

pub use sys::shell_command;

/// The process for a command given as one string, which may need the shell, or as a list of arguments. What has been
/// printed so far appears before its output. A pipe with a list never uses the shell.
pub fn command(args: &[Sv], is_pipe: bool) -> Command {
    flush_all();
    match args {
        [] => Command::new(""),
        #[cfg(not(windows))]
        [one] if !is_pipe && one.to_pstr().iter().all(|c| is_space(*c)) => sys::nothing(255),
        [one] => shell_command(&one.to_pstr()),
        list => sys::list_command(&list.iter().map(objects::text).collect::<Vec<PStr>>(), is_pipe),
    }
}

/// The process for `system {$program} @args`: the first argument is the name that the program gets.
pub fn command_of(program: &Sv, args: &[Sv]) -> Command {
    flush_all();
    let mut c = Command::new(path(&objects::text(program)));
    #[cfg(unix)]
    if let Some(name) = args.first() {
        std::os::unix::process::CommandExt::arg0(&mut c, path(&objects::text(name)));
    }
    c.args(args.iter().skip(1).map(|a| path(&objects::text(a)).to_path_buf()));
    objects::pass_env(&mut c);
    c
}

/// A process at the other end of a pipe.
pub enum Process {
    Program(Child),
    /// A copy of this program (`open($fh, '-|')`).
    Copy(i64),
}

impl Process {
    pub fn id(&self) -> i64 {
        match self {
            Process::Program(child) => child.id().into(),
            Process::Copy(id) => *id,
        }
    }

    /// Wait for the end. Returns the value for `$?`.
    pub fn wait(self) -> io::Result<i64> {
        match self {
            Process::Program(mut child) => child.wait().map(|status| status_code(&status)),
            Process::Copy(id) => system::wait(id, 0).map(|(_, status)| status.into()),
        }
    }
}

/// Start a program that reads what we write to its standard input (`is_input`), or whose output we read. Returns our end
/// of the pipe.
pub fn start_with_pipe(args: &[Sv], is_input: bool) -> io::Result<(File, Process)> {
    let mut command = command(args, true);
    let (read, write) = io::pipe()?;
    let ours = if is_input {
        command.stdin(read);
        into_file(write)
    } else {
        command.stdout(write);
        into_file(read)
    };
    let child = command.spawn()?;
    drop(command);
    // (the number of the other end is free now, and Perl uses the lower one)
    Ok((ours.try_clone().unwrap_or(ours), Process::Program(child)))
}

/// Start a copy of this program that is connected to this one with a pipe: its standard output is read here, or its
/// standard input is written (`is_input`). Returns nothing in the new process.
pub fn copy_with_pipe(is_input: bool) -> io::Result<Option<(File, Process)>> {
    let (read, write) = io::pipe()?;
    flush_all();
    let id = system::fork()?;
    let (ours, other) = if is_input { (into_file(write), into_file(read)) } else { (into_file(read), into_file(write)) };
    if id == 0 {
        drop(ours);
        super::descriptor::replace_standard(if is_input { 0 } else { 1 }, &other)?;
        return Ok(None);
    }
    drop(other);
    Ok(Some((ours.try_clone().unwrap_or(ours), Process::Copy(id))))
}

/// One end of a pipe as a file.
#[cfg(unix)]
pub fn into_file(end: impl Into<std::os::fd::OwnedFd>) -> File {
    end.into().into()
}

/// One end of a pipe as a file.
#[cfg(windows)]
pub fn into_file(end: impl Into<std::os::windows::io::OwnedHandle>) -> File {
    end.into().into()
}

/// Status of a process as in `$?`.
pub fn status_code(status: &std::process::ExitStatus) -> i64 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status.into_raw().into()
    }
    #[cfg(not(unix))]
    {
        i64::from(status.code().unwrap_or(-1) & 255) << 8
    }
}

/// The name of the program that a command starts, for messages.
pub fn name(args: &[Sv]) -> PStr {
    let first = args.first().map(Sv::to_pstr).unwrap_or_default();
    match args.len() {
        1 => first.split(u8::is_ascii_whitespace).find(|w| !w.is_empty()).unwrap_or_default().into(),
        _ => first,
    }
}

fn is_space(c: u8) -> bool {
    c.is_ascii_whitespace() || c == 0x0b
}

#[cfg(not(windows))]
mod sys {
    use super::*;

    /// Without a shell if the command has no special characters.
    pub fn shell_command(line: &[u8]) -> Command {
        flush_all();
        let line = &line[line.iter().take_while(|c| is_space(**c)).count()..];
        // (all messages can go to the output without a shell, too)
        let trimmed = line.trim_ascii_end();
        let direct = trimmed.strip_suffix(b"2>&1").filter(|l| l.last().is_some_and(u8::is_ascii_whitespace));
        let words = direct.unwrap_or(line.strip_suffix(b"\n").unwrap_or(line));
        let mut words_left = words.split(|b| is_space(*b)).filter(|w| !w.is_empty());
        let mut c = Command::new("/bin/sh");
        objects::pass_env(&mut c);
        if needs_shell(words) {
            #[cfg(unix)]
            std::os::unix::process::CommandExt::arg0(&mut c, "sh");
            c.arg("-c").arg(path(line));
            return c;
        }
        let Some(program) = words_left.next() else { return nothing(1) };
        c = Command::new(path(program));
        objects::pass_env(&mut c);
        c.args(words_left.map(path));
        #[cfg(unix)]
        if direct.is_some() {
            // SAFETY: a new process may call this function
            unsafe {
                std::os::unix::process::CommandExt::pre_exec(&mut c, || {
                    libc::dup2(libc::STDOUT_FILENO, libc::STDERR_FILENO);
                    Ok(())
                })
            };
        }
        c
    }

    /// The new process of Perl if it has no program to run.
    pub fn nothing(status: u8) -> Command {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", &format!("exit {status}")]);
        c
    }

    /// Are there variables, more than one command or anything else for the shell?
    fn needs_shell(line: &[u8]) -> bool {
        let is_command = |name: &[u8]| {
            line.strip_prefix(name).is_some_and(|rest| rest.first().is_some_and(u8::is_ascii_whitespace))
        };
        let word = line.iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
        is_command(b".")
            || is_command(b"exec")
            || line.get(word) == Some(&b'=')
            || line.iter().any(|b| b"$&*(){}[]'\";\\|?<>~`\n".contains(b))
    }

    pub fn list_command(args: &[PStr], _is_pipe: bool) -> Command {
        let mut c = Command::new(path(&args[0]));
        c.args(args[1..].iter().map(|a| path(a)));
        objects::pass_env(&mut c);
        c
    }
}

#[cfg(windows)]
mod sys {
    use super::dos::*;
    use super::*;
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;

    /// Without a shell if the command has no special characters and its program is found.
    pub fn shell_command(line: &[u8]) -> Command {
        flush_all();
        if !has_shell_characters(line) {
            let words = words(line);
            if let Some(program) = words.first().and_then(|w| find_program(w, &[".exe"])) {
                return start(program, words[1..].iter().map(|w| in_quotes(w)).collect());
            }
        }
        shell(&[line.into()])
    }

    /// Commands that are a part of the shell can be used in a list, too.
    pub fn list_command(args: &[PStr], is_pipe: bool) -> Command {
        let extensions: &[&str] = if is_pipe { &[".exe", ".cmd", ".bat"] } else { &[".exe"] };
        match find_program(&args[0], extensions) {
            Some(program) => start(program, args[1..].iter().map(|a| in_quotes(a)).collect()),
            None if is_pipe => Command::new(path(&args[0])),
            None => shell(args),
        }
    }

    fn start(program: PathBuf, args: Vec<PStr>) -> Command {
        let mut c = Command::new(program);
        objects::pass_env(&mut c);
        for a in args {
            c.raw_arg(path(&a));
        }
        c
    }

    fn shell(args: &[PStr]) -> Command {
        let own = objects::env("PERL5SHELL");
        let own = own.to_pstr();
        let mut words = if own.is_empty() { vec![&b"cmd.exe"[..], b"/x/d/c"] } else { words(&own) }.into_iter();
        let program = words.next().unwrap_or(b"cmd.exe");
        let program = find_program(program, &[".exe"]).unwrap_or_else(|| path(program));
        start(program, words.map(PStr::from).chain([for_shell(args)]).collect())
    }

    /// Find a program in the current directory and in those of `PATH`.
    fn find_program(name: &[u8], extensions: &[&str]) -> Option<PathBuf> {
        let name: PStr = name.iter().copied().filter(|c| *c != b'"').collect::<Vec<u8>>().into();
        let has_extension = name.ends_with(b".") || name.len() >= 4 && name[name.len() - 4] == b'.';
        let extensions = if has_extension { &[] } else { extensions };
        let in_dir = |dir: &[u8]| {
            let full = [dir, &name[..]].concat();
            let names = extensions.iter().map(|e| [&full[..], e.as_bytes()].concat()).chain([full.clone()]);
            names.map(|n| path(&n)).find(|p| p.is_file())
        };
        let found = in_dir(b"").or_else(|| {
            let is_path = name.iter().any(|c| matches!(c, b'/' | b'\\'));
            let dirs = if is_path { Vec::new() } else { directories(&objects::env("PATH").to_pstr()) };
            dirs.iter().find_map(|d| in_dir(d))
        });
        found.filter(is_program)
    }

    /// Can Windows start this file? Otherwise the shell looks for the program that belongs to its type.
    fn is_program(file: &PathBuf) -> bool {
        let extension = file.extension().unwrap_or_default().to_ascii_lowercase();
        let mut start = [0; 2];
        extension == "bat"
            || extension == "cmd"
            || std::fs::File::open(file).is_ok_and(|mut f| f.read_exact(&mut start).is_ok() && start == *b"MZ")
    }
}

/// How Perl takes command lines apart on Windows, and puts them together.
#[cfg(any(windows, test))]
mod dos {
    use super::*;

    /// Are there variables, or redirections and pipes outside of quotes?
    pub fn has_shell_characters(line: &[u8]) -> bool {
        let mut quote = None;
        for &c in line {
            match c {
                b'%' => return true,
                b'\'' | b'"' if quote.is_none() => quote = Some(c),
                c if quote == Some(c) => quote = None,
                b'<' | b'>' | b'|' if quote.is_none() => return true,
                _ => {}
            }
        }
        false
    }

    /// The position of the first space outside of double quotes, or the length.
    fn next_space(s: &[u8]) -> usize {
        let mut in_quotes = false;
        let mut i = 0;
        while i < s.len() {
            match s[i] {
                b'\\' if matches!(s.get(i + 1), Some(b'\\' | b'"')) => i += 1,
                b'"' => in_quotes = !in_quotes,
                c if !in_quotes && is_space(c) => return i,
                _ => {}
            }
            i += 1;
        }
        s.len()
    }

    pub fn words(mut line: &[u8]) -> Vec<&[u8]> {
        let mut words = Vec::new();
        loop {
            let start = line.iter().position(|c| !is_space(*c)).unwrap_or(line.len());
            if start == line.len() {
                return words;
            }
            let (word, rest) = line[start..].split_at(next_space(&line[start..]));
            words.push(word);
            line = rest;
        }
    }

    /// An argument in quotes if it needs them. (Perl doesn't protect quotes in it.)
    pub fn in_quotes(arg: &[u8]) -> PStr {
        if arg.is_empty() || arg.iter().any(|c| is_space(*c)) && !arg.contains(&b'"') {
            [b"\"", arg, b"\""].concat().into()
        } else {
            arg.into()
        }
    }

    /// The last argument of `cmd /c`, which removes the quotes around it.
    pub fn for_shell(args: &[PStr]) -> PStr {
        let line = match args {
            [one] if one.is_empty() => return "\"\"".into(),
            [one] if next_space(one) == one.len() => return one.clone(),
            [one] => one.clone(),
            args => args.iter().map(|a| in_quotes(a)).collect::<Vec<_>>().join(&b' ').into(),
        };
        [b"\"", &line[..], b"\""].concat().into()
    }

    /// The directories in `PATH`. Those with a semicolon in their name are in quotes.
    pub fn directories(list: &[u8]) -> Vec<Vec<u8>> {
        let mut dirs = vec![Vec::new()];
        let mut in_quotes = false;
        for &c in list {
            match c {
                b'"' => in_quotes = !in_quotes,
                b';' if !in_quotes => dirs.push(Vec::new()),
                c => dirs.last_mut().into_iter().for_each(|d| d.push(c)),
            }
        }
        dirs.retain(|d| !d.is_empty());
        for d in &mut dirs {
            if !d.ends_with(b"/") && !d.ends_with(b"\\") {
                d.push(b'\\');
            }
        }
        dirs
    }
}

#[cfg(test)]
mod tests {
    use super::dos::*;
    use super::*;

    #[test]
    fn command_lines_of_windows() {
        for (line, expected) in [
            ("echo a b", false),
            ("echo %PATH%", true),
            ("echo \"%PATH%\"", true),
            ("dir > x.txt", true),
            ("echo \"a > b\" 'c | d'", false),
            ("echo \"a' > b\"", false),
            ("echo 'a\" > b", false),
            ("echo 'a' | more", true),
        ] {
            assert_eq!(has_shell_characters(line.as_bytes()), expected, "{line}");
        }
        for (line, expected) in [
            ("  a  b\tc ", vec!["a", "b", "c"]),
            ("\"C:\\Program Files\\x.exe\" \"a b\" c\"d e\"f", vec!["\"C:\\Program Files\\x.exe\"", "\"a b\"", "c\"d e\"f"]),
            (r#"a\"b c\\ d"#, vec![r#"a\"b"#, r"c\\", "d"]),
            ("", vec![]),
        ] {
            let found: Vec<_> = words(line.as_bytes()).into_iter().map(PStr::from).collect();
            assert_eq!(found, expected.into_iter().map(PStr::from).collect::<Vec<_>>(), "{line}");
        }
        for (args, expected) in [
            (vec!["echo a b"], "\"echo a b\""),
            (vec!["ver"], "ver"),
            (vec!["\"a b\""], "\"a b\""),
            (vec!["\"a b\" c"], "\"\"a b\" c\""),
            (vec!["echo", "a b", "", "c", "say \"x y\""], "\"echo \"a b\" \"\" c say \"x y\"\""),
        ] {
            let list: Vec<PStr> = args.iter().map(|a| PStr::from(*a)).collect();
            assert_eq!(for_shell(&list), expected);
        }
        let dirs = directories(b"C:\\a;;\"C:\\b;c\";D:\\;");
        assert_eq!(dirs, [&b"C:\\a\\"[..], b"C:\\b;c\\", b"D:\\"]);
    }
}
