// SPDX-License-Identifier: GPL-3.0-or-later
//! Tag values in a string: `$make $model`, `${createdate;DateFmt("%Y")}` (from `Writer.pl`).

use super::binary::init_order;
use super::info::{copy_number, get_tag_name, split_group};
use super::value::ValueType;
use super::{globals, shortcuts, EtHandle, ExifTool};
use crate::perl::eval::{self, Vars};
use crate::perl::num::{warn_undef, warn_undef_var};
use crate::perl::{catch_warnings, die, symtab, warn, wide, Hv, PStr, Sv};
use rustc_hash::{FxHashMap, FxHashSet};

/// What [`ExifTool::insert_tag_values`] does with tags that don't exist.
pub enum Missing<'a> {
    /// Use an empty string (or the value of the MissingTagValue option).
    Empty,
    /// Issue a minor error, and return `None`.
    Error,
    /// Issue a minor warning, and return `None`.
    Warn,
    /// Return `None`.
    Silent,
    /// Return an expression with `$info{TAG}` for each tag, and store the values.
    Info(&'a mut Hv),
}

/// Tag keys by document ("0" for the main document), for each tag used in a string. This
/// makes [`ExifTool::insert_tag_values`] faster when it is called for many documents.
pub type KeyCache = FxHashMap<PStr, FxHashMap<PStr, PStr>>;

/// Expression that is used if there is nothing after the semicolon: removes characters
/// that aren't allowed in file names on Windows.
const DEFAULT_EXPR: &str = r#"tr(/\\?*:|"<>\0)()d"#;

/// Something that begins with "$" in a string.
enum Item {
    /// "$$" represents a "$" symbol.
    Dollar,
    /// "$/" is a newline.
    NewLine,
    Tag(TagSpec),
}

/// A tag in a string.
struct TagSpec {
    /// Name with optional groups.
    name: PStr,
    /// "#": use the ValueConv value.
    by_value: bool,
    /// "@": evaluate the expression for each item of a list.
    as_list: bool,
    /// Perl expression that changes the value (`$_`).
    expr: Option<PStr>,
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Length of a tag or group name at the start of a string (`/^[-\w]*\w/`).
fn name_len(s: &[u8]) -> usize {
    let n = s.iter().take_while(|&&b| is_word(b) || b == b'-').count();
    s[..n].iter().rposition(|&b| is_word(b)).map_or(0, |i| i + 1)
}

/// Remove optional space and a closing bracket (`s/^\s*\}//`).
fn strip_bracket(s: &[u8]) -> Option<&[u8]> {
    s.trim_ascii_start().strip_prefix(b"}")
}

/// Find the next tag or symbol in a string. Returns the text before it, and the rest of
/// the string.
fn next_item(line: &[u8]) -> Option<(&[u8], Item, &[u8])> {
    for i in (0..line.len()).filter(|&i| line[i] == b'$') {
        let (pre, rest) = (&line[..i], &line[i + 1..]);
        let (bracket, rest) = match rest.strip_prefix(b"{") {
            Some(r) => (true, r.trim_ascii_start()),
            None => (false, rest),
        };
        let symbol = match rest.first() {
            Some(b'$') => Item::Dollar,
            Some(b'/') => Item::NewLine,
            _ => match name_len(rest) {
                0 => continue,
                n => {
                    let (tag, rest) = parse_tag(&rest[..n], &rest[n..], bracket);
                    return Some((pre, Item::Tag(tag), rest));
                }
            },
        };
        let rest = &rest[1..];
        return Some((pre, symbol, strip_bracket(rest).filter(|_| bracket).unwrap_or(rest)));
    }
    None
}

/// Parse what follows the first name of a tag.
fn parse_tag<'a>(name: &'a [u8], mut rest: &'a [u8], bracket: bool) -> (TagSpec, &'a [u8]) {
    // allow multiple group names
    let mut name = name.to_vec();
    while let Some(n) = rest.strip_prefix(b":").map(name_len).filter(|n| *n > 0) {
        name.extend_from_slice(&rest[..n + 1]);
        rest = &rest[n + 1..];
    }
    let mut tag = TagSpec { name: name.into(), by_value: false, as_list: false, expr: None };
    // allow trailing '#' to indicate ValueConv value
    if let Some(r) = rest.strip_prefix(b"#") {
        tag.by_value = true;
        rest = r;
    }
    if !bracket {
        return (tag, rest);
    }
    // special advanced formatting '@' feature to evaluate list values separately
    if let Some(r) = rest.strip_prefix(b"@") {
        tag.as_list = true;
        rest = r;
        if let Some(r) = rest.strip_prefix(b"#") {
            tag.by_value = true;
            rest = r;
        }
    }
    // remove trailing bracket if there was a leading one
    // and extract Perl expression from inside brackets if it exists
    if let Some(r) = strip_bracket(rest) {
        return (tag, r);
    }
    if let Some((expr, r)) = rest.trim_ascii_start().strip_prefix(b";").and_then(parse_expr) {
        // use default Windows filename filter if expression is empty
        tag.expr = Some(if expr.is_empty() { DEFAULT_EXPR.into() } else { expr });
        rest = r;
    }
    (tag, rest)
}

