// SPDX-License-Identifier: GPL-3.0-or-later
//! What Perl says about source code with errors.
//!
//! The parser for programs stops at the first error. Perl goes on, and shows up to ten of them. So the
//! source is read again after an error, in the way of Perl's parser (see [`super::grammar`]). It handles an error as
//! all parsers made by yacc do: it goes back to where a statement can start, ignores what follows up to a semicolon
//! (there is one before each `}`, too), and doesn't report other errors before it has accepted three tokens.

use super::grammar::{Action, Tables, END};
use super::tokens::{Fatal, Message, Names, Scope, Tokens};

/// An element of the parser's stack.
struct Entry {
    state: u16,
    /// The statement has no code: it was an error, or a declaration.
    is_empty: bool,
    /// Variables and pragmas that are restored at the end of a block.
    scope: Option<Scope>,
    /// The start of a `BEGIN` block.
    is_begin: bool,
}

/// The messages for the source, and the last one if it ends everything.
pub fn messages(source: Code, names: &dyn Names) -> (Vec<Message>, Option<Fatal>) {
    let mut tokens = Tokens::new(source.text, source.file, source.by_line, names);
    tokens.strict = source.strict.unwrap_or(false);
    source.variables.into_iter().for_each(|n| tokens.declare(n));
    let r = parse(&mut tokens, source.strict.is_some(), source.error_at);
    (tokens.messages, r.err())
}

/// The source, and what is known about it.
pub struct Code<'a> {
    pub text: &'a [u8],
    pub file: &'a str,
    /// Is it a file, which Perl reads line by line?
    pub by_line: bool,
    /// Is "strict vars" in effect at the start? `None` if variables aren't checked.
    pub strict: Option<bool>,
    /// Variables that are known at the start.
    pub variables: Vec<Vec<u8>>,
    /// The position of an error that isn't one of the grammar.
    pub error_at: Option<usize>,
}

