// SPDX-License-Identifier: GPL-3.0-or-later
//! Configuration files: Perl code that sets package variables, which add tags, file types,
//! shortcuts and default options, or change the behaviour of functions. The code is run by
//! the interpreter, so anything that it understands may be used.
//!
//! These variables are read here and passed on to the modules that need them. Others
//! (`%Image::ExifTool::UserDefined::Shortcuts`, `@Image::ExifTool::UserDefined::Geolocation`,
//! `%Image::ExifTool::UserDefined::xmpStruct`) are looked up when they are needed.

use super::{filetype, globals, shortcuts, table, ExifTool};
use crate::perl::eval::{self, package_hash, Vars};
use crate::perl::{symtab, HashRef, PStr, Sv};

/// Load a configuration file, and use everything that it defines from now on. If there is an
/// error, what was defined before it is still used, as in Perl.
pub fn load(et: &mut ExifTool, file: &PStr) -> Result<(), PStr> {
    let inc = symtab::glob(b"main::INC").array();
    inc.borrow_mut().insert(0, ".".into()); // look in current directory first
    let mut vars = Vars::new();
    vars.set("file", file);
    let result = eval::compile_cached(&"require $file".into()).and_then(|code| eval::run(et, &code, &mut vars));
    inc.borrow_mut().remove(0);
    use_definitions();
    // (the message ends with the position in the caller)
    const FALSE: &str = " did not return a true value";
    result.map(|_| ()).map_err(|msg| match msg.to_text().split_once(FALSE) {
        Some((name, _)) => format!("{name}{FALSE}\n").into(),
        None => msg,
    })
}

/// Run the text of a configuration file like [`load`]. `name` is used in messages. (It doesn't
/// have to return a true value.)
///
/// ```
/// let mut et = exifx::ExifTool::new();
/// let config = br"%Image::ExifTool::UserDefined::Shortcuts = (Camera => ['Make', 'Model']);";
/// exifx::engine::config::run(&mut et, "my.config", config).unwrap();
/// ```
pub fn run(et: &mut ExifTool, name: &str, src: &[u8]) -> Result<(), PStr> {
    let result = eval::run_file(et, name, src);
    use_definitions();
    result.map(|_| ())
}

/// The value of a package variable (`$$name`), undef if it doesn't exist.
pub fn package_scalar(name: &str) -> Sv {
    symtab::find(name.as_bytes()).map(|g| g.get()).unwrap_or_default()
}

/// The elements of a package array (`@$name`), or an empty list if it doesn't exist.
pub fn package_array(name: &str) -> Vec<Sv> {
    symtab::find(name.as_bytes()).map(|g| g.array().borrow().clone()).unwrap_or_default()
}

/// Take over the package variables of a configuration file.
fn use_definitions() {
    let hash = |name: &str| -> Option<HashRef> {
        match package_hash(name)? {
            Sv::Hash(h) => Some(h),
            _ => None,
        }
    };
    let tags = hash("Image::ExifTool::UserDefined");
    let options = hash("Image::ExifTool::UserDefined::Options");
    // user-defined lenses (these are names, or parts of them)
    let lenses = package_array("Image::ExifTool::UserDefined::Lenses").iter().map(Sv::to_pstr).collect();
    globals::with(|g| {
        g.user_defined = tags;
        g.user_options = options;
        g.user_lenses = lenses;
    });
    table::update_loaded_tables();
    if let Some(types) = hash("Image::ExifTool::UserDefined::FileTypes") {
        filetype::define_types(&types.borrow());
    }
    // (they are loaded again when they are needed)
    shortcuts::load_user_defined();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn definitions() {
        let mut et = ExifTool::new();
        let src = br#"
            %Image::ExifTool::UserDefined::Options = (CoordFormat => '%.6f', Duplicates => 1);
            @Image::ExifTool::UserDefined::Lenses = ('Lens A', 'Lens B');
            %Image::ExifTool::UserDefined::FileTypes = (XXX => { BaseType => 'JPEG' });
            %Image::ExifTool::UserDefined = (
                'Image::ExifTool::Exif::Main' => { 0xd000 => { Name => 'OwnTag', Writable => 'string' } },
            );
            1;
        "#;
        run(&mut et, "test.config", src).unwrap();
        assert_eq!(globals::with(|g| g.user_lenses.len()), 2);
        assert_eq!(filetype::get_file_type(b"a.xxx").unwrap(), "JPEG");
        assert_eq!(ExifTool::new().option("CoordFormat").to_text(), "%.6f");
        // (this table was loaded before)
        assert_eq!(crate::engine::lookup::is_writable(&"EXIF:OwnTag".into()), Some(true));
        assert!(table::table("Exif::Main").keys().iter().any(|id| id.to_pstr() == "53248"));
        // definitions before an error are used
        let msg = run(&mut et, "test.config", b"@Image::ExifTool::UserDefined::Lenses = ('x'); die \"stop\\n\";");
        assert_eq!(msg.unwrap_err().to_text(), "stop\n");
        assert_eq!(globals::with(|g| g.user_lenses.len()), 1);
    }

    #[test]
    fn files() {
        let mut et = ExifTool::new();
        let dir = std::env::temp_dir().join(format!("exifx-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, src: &str| -> PStr {
            let path = dir.join(name);
            std::fs::write(&path, src).unwrap();
            path.to_str().unwrap().into()
        };
        let second = file("second.config", "@Image::ExifTool::UserDefined::Lenses = ('a', 'b', 'c');");
        let first = file("first.config", &format!("require '{second}'; 0;"));
        // the value of the last statement counts
        let msg = load(&mut et, &first).unwrap_err();
        assert_eq!(msg.to_text(), format!("{first} did not return a true value\n"));
        assert_eq!(globals::with(|g| g.user_lenses.len()), 3);
        assert_eq!(package_array("main::INC").len(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