/// Split an expression from the closing bracket and the rest of the string. The expression
/// may contain brackets, too.
fn parse_expr(s: &[u8]) -> Option<(PStr, &[u8])> {
    // (without the space before the closing bracket)
    let part = |s: &[u8]| {
        let end = s.iter().position(|&b| b == b'}')?;
        Some((s[..end].trim_ascii_end().len(), end + 1))
    };
    let mut rest = s.trim_ascii_start();
    let (n, skip) = part(rest)?;
    let mut expr = rest[..n].to_vec();
    let mut level = expr.iter().filter(|&&b| b == b'{').count();
    rest = &rest[skip..];
    // increase nesting level for each opening brace
    while level > 0 {
        let Some((n, skip)) = part(rest) else { break };
        expr.push(b'}'); // this brace was part of the expression
        expr.extend_from_slice(&rest[..n]);
        level = level - 1 + rest[..n].iter().filter(|&&b| b == b'{').count();
        rest = &rest[skip..];
    }
    Some((expr.into(), rest))
}

/// `/\b(main|doc(\d+(-\d+)*)):/`: number of the document in the groups of a tag in lower
/// case, "0" for the main document.
fn doc_number(tag: &[u8]) -> Option<PStr> {
    let groups = &tag[..tag.iter().rposition(|&b| b == b':')?];
    groups.split(|&b| b == b':').find_map(|g| {
        // (the group may have a prefix like "3-", but not a family number)
        let start = |name: &[u8]| {
            (0..g.len()).find(|&i| g[i..].starts_with(name) && (i == 0 || !is_word(g[i - 1])))
        };
        if start(b"main").is_some_and(|i| g.len() == i + 4) {
            return Some("0".into());
        }
        let num = &g[start(b"doc")? + 3..];
        let ok = num.split(|&b| b == b'-').all(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit));
        ok.then(|| if num == b"0" { "0".into() } else { num.into() })
    })
}

/// `/\b(main|doc\d+):/i`: does the tag have a group for a document?
fn has_doc(tag: &[u8]) -> bool {
    let lc = tag.to_ascii_lowercase();
    lc.iter().rposition(|&b| b == b':').is_some_and(|i| {
        lc[..i].split(|&b| b == b':').any(|g| {
            let tail = |n: usize| n == 0 || !is_word(g[n - 1]);
            let digits = g.iter().rev().take_while(|b| b.is_ascii_digit()).count();
            (g.ends_with(b"main") && tail(g.len() - 4))
                || (digits > 0 && g[..g.len() - digits].ends_with(b"doc") && tail(g.len() - digits - 3))
        })
    })
}

/// Remove an "All" group from group names. `None` if there isn't any.
fn strip_all_group(groups: &[u8]) -> Option<PStr> {
    let all: Vec<&[u8]> = groups.split(|&b| b == b':').collect();
    let i = all.iter().position(|g| super::info::is_all(g))?;
    let mut rest = all[..i].to_vec();
    rest.extend_from_slice(&all[i + 1..]);
    Some(rest.join(&b':').into())
}

/// `grep /^$tag(\s|$)/i, @tags`
fn same_name(tags: &[PStr], name: &[u8]) -> Vec<PStr> {
    let same = |k: &&PStr| {
        k.get(..name.len()).is_some_and(|s| s.eq_ignore_ascii_case(name))
            && k.get(name.len()).is_none_or(u8::is_ascii_whitespace)
    };
    tags.iter().filter(same).cloned().collect()
}