fn parse(tokens: &mut Tokens, has_variables: bool, error_at: Option<usize>) -> Result<(), Fatal> {
    let tables = Tables::get();
    let mut stack = vec![Entry { state: 0, is_empty: true, scope: None, is_begin: false }];
    let mut next: Option<(u8, &'static str)> = None;
    // the number of tokens that have to be accepted before errors are reported again
    let mut quiet = 0;
    while let Some(state) = stack.last().map(|e| e.state) {
        let rule = match tables.fixed_rule(state) {
            Some(rule) => rule,
            None => {
                let (token, name) = match next {
                    Some(t) => t,
                    None => {
                        let name = tokens.next()?;
                        let token = if name == "end" { END } else { tables.token(name) };
                        *next.insert((token, name))
                    }
                };
                match tables.action(state, token) {
                    Action::Shift(state) => {
                        let is_begin = name == "SUB" && tokens.sub_name == b"BEGIN";
                        stack.push(Entry { state, is_empty: false, scope: None, is_begin });
                        next = None;
                        quiet -= i32::from(quiet > 0);
                        continue;
                    }
                    Action::Reduce(rule) => rule,
                    Action::Error => {
                        if quiet == 0 {
                            tokens.error("syntax error", Some(name))?;
                        }
                        if quiet == 3 {
                            if token == END {
                                return Ok(());
                            }
                            next = None;
                            if name == "SUBLEXSTART" {
                                tokens.leave_string();
                            }
                        }
                        quiet = 3;
                        while let Some(e) = stack.last() {
                            if let Some(state) = tables.after_error(e.state) {
                                stack.push(Entry { state, is_empty: true, scope: None, is_begin: false });
                                break;
                            }
                            if let Some(e) = stack.pop() {
                                e.scope.into_iter().for_each(|s| tokens.leave_scope(s));
                            }
                        }
                        continue;
                    }
                }
            }
        };
        if rule == 0 {
            return Ok(());
        }
        let r = &tables.rules[rule as usize];
        let from = stack.len().saturating_sub(r.len);
        let mut is_empty = false;
        let mut scope = None;
        match r.name {
            "remember" | "mremember" => scope = Some(tokens.start_scope()),
            "sideff" => is_empty = r.len == 1 && stack[from..].iter().all(|e| e.is_empty),
            "barestmt" => is_empty = is_empty_statement(tables, rule) || r.len == 2 && stack[from].is_empty,
            "fullstmt" => {
                is_empty = stack[from..].iter().all(|e| e.is_empty);
                if !is_empty {
                    tokens.introduce();
                }
            }
            "mintro" | "mexpr" | "mnexpr" => tokens.introduce(),
            "myattrterm" | "my_scalar" | "my_var" | "startbody" => tokens.in_my = None,
            "wantterm" => tokens.expect = super::tokens::Expect::Term,
            _ => {}
        }
        if r.name == "barestmt" {
            let first = tables.first_token(rule);
            let has_error = tokens.errors > 0 || error_at.is_some_and(|at| at <= tokens.use_at);
            if has_error && (first == Some("USE") || stack[from].is_begin) {
                let fatal = tokens.fatal("BEGIN not safe after errors--compilation aborted");
                return Err(Fatal { is_last: true, ..fatal });
            }
            if first == Some("USE") && has_variables {
                use_strict(tokens);
            }
        }
        for e in stack.drain(from..) {
            e.scope.into_iter().for_each(|s| tokens.end_scope(s));
        }
        let Some(state) = stack.last().and_then(|e| tables.goto(e.state, rule)) else { return Ok(()) };
        stack.push(Entry { state, is_empty, scope, is_begin: false });
    }
    Ok(())
}

/// Does this kind of statement have no code of its own?
fn is_empty_statement(tables: &Tables, rule: u16) -> bool {
    matches!(tables.first_token(rule), Some("SUB" | "USE" | ";")) || {
        tables.first_token(rule) == Some("PACKAGE") && tables.rules[rule as usize].len == 4
    }
}

/// The effect of `use strict` on the variables that follow.
fn use_strict(tokens: &mut Tokens) {
    let text = String::from_utf8_lossy(tokens.use_text()).into_owned();
    let mut words = text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != ':').filter(|w| !w.is_empty());
    let on = words.next() == Some("use");
    if words.next() == Some("strict") {
        let list: Vec<&str> = words.collect();
        if list.iter().all(|w| matches!(*w, "qw" | "q")) || list.contains(&"vars") {
            tokens.strict = on;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoNames;

    impl Names for NoNames {
        fn sub(&self, _: &[u8]) -> Option<Option<Vec<u8>>> {
            None
        }

        fn is_declared(&self, _: u8, _: &[u8]) -> bool {
            false
        }
    }

    fn text(source: &str, by_line: bool) -> String {
        let code = Code {
            text: source.as_bytes(),
            file: "FILE",
            by_line,
            strict: Some(false),
            variables: Vec::new(),
            error_at: None,
        };
        let (messages, fatal) = messages(code, &NoNames);
        let is_only = fatal.as_ref().is_some_and(|f| !f.is_last);
        let texts = messages.into_iter().filter_map(|m| match m {
            Message::Error(_) if is_only => None,
            Message::Error(t) | Message::Warning(t) => Some(t),
        });
        String::from_utf8(texts.chain(fatal.map(|f| f.text)).flatten().collect()).unwrap()
    }

    #[test]
    fn same_messages_as_perl() {
        // source, is it a file, and what Perl says about it
        let cases: &[(&str, bool, &str)] = &[
            (
                "%x = (\n    a => 1,\n    b => { c => 2 );\n1;\n",
                true,
                concat!(
                    "syntax error at FILE line 3, near \"2 )\"\n",
                    "Missing right curly or square bracket at FILE line 4, at end of line\n",
                ),
            ),
            (
                "my %h = (a => 1;\n1;\n",
                true,
                "syntax error at FILE line 1, near \"1;\"\n",
            ),
            (
                "$x = 'abc;\n1;\n",
                true,
                "Can't find string terminator \"'\" anywhere before EOF at FILE line 1.\n",
            ),
            (
                "if ($x) {\n    $y = 1;\n}}\n$z = ;\n1;\n",
                true,
                concat!(
                    "Unmatched right curly bracket at FILE line 3, at end of line\n",
                    "syntax error at FILE line 3, near \"}}\"\n",
                ),
            ),
            (
                "$x = \"a $h{b} c\" 5;\n$y = 1 +* 2;\n1;\n",
                true,
                concat!(
                    "Number found where operator expected at FILE line 1, near \"\"a $h{b} c\" 5\"\n",
                    "\t(Missing operator before  5?)\n",
                    "syntax error at FILE line 1, near \"\"a $h{b} c\" 5\"\n",
                ),
            ),
            (
                "$x = [1, 2;\n$y = {3, 4;\n$z = (5;\n1;\n",
                true,
                concat!(
                    "syntax error at FILE line 1, near \"2;\"\n",
                    "syntax error at FILE line 3, near \"$z \"\n",
                    "Missing right curly or square bracket at FILE line 4, at end of line\n",
                ),
            ),
            (
                "use strict; my $x = ; { my $y = 1; } $y; $x; 1",
                false,
                concat!(
                    "syntax error at FILE line 1, at EOF\n",
                    "Global symbol \"$y\" requires explicit package name (did you forget to declare \"my $y\"?) at FILE line 1.\n",
                ),
            ),
            (
                "$a = ; $b = 1; $c = ; $d = ; 1;",
                false,
                concat!(
                    "syntax error at FILE line 1, at EOF\n",
                    "syntax error at FILE line 1, at EOF\n",
                    "syntax error at FILE line 1, at EOF\n",
                ),
            ),
            (
                "package Foo; my $x = (1, 2)) + 3; use strict; $y = 1; 1",
                false,
                concat!(
                    "syntax error at FILE line 1, near \")) \"\n",
                    "BEGIN not safe after errors--compilation aborted at FILE line 1.\n",
                ),
            ),
            (
                "$x = <<X;\ntext\n",
                true,
                "Can't find string terminator \"X\" anywhere before EOF at FILE line 1.\n",
            ),
        ];
        for (source, by_line, expected) in cases {
            assert_eq!(text(source, *by_line), *expected, "{source}");
        }
        let lines = |n: u32| (1..=n).map(|i| format!("syntax error at FILE line {i}, at EOF\n")).collect::<String>();
        assert_eq!(text(&"$a = ;\n".repeat(9), false), lines(9));
        assert_eq!(text(&"$a = ;\n".repeat(12), false), lines(10) + "FILE has too many errors.\n");
    }

    #[test]
    fn correct_code_has_no_errors() {
        let source = r#"
            package Foo; use strict; our ($x, $y, %h, @a) = (1, 2);
            sub f($$) { my ($self, @list) = @_; return wantarray ? @list : scalar @list }
            foreach my $k (sort { $a <=> $b } keys %h) {
                next if $k eq 'x' or $k =~ m{^/\d+$}i; $h{$k}{a}[0] .= "$k: $h{$k}{a}[1]\n";
            }
            my %t = (a => { b => [1, 2, qw(c d)] }, 'c-d' => sub { my $v = shift; $v =~ s/(\w+)/<$1>/g; $v }, -e => 1);
            if (@a > 1 && not $x) { print STDERR "text $$x{a} @{[1 + 2]}\n" } elsif ($x) { $y = -$x ** 2 } else { die }
            my $z = $x ? { a => 1 } : [map { $_ => 1 } grep { !/x/ } @a];
            do { $x++ } while ($x < 5); ${$z->{a}} = @{$z->{b}};
            unless (open(my $fh, '<', $x)) { warn "no: $!"; } else { local $/ = undef; my $d = <$fh>; close $fh; }
            print <<"END" . 'x', <<~'E'; $x = $y / 2 // 3; $t{c}->(1)->[0] = \&f; for (my $i = 0; $i < 3; ++$i) { last }
text $x
END
              more
              E
            eval { f(1, 2); 1 } or $x = $@; @t{'a', 'b'} = (1, 2);
            my ($p, undef) = @t{qw(a b)}; $x = [ @$z[0, 1], $#{$z}, $#a ];
            1;
        "#;
        assert_eq!(text(source, false), "");
        assert_eq!(text(source, true), "");
    }

    #[test]
    fn any_text_is_accepted() {
        let source = "$h{a}[1] = \"$x->{b} @{[ f(1) ]}\" . <<X . s/a/b/ . q{c} . \
                      sub { my ($y) = @_ }->(${^W}, $#{a}, *x{A});\nx\nX\n";
        for i in 0..source.len() {
            for other in ["", "{", "}", "'", "\"", "$", "<<", "#", "\n", "\0"] {
                let damaged = [&source[..i], other, &source[i + 1..]].concat();
                text(&damaged, true);
                text(&damaged, false);
                text(&damaged[..i], true);
            }
        }
    }
}
