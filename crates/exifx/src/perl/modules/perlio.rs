// SPDX-License-Identifier: GPL-3.0-or-later
//! Functions for the layers of file handles, which always exist.

use crate::pcat;
use crate::perl::interp::result;
use crate::perl::{layers, Sv};

library! {
    "PerlIO::get_layers" ("...") |it, a, _| {
        if a.len() % 2 == 0 {
            return Err(it.usage("PerlIO::get_layers", "filehandle[,args]"));
        }
        let (mut is_input, mut has_details) = (true, false);
        for pair in a[1..].chunks(2) {
            let (name, value) = (it.pv(&pair[0])?, pair[1].truthy());
            match &name[..] {
                b"input" => is_input = value,
                b"output" => is_input = !value,
                b"details" => has_details = value,
                _ => return Err(it.error(pcat!["get_layers: unknown argument '", name, "'"])),
            }
        }
        let h = it.file_or_none(&a[0]);
        let stream = h.and_then(|h| if is_input { h.stream() } else { h.output() });
        let mut list = Vec::new();
        for layer in stream.map(|s| s.describe_layers()).unwrap_or_default() {
            let name = layer.name;
            if has_details {
                list.extend([name.into(), layer.argument.into(), Sv::Int(layer.flags)]);
                continue;
            }
            list.push(match layer.argument {
                Some(argument) => pcat![name, "(", argument, ")"].into(),
                None => name.into(),
            });
            if layer.is_text {
                list.push("utf8".into());
            }
        }
        result::list(list)
    };
    "PerlIO::Layer::find" ("class, name, load = 0") |it, a, _| {
        let name = it.pv(&a[1])?;
        result::value(if layers::is_known(&name) { Sv::Int(1) } else { Sv::Undef })
    };
    "PerlIO::Layer::NoWarnings" ("class, ...") |_, _, _| result::list(Vec::new());
}