impl ExifTool {
    /// `$self->InsertTagValues($string, $foundTags, $opt, $docGrp, $cache)`: replace the
    /// tag names in a string by their values.
    ///
    /// Tag names are not case sensitive and may end with "#" for the ValueConv value. They
    /// may be in brackets, with a Perl expression that changes the value (`$_`) after a
    /// semicolon. `$GROUP:all` is 1 if any tag of the group exists, or 0 otherwise.
    ///
    /// `found` are the keys of the tags that can be used (the last result of
    /// [`ExifTool::get_info`] by default). `doc_group` ("Main", "Doc1"...) selects a
    /// document. In this case tag keys may be kept in `cache` for the next document.
    ///
    /// ```no_run
    /// use exifx::engine::insert::Missing;
    /// let mut et = exifx::ExifTool::new();
    /// et.image_info("photo.jpg", &[]);
    /// let name = "$Model ${DateTimeOriginal;DateFmt('%Y-%m-%d')}".into();
    /// if let Some(name) = et.insert_tag_values(&name, None, Missing::Warn, None, None) {
    ///     println!("{name}");
    /// }
    /// ```
    ///
    /// @perl Image::ExifTool::InsertTagValues
    pub fn insert_tag_values(
        &mut self,
        s: &PStr,
        found: Option<&[PStr]>,
        mut missing: Missing<'_>,
        doc_group: Option<&str>,
        cache: Option<&mut KeyCache>,
    ) -> Option<PStr> {
        init_order();
        let all_found;
        let found = match found {
            Some(f) => f,
            None => {
                all_found = self.found_tags.clone().unwrap_or_default();
                &all_found
            }
        };
        let doc_group = doc_group.filter(|d| !d.is_empty());
        // no cache if no document groups
        let mut cache = cache.filter(|_| doc_group.is_some());
        let mut out: Vec<u8> = Vec::with_capacity(s.len());
        let mut parts: Vec<PStr> = Vec::new(); // (what comes before `out`, if it has characters above 0xff)
        let mut line: &[u8] = s;
        while let Some((pre, item, rest)) = next_item(line) {
            line = rest;
            let after_dollar = out.strip_suffix(b"\n").unwrap_or(&out).ends_with(b"$");
            out.extend_from_slice(pre);
            let tag = match item {
                Item::NewLine => {
                    out.push(b'\n');
                    continue;
                }
                Item::Dollar => {
                    // ("$$self{var}" in string)
                    let is_self = rest.starts_with(b"self") && !rest.get(4).is_some_and(|&b| is_word(b));
                    out.extend_from_slice(if is_self && !after_dollar { b"$$" } else { b"$" });
                    continue;
                }
                Item::Tag(t) => t,
            };
            let mut names = vec![tag.name.clone()];
            shortcuts::expand(&mut names, false);
            if names.is_empty() {
                continue;
            }
            // save advanced formatting expression to allow access by user-defined ValueConv
            self.set("FMT_EXPR", tag.expr.clone());
            let mut list: Vec<Sv> = Vec::new();
            let mut key = PStr::EMPTY;
            for name in names {
                self.tag_values(name, &tag, found, doc_group, cache.as_deref_mut(), &mut key, &mut list);
            }
            let mut val = (!list.is_empty()).then(|| self.join_values(&list));
            // evaluate advanced formatting expression if given (eg. "${TAG;EXPR}")
            let shown_name = || match doc_group {
                Some(d) if !has_doc(&tag.name) => [d.as_bytes(), b":", &tag.name].concat(),
                _ => tag.name.to_vec(),
            };
            let has_expr = tag.expr.is_some() && val.is_some();
            if let (Some(expr), Some(v)) = (&tag.expr, val.take_if(|_| has_expr)) {
                val = self.format_value(expr, v, list, &key, tag.as_list);
                if let Some(w) = globals::clean_warning(None) {
                    let msg = [&w[..], b" for '", &shown_name(), b"'"].concat();
                    match missing {
                        Missing::Error => _ = self.error(msg),
                        Missing::Warn | Missing::Info(_) => _ = self.warn(msg),
                        Missing::Empty | Missing::Silent => {}
                    }
                }
            }
            let undef_ok = matches!(missing, Missing::Info(_)) && self.options.undef_tags.truthy();
            if val.is_none() && !undef_ok {
                val = self.options.missing_tag_value.clone().defined().map(|v| v.to_pstr());
                if val.is_none() {
                    let msg = match has_expr {
                        true => [b"Advanced formatting expression returned undef for '", &shown_name()[..], b"'"].concat(),
                        false => [b"Tag '", &shown_name()[..], b"' not defined"].concat(),
                    };
                    let stop = match missing {
                        Missing::Error => self.error_minor(msg, true),
                        Missing::Warn => self.warn_minor(msg, 2),
                        Missing::Silent => true,
                        Missing::Empty | Missing::Info(_) => false,
                    };
                    if stop {
                        self.delete("FMT_EXPR");
                        return None;
                    }
                    if !matches!(missing, Missing::Info(_)) || self.options.ignore_minor_errors.truthy() {
                        val = Some(PStr::EMPTY);
                    }
                }
            }
            match &mut missing {
                Missing::Info(info) => {
                    let mut var = tag.name.to_vec();
                    if tag.by_value {
                        var.push(b'#');
                    }
                    if tag.expr.is_some() {
                        // generate unique variable name for this modified tag value
                        let name = |i: usize| [&var[..], b".expr", i.to_string().as_bytes()].concat();
                        let i = (1..).find(|&i| !info.contains_key(&name(i)[..])).unwrap_or(1);
                        var = name(i);
                    }
                    out.extend_from_slice(b"$info{'");
                    out.extend_from_slice(&var);
                    out.extend_from_slice(b"'}");
                    info.insert(var.into(), val.into());
                }
                _ => match val {
                    Some(val) if wide::is_wide(&val) => parts.extend([std::mem::take(&mut out).into(), val]),
                    val => out.extend_from_slice(&val.unwrap_or_default()),
                },
            }
        }
        self.delete("FMT_EXPR");
        out.extend_from_slice(line);
        if parts.is_empty() {
            return Some(out.into());
        }
        parts.push(out.into());
        Some(wide::concat(&parts))
    }

