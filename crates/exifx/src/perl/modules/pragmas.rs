// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions of Perl itself that its library uses: `XSLoader`, `Internals`, `mro`, `re`...

use super::text;
use crate::perl::interp::{result, Interp, Out, Want, R};
use crate::perl::{io, objects, symtab, Sv};

library! {
    // `${^LAST_FH}`: the handle that was read last, for the messages of this module
    "Carp::LAST_FH" ("") |_, _, _| {
        result::value(Sv::new_ref(io::last_read_handle().map_or(Sv::Undef, |g| g.reference())))
    };

    // (only constants can't be changed, and nothing can change that)
    "Internals::SvREADONLY" ("ref, flag = 0") |_, _, _| result::boolean(false);
    "Internals::SvREFCNT" ("ref, count = 0") |_, _, _| result::value(1);
    "Internals::hv_clear_placeholders" ("hv") |_, _, _| result::list(Vec::new());

    "re::is_regexp" ("sv") |_, a, _| result::boolean(matches!(a[0], Sv::Regex(_)));
    "re::regexp_pattern" ("sv") |_, a, want| {
        let Sv::Regex(_) = &a[0] else {
            return if want == Want::List { result::list(Vec::new()) } else { result::boolean(false) };
        };
        // "(?^i:pattern)"
        let whole = a[0].to_pstr();
        if want != Want::List {
            return result::value(whole);
        }
        let (flags, pattern) = match whole.iter().position(|&c| c == b':') {
            Some(i) => (&whole[3.min(i)..i], &whole[i + 1..whole.len() - 1]),
            None => (&[][..], &whole[..]),
        };
        result::list(vec![Sv::Str(pattern.into()), Sv::Str(flags.into())])
    };

    "mro::get_linear_isa" ("classname, type = \"\"") |_, a, _| {
        let classes = objects::linear_isa(&text(a, 0));
        result::value(Sv::list(classes.into_iter().map(Sv::Str).collect()))
    };
    "mro::get_mro" ("classname") |_, _, _| result::value("dfs");
    "mro::set_mro" ("classname, type") |_, _, _| result::list(Vec::new());
    "mro::is_universal" ("classname") |_, a, _| result::boolean(text(a, 0) == "UNIVERSAL");
    "mro::method_changed_in" ("classname") |_, _, _| result::list(Vec::new());
    "mro::invalidate_all_method_caches" ("") |_, _, _| result::list(Vec::new());
    "mro::get_pkg_gen" ("classname") |_, a, _| {
        result::value(i64::from(!symtab::package_symbols(&text(a, 0).to_text()).is_empty()))
    };

    "attributes::reftype" ("rv") |_, a, _| {
        result::value(if a[0].is_ref() { objects::base_type(&a[0]).into() } else { Sv::Undef })
    };
    "attributes::_fetch_attrs" ("rv") |_, _, _| result::list(Vec::new());
    "attributes::_guess_stash" ("rv") |_, _, _| result::value(Sv::Undef);
    "attributes::_modify_attrs" ("rv, ...") |_, a, _| result::list(a.split_off(1));

    "XSLoader::load" ("...") |it, a, want| load(it, a, want);
    "XSLoader::bootstrap_inherit" ("...") |it, a, want| load(it, a, want);
    "DynaLoader::bootstrap" ("...") |it, a, want| load(it, a, want);
    "DynaLoader::bootstrap_inherit" ("...") |it, a, want| load(it, a, want);
}

/// `XSLoader::load($module, $version)`: make the functions of a module available that are written in Rust. Without
/// arguments, the module is the package of the caller.
fn load(it: &mut Interp, args: &mut [Sv], _: Want) -> R<Out> {
    let module = if args.is_empty() { it.calling_package().to_string() } else { text(args, 0).to_text().into_owned() };
    if module == "PerlIO::encoding" {
        it.require(&"Encode.pm".into())?;
    }
    if super::load_native(&module) || super::encode::boot(it, &module)? {
        return result::value(1);
    }
    let inc = symtab::glob(b"main::INC").array();
    let dirs = Sv::join(" ", inc.borrow().iter());
    Err(it.error(format!("Can't locate loadable object for module {module} in @INC (@INC contains: {dirs})")))
}
