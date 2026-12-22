// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions for the layers of file handles, which always exist.

use crate::perl::interp::{is_layer, names_of_layers, result};
use crate::perl::{io, objects, Sv};

library! {
    "PerlIO::get_layers" ("filehandle, ...") |_, a, _| {
        let h = objects::handle_of(&a[0]).and_then(|g| io::stream(&g)).filter(|h| h.is_open());
        result::list(h.map_or_else(Vec::new, |h| names_of_layers(&h)))
    };
    "PerlIO::Layer::find" ("class, name, load = 0") |it, a, _| {
        let name = it.pv(&a[1])?;
        result::value(if is_layer(&name.to_text()) { Sv::Int(1) } else { Sv::Undef })
    };
    "PerlIO::Layer::NoWarnings" ("class, ...") |_, _, _| result::list(Vec::new());
}