    /// Add the value(s) of a tag to a list. `key` is set to the key of the tag.
    #[allow(clippy::too_many_arguments)]
    fn tag_values(
        &mut self,
        name: PStr,
        tag: &TagSpec,
        found: &[PStr],
        doc_group: Option<&str>,
        cache: Option<&mut KeyCache>,
        key: &mut PStr,
        list: &mut Vec<Sv>,
    ) {
        // temporarily reset ListJoin option if evaluating list values separately
        let list_join = tag.as_list.then(|| self.set_option("ListJoin", Sv::Undef));
        let ty = tag.by_value.then_some(ValueType::ValueConv);
        let lc_name = PStr::from(name.to_ascii_lowercase());
        let is_all = lc_name == "all" || lc_name.ends_with(b":all");
        let val = match (cache, doc_group) {
            (Some(cache), Some(doc)) if !is_all => {
                // remove group from tag name (but not lower-case version)
                let (group, name) = match split_group(&name) {
                    Some((g, n)) => (Some(g), n),
                    None => (None, &name[..]),
                };
                let keys = cache.entry(lc_name.clone()).or_insert_with(|| self.keys_by_doc(group, name, found));
                let doc = doc_number(&lc_name).or_else(|| {
                    let digits = doc.bytes().rev().take_while(|b| b.is_ascii_digit() || *b == b'-').count();
                    Some(doc[doc.len() - digits..].trim_start_matches('-')).filter(|d| !d.is_empty()).map(PStr::from)
                });
                match keys.get(&doc.unwrap_or_else(|| "0".into())) {
                    Some(k) => {
                        *key = k.clone();
                        self.get_value(k, ty)
                    }
                    None => {
                        *key = name.into();
                        Sv::Undef
                    }
                }
            }
            _ => self.find_tag_value(name, found, doc_group, ty, key, list),
        };
        if let Some(j) = list_join {
            self.set_option("ListJoin", j);
        }
        self.push_value(val, list, tag.as_list);
    }

    /// Find all tags with a name, and return their keys by document number.
    fn keys_by_doc(&self, group: Option<&[u8]>, name: &[u8], found: &[PStr]) -> FxHashMap<PStr, PStr> {
        let mut matches = same_name(found, name);
        if let Some(g) = group {
            matches = self.group_matches(g, &matches);
        }
        let mut keys: FxHashMap<PStr, PStr> = FxHashMap::default();
        for k in matches {
            let doc = self.tag_extra.get(&k).and_then(|x| x.g3.clone()).unwrap_or_else(|| "0".into());
            if let Some(old) = keys.get(&doc) {
                // keep the most recently extracted tag
                let Some(cur) = copy_number(old) else { continue };
                if copy_number(&k).is_some_and(|n| n < cur) {
                    continue;
                }
            }
            keys.insert(doc, k);
        }
        keys
    }

    /// Value of a tag. If the tag has an "All" group, the values of all matching tags are
    /// added to `list` instead.
    fn find_tag_value(
        &mut self,
        name: PStr,
        found: &[PStr],
        doc_group: Option<&str>,
        ty: Option<ValueType>,
        key: &mut PStr,
        list: &mut Vec<Sv>,
    ) -> Sv {
        // add document number to tag if specified and it doesn't already exist
        let mut name = match doc_group {
            Some(d) if !has_doc(&name) => PStr::from([d.as_bytes(), b":", &name].concat()),
            _ => name,
        };
        let lc_name = name.to_ascii_lowercase();
        let mut alt: Option<EtHandle> = None;
        if let Some((start, end)) = file_group(&name) {
            let g8 = [b"File", &name[start + 4..end]].concat();
            alt = self.alt_exiftool.get(&g8[..]).cloned();
            name = match alt {
                Some(_) => [&name[..start], &name[end + 1..]].concat().into(),
                None => "no_alt_file".into(),
            };
        }
        *key = name.clone();
        if lc_name == b"all" {
            return Sv::Int(1); // always some tag available
        }
        // ("$self{var}" or "$file1:self{var}" in string)
        let Some(alt) = alt else {
            return match self.user_param(&lc_name) {
                Some(v) => v,
                None if name == "self" => Sv::Et,
                None => self.value_from(name, found, ty, key, list),
            };
        };
        if let Some(v) = alt.0.borrow().user_param(&lc_name) {
            return v;
        }
        if name == "self" {
            return Sv::EtObj(alt);
        }
        let mut et = alt.0.borrow_mut();
        let found = et.found_tags.clone().unwrap_or_default();
        et.value_from(name, &found, ty, key, list)
    }

    /// Value of a user-defined parameter.
    fn user_param(&self, name: &[u8]) -> Option<Sv> {
        self.options.user_param.as_hash()?.get(name)?.clone().defined()
    }

    /// The part of [`ExifTool::find_tag_value`] that applies to one file.
    fn value_from(
        &mut self,
        name: PStr,
        found: &[PStr],
        ty: Option<ValueType>,
        key: &mut PStr,
        list: &mut Vec<Sv>,
    ) -> Sv {
        let Some((group, tag)) = split_group(&name) else {
            // get the tag value (note: this direct access allows excluded tags
            // to be accessed if the case is correct and a group name is not used)
            let val = self.get_value(&name, ty);
            if val.is_defined() {
                return val;
            }
            // check for tag name with different case
            return match found.iter().find(|k| k.eq_ignore_ascii_case(&name)) {
                Some(k) => {
                    *key = k.clone();
                    self.get_value(k, ty)
                }
                None => Sv::Undef,
            };
        };
        *key = tag.into();
        let is_all = tag.eq_ignore_ascii_case(b"all");
        // join values of all matching tags if "All" group is used
        // (and remove "All" from group prefix)
        if let Some(group) = strip_all_group(group) {
            let mut matches = if is_all { found.to_vec() } else { same_name(found, tag) };
            if !group.is_empty() {
                matches = self.group_matches(&group, &matches);
            }
            for k in &matches {
                let v = self.get_value(k, ty);
                self.push_value(v, list, false);
            }
            return Sv::Undef;
        }
        if is_all {
            // return "1" if any tag from the specified group exists
            return Sv::Int(self.first_group_match(group, found).is_some().into());
        }
        // find the specified tag
        let mut val = Sv::Undef;
        for k in self.group_matches(group, &same_name(found, tag)) {
            if val.is_defined() {
                if let Some(n) = copy_number(&k) {
                    // take the most recently extracted tag
                    if copy_number(key).is_none_or(|old| old > n) {
                        continue;
                    }
                }
            }
            val = self.get_value(&k, ty);
            *key = k;
            if get_tag_name(key) == *key {
                break; // all done if we got our best match
            }
        }
        val
    }

    /// `$self->PushValue($val, \@list, $missing)`: add a value to a list of strings. If
    /// `missing`, the value of the `MissingTagValue` option is used for an undefined value.
    ///
    /// @perl Image::ExifTool::PushValue
    fn push_value(&mut self, val: Sv, list: &mut Vec<Sv>, missing: bool) {
        match val {
            Sv::Undef => {
                if missing && self.options.missing_tag_value.is_defined() {
                    list.push(self.options.missing_tag_value.clone());
                }
            }
            Sv::Array(a) if !a.borrow().first().is_some_and(Sv::is_hash) => {
                let items = a.borrow().clone();
                for v in items {
                    self.push_value(v, list, missing);
                }
            }
            v @ (Sv::Array(_) | Sv::Hash(_)) => {
                let text = crate::formats::xmp_struct::serialize_struct(self, &v);
                list.push(text.into());
            }
            v if v.is_scalar_ref() => {
                let data = v.data();
                let is_binary = self.options.binary.truthy();
                if !is_binary && v.is_unreadable() {
                    warn_undef("pattern match (m//)");
                }
                list.push(if is_binary && v.is_unreadable() {
                    Sv::Undef
                } else if is_binary || data.starts_with(b"Binary data") {
                    Sv::Str(data)
                } else {
                    format!("Binary data {} bytes", v.data_len()).into()
                });
            }
            v => list.push(v),
        }
    }

    fn join_values(&self, list: &[Sv]) -> PStr {
        for (i, _) in list.iter().enumerate().filter(|(_, v)| v.is_undef()) {
            warn_undef_var(&format!("$val[{i}]"), "join or string");
        }
        let list: Vec<PStr> = list.iter().map(Sv::to_pstr).collect();
        wide::join(&self.options.list_sep, &list)
    }

    /// Evaluate an advanced formatting expression, which changes `$_`. It is evaluated for
    /// each item of the list if `as_list`. Warnings and errors are available from
    /// [`globals::get_warning`].
    fn format_value(&mut self, expr: &PStr, val: PStr, list: Vec<Sv>, key: &PStr, as_list: bool) -> Option<PStr> {
        globals::set_warning(None);
        let mut vars = Vars::new();
        vars.set("self", Sv::Et);
        vars.set("advFmtSelf", Sv::Et);
        vars.set("tag", key);
        vars.set("val", &val);
        vars.set_list("val", list.clone());
        // (functions of a configuration file may use this)
        let current = symtab::glob(b"Image::ExifTool::advFmtSelf");
        current.set(Sv::Et);
        let mut run = |et: &mut ExifTool, v: Sv| {
            vars.set("_", v);
            let result = eval::compile_cached(expr).and_then(|p| catch_warnings(|| eval::run(et, &p, &mut vars)));
            if let Err(e) = result {
                globals::set_warning(Some(e));
            }
            vars.get("_")
        };
        if as_list {
            let list: Vec<Sv> = list.into_iter().map(|v| run(self, v)).filter(Sv::is_defined).collect();
            current.set(Sv::Undef);
            // join back together if any values are still defined
            return (!list.is_empty()).then(|| self.join_values(&list));
        }
        let val = run(self, Sv::Str(val));
        current.set(Sv::Undef);
        match val {
            Sv::Undef => None,
            Sv::Array(a) => Some(self.join_values(&a.borrow())),
            v => Some(v.to_pstr()),
        }
    }

    // ---- functions for expressions ------------------------------------------------------------

    /// `DateFmt($format)`: reformat a date/time value. If this isn't possible, a warning is
    /// issued and the result is undefined.
    ///
    /// @perl Image::ExifTool::DateFmt
    pub fn date_fmt(&mut self, date: &Sv, format: &Sv) -> Sv {
        // (all other options have default values)
        let mut et = ExifTool::new();
        et.options.date_format = format.clone();
        et.options.strict_date = Sv::Int(1);
        let shift = self.options.global_time_shift.clone();
        if shift.is_defined() {
            et.options.global_time_shift = shift.clone();
            et.global_time_offset = self.global_time_offset.clone();
        }
        let val = match et.convert_date_time(date) {
            Ok(v) => v,
            Err(e) => return die(e),
        };
        if val.is_undef() {
            warn("Error converting date/time\n");
        }
        if shift.truthy() {
            self.global_time_offset = et.global_time_offset;
        }
        val
    }

    /// `NoDups($flag)`: remove duplicate items from a list. If `only_changes`, the result is
    /// undefined if there are no duplicates.
    ///
    /// @perl Image::ExifTool::NoDups
    pub fn no_dups(&mut self, val: &Sv, only_changes: bool) -> Sv {
        let sep = self.options.list_sep.clone();
        let text = val.to_pstr();
        let mut seen: FxHashSet<PStr> = FxHashSet::default();
        let items: Vec<PStr> =
            super::value::split_str(&text, &sep).into_iter().filter(|s| seen.insert(s.clone())).collect();
        let new = PStr::from(items.join(&sep[..]));
        if only_changes && new == text { Sv::Undef } else { new.into() }
    }

    /// `SetTags(@tags)`: copy tags of this file into an image. Returns the new image and the
    /// result of [`ExifTool::write_info`].
    ///
    /// @perl Image::ExifTool::SetTags
    pub fn set_tags(&mut self, image: &Sv, tags: &[Sv]) -> (Sv, i64) {
        use crate::engine::out::OutFile;
        use crate::write::writer::{Dest, SetArg};
        let mut et = ExifTool::new();
        let tags: Vec<SetArg> = tags.iter().map(|t| SetArg::Tag(t.to_pstr())).collect();
        et.set_new_values_from(self, &tags);
        let out = OutFile::mem();
        let raf = super::raf::Raf::from_data(image.to_pstr());
        let result = et.write_info(Some(raf.into()), Dest::Out(out.clone()), None);
        // (the image stays the same if there was an error, or if nothing was changed)
        (if result == 1 { Sv::bin(out.take()) } else { image.clone() }, result)
    }
}

/// Find a family 8 group (`/\bfile\d+:/i`) in a tag name. Returns its start and end.
fn file_group(name: &[u8]) -> Option<(usize, usize)> {
    (0..name.len()).find_map(|i| {
        name.get(i..i + 4).filter(|s| s.eq_ignore_ascii_case(b"file"))?;
        let end = i + 4 + name[i + 4..].iter().take_while(|b| b.is_ascii_digit()).count();
        let ok = end > i + 4 && name.get(end) == Some(&b':') && (i == 0 || !is_word(name[i - 1]));
        ok.then_some((i, end))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The string with "<TAG#@;EXPR>" for each tag.
    fn parsed(mut line: &[u8]) -> PStr {
        let mut out = Vec::new();
        while let Some((pre, item, rest)) = next_item(line) {
            out.extend_from_slice(pre);
            out.push(b'<');
            match item {
                Item::Dollar => out.push(b'$'),
                Item::NewLine => out.push(b'/'),
                Item::Tag(t) => {
                    out.extend_from_slice(&t.name);
                    out.extend_from_slice(if t.by_value { b"#" } else { b"" });
                    out.extend_from_slice(if t.as_list { b"@" } else { b"" });
                    if let Some(expr) = &t.expr {
                        out.push(b';');
                        out.extend_from_slice(expr);
                    }
                }
            }
            out.push(b'>');
            line = rest;
        }
        out.extend_from_slice(line);
        out.into()
    }

    #[test]
    fn parse() {
        let cases = [
            (r#"$make x"#, r#"<make> x"#),
            (r#"a $$b $/ ${$}c ${ / }d"#, r#"a <$>b </> <$>c </>d"#),
            (r#"$a-b- c"#, r#"<a-b>- c"#),
            (r#"$-"#, r#"$-"#),
            (r#"${ make }"#, r#"<make>"#),
            (r#"${make"#, r#"<make>"#),
            (r#"${a:b:c#@}"#, r#"<a:b:c#@>"#),
            (r#"$a:b:"#, r#"<a:b>:"#),
            (r#"$a#b"#, r#"<a#>b"#),
            (r#"${a@#;s/x/y/}z"#, r#"<a#@;s/x/y/>z"#),
            (r#"${a;}"#, r#"<a;tr(/\\?*:|"<>\0)()d>"#),
            (r#"${a ; if ($_) { $_ = {a=>1}->{a} } }."#, r#"<a;if ($_) { $_ = {a=>1}->{a}}>."#),
            (r#"${a;{{x}"#, r#"<a;{{x>"#),
            (r#"${a;x } y}"#, r#"<a;x> y}"#),
            (r#"${a#;tr/a//d } b"#, r#"<a#;tr/a//d> b"#),
            (r#"$x@y"#, r#"<x>@y"#),
            (r#"${a b}"#, r#"<a> b}"#),
            ("$a\n${b;\n x \n}", "<a>\n<b;x>"),
            (r#"$1:2"#, r#"<1:2>"#),
            (r#"$$$a"#, r#"<$><a>"#),
            (r#"${$ }}"#, r#"<$>}"#),
            (r#"x$"#, r#"x$"#),
            (r#"${a@;$_=join("}",1)}"#, r#"<a@;$_=join(">",1)}"#),
        ];
        for (line, expected) in cases {
            assert_eq!(parsed(line.as_bytes()), expected, "{line}");
        }
    }

    #[test]
    fn dollar_symbols() {
        let mut et = ExifTool::new();
        // ("$$self" is kept for Perl code, unless the result ends with "$" already)
        for (s, expected) in [
            ("$$self{a}", "$$self{a}"),
            ("$$$$self{a}", "$$self{a}"),
            ("$$ x$$self{a}", "$ x$self{a}"),
            ("$$$/$$self{a}", "$\n$self{a}"),
            ("a$$self", "a$$self"),
            ("$$selfie", "$selfie"),
        ] {
            let val = et.insert_tag_values(&s.into(), Some(&[]), Missing::Empty, None, None);
            assert_eq!(val.unwrap_or_default(), expected, "{s}");
        }
    }

    /// Results of ExifTool for these expressions. Evaluated strings use the same `$_`, and functions
    /// of a configuration file find the current object in `$advFmtSelf`.
    #[test]
    fn code_in_expressions() {
        let mut et = ExifTool::new();
        let src = b"sub Own { my $et = $Image::ExifTool::advFmtSelf; return ref($et) . '-' . $et->Options('Lang') } 1;";
        crate::engine::config::run(&mut et, "test.config", src).unwrap();
        for (expr, expected) in [
            (r#"$_ = eval "lc \$_""#, "abc"),
            (r#"$_ = eval { "$_$_" }"#, "ABCABC"),
            (r#"eval q($_ = "x$_")"#, "xABC"),
            ("$_ = Own()", "Image::ExifTool-en"),
        ] {
            let val = et.format_value(&expr.into(), "ABC".into(), vec!["ABC".into()], &"Make".into(), false);
            assert_eq!(val.unwrap_or_default(), expected, "{expr}");
        }
        assert!(!symtab::glob(b"Image::ExifTool::advFmtSelf").get().is_defined());
    }

    #[test]
    fn document_groups() {
        let cases = [
            ("main:x", Some("0"), true),
            ("doc3:x", Some("3"), true),
            ("ifd0:doc3:x", Some("3"), true),
            ("doc3-2:x", Some("3-2"), false),
            ("doc:x", None, false),
            ("x", None, false),
            ("xdoc3:x", None, false),
            ("3doc4:x", None, false),
            ("doc3", None, false),
            ("0main:x", None, false),
            ("-doc3:x", Some("3"), true),
            ("doc03:x", Some("03"), true),
            ("doc3-:x", None, false),
            ("a-main:x", Some("0"), true),
            ("main-a:x", None, false),
            ("doc3-4-5:exif:x", Some("3-4-5"), false),
            ("doc0:x", Some("0"), true),
        ];
        for (tag, number, has) in cases {
            assert_eq!(doc_number(tag.as_bytes()), number.map(PStr::from), "{tag}");
            assert_eq!(has_doc(tag.as_bytes()), has, "{tag}");
        }
    }

    #[test]
    fn all_groups() {
        let cases = [
            ("a:all:b", Some("a:b")),
            ("all", Some("")),
            ("*:x", Some("x")),
            ("ALL:all", Some("all")),
            ("xall:all", Some("xall")),
            ("b:*", Some("b")),
            ("allx", None),
            ("a:b", None),
        ];
        for (groups, expected) in cases {
            assert_eq!(strip_all_group(groups.as_bytes()), expected.map(PStr::from), "{groups}");
        }
    }
}
