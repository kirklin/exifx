// SPDX-License-Identifier: GPL-3.0-or-later
//! Configuration files: Perl code that sets package variables, which add tags, file types,
//! shortcuts and default options, or change the behaviour of functions. The code is run by
//! the interpreter, so anything that it understands may be used.
//!
//! These variables are read here and passed on to the modules that need them. Others
//! (`%Image::ExifTool::UserDefined::Shortcuts`, `@Image::ExifTool::UserDefined::Geolocation`,
//! `%Image::ExifTool::UserDefined::xmpStruct`) are looked up when they are needed.

use super::{filetype, globals, shortcuts, table, ExifTool};
use crate::perl::eval::{self, package_hash};
use crate::perl::{symtab, HashRef, PStr, Sv};

/// Load a configuration file, and use everything that it defines from now on. If there is an
/// error, what was defined before it is still used, as in Perl.
pub fn load(et: &mut ExifTool, file: &PStr) -> Result<(), PStr> {
    let inc = symtab::glob(b"main::INC").array();
    inc.borrow_mut().insert(0, ".".into()); // look in current directory first
    share_definitions();
    let result = without_warnings(|| eval::load_file(et, file));
    inc.borrow_mut().remove(0);
    use_definitions();
    // (the message ends with the position in ExifTool.pm)
    const FALSE: &str = " did not return a true value";
    result.map(|_| ()).map_err(|msg| match msg.to_text().split_once(FALSE) {
        Some((name, _)) => format!("{name}{FALSE} at Image/ExifTool.pm line 10298.\n").into(),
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
    share_definitions();
    let result = without_warnings(|| eval::run_file(et, name, src));
    use_definitions();
    result.map(|_| ())
}

/// Run a configuration that comes from a pipe. Its variables have to be declared, or have the name of their package.
pub fn run_piped(et: &mut ExifTool, src: &[u8]) -> Result<(), PStr> {
    share_definitions();
    let result = without_warnings(|| eval::run_text(et, src));
    use_definitions();
    result.map(|_| ())
}

/// Run code with `$^W = 0`. (The `exiftool` script sets this variable, but only after the module
/// has read the configuration file.) Functions that are called later may still give warnings.
fn without_warnings<R>(f: impl FnOnce() -> R) -> R {
    let old = symtab::enable_warnings(false);
    let result = f();
    symtab::enable_warnings(old);
    result
}

/// The value of a package variable (`$$name`), undef if it doesn't exist.
pub fn package_scalar(name: &str) -> Sv {
    symtab::find(name.as_bytes()).map(|g| g.get()).unwrap_or_default()
}

/// `$Image::ExifTool::VERSION`: a configuration file changes it if it sets `$VERSION`, since its code belongs
/// to the package of ExifTool.
pub fn version() -> PStr {
    package_scalar("Image::ExifTool::VERSION").defined().map_or_else(|| crate::EXIFTOOL_VERSION.into(), |v| v.to_pstr())
}

/// The elements of a package array (`@$name`), or an empty list if it doesn't exist.
pub fn package_array(name: &str) -> Vec<Sv> {
    symtab::find(name.as_bytes()).map(|g| g.array().borrow().clone()).unwrap_or_default()
}

/// `%Image::ExifTool::userLens`
const USER_LENSES: &[u8] = b"Image::ExifTool::userLens";

/// Add the name of a lens to those of the user.
pub fn add_user_lens(name: PStr) {
    if let Sv::Hash(lenses) = symtab::glob(USER_LENSES).hash() {
        lenses.borrow_mut().insert(name, Sv::Int(1));
    }
}

/// `$Image::ExifTool::userLens{$lens}`: is this one of the user's lenses?
pub fn is_user_lens(name: &PStr) -> bool {
    match symtab::find(USER_LENSES).and_then(|g| g.used_hash()) {
        Some(Sv::Hash(lenses)) => lenses.borrow().get(name).is_some_and(Sv::truthy),
        _ => false,
    }
}

/// Make the definitions of tags available to the code of the configuration file itself. It may load
/// modules, and the first one that has composite tags adds those of the user, too.
fn share_definitions() {
    if let Sv::Hash(tags) = symtab::glob(b"Image::ExifTool::UserDefined").hash() {
        globals::with(|g| g.user_defined = Some(tags));
    }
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
    globals::with(|g| {
        g.user_defined = tags;
        g.user_options = options;
    });
    for lens in package_array("Image::ExifTool::UserDefined::Lenses") {
        add_user_lens(lens.to_pstr());
    }
    table::use_changed_lists();
    // (a program that uses the library has probably created an object before)
    table::update_loaded_tables();
    let types = hash("Image::ExifTool::UserDefined::FileTypes");
    filetype::define_types(&types.map(|t| t.borrow().clone()).unwrap_or_default());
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
        assert!(is_user_lens(&"Lens A".into()) && is_user_lens(&"Lens B".into()) && !is_user_lens(&"x".into()));
        assert_eq!(filetype::get_file_type(b"a.xxx").unwrap(), "JPEG");
        assert_eq!(ExifTool::new().option("CoordFormat").to_text(), "%.6f");
        // (this table was loaded before)
        assert_eq!(crate::engine::lookup::is_writable(&"EXIF:OwnTag".into()), Some(true));
        assert!(table::table("Exif::Main").keys().iter().any(|id| id.to_pstr() == "53248"));
        // definitions before an error are used
        let msg = run(&mut et, "test.config", b"@Image::ExifTool::UserDefined::Lenses = ('x'); die \"stop\\n\";");
        assert_eq!(msg.unwrap_err().to_text(), "stop\n");
        assert!(is_user_lens(&"x".into()));
    }

    /// Tags are added to tables that exist already, which the main table for EXIF always does.
    #[test]
    fn tags_of_loaded_tables() {
        let mut et = ExifTool::new();
        let src = br#"
            %Image::ExifTool::UserDefined = (
                'Image::ExifTool::Exif::Main' => {
                    0xd000 => { Name => 'NewEXIFTag', Writable => 'int16u', WriteGroup => 'IFD0' },
                    0x10f => { Name => 'OtherMake', Writable => 'string' },
                },
            );
        "#;
        run(&mut et, "test.config", src).unwrap();
        let main = table::get_tag_table("Image::ExifTool::Exif::Main").unwrap();
        assert_eq!(main.info(0xd000).unwrap().name(), "NewEXIFTag");
        assert_eq!(main.info(0x10f).unwrap().name(), "OtherMake");
        assert_eq!(main.info(0x110).unwrap().name(), "Model");
        assert_eq!(crate::engine::lookup::is_writable(&"NewEXIFTag".into()), Some(true));
    }

    /// Code can also change the tables and hashes of ExifTool themselves.
    #[test]
    fn changed_tables() {
        // (like the program, which reads the file first)
        let mut et = ExifTool::without_tables();
        let src = br#"
            require Image::ExifTool::Exif;
            my $main = \%Image::ExifTool::Exif::Main;
            $Image::ExifTool::Exif::Main{0x829a}{Name} = 'Seconds';
            $$main{0x10f} = { Name => 'Maker' };
            delete $$main{0x110};
            Image::ExifTool::AddCompositeTags({ Own => { Require => 'Maker', ValueConv => '$val' } });
            $Image::ExifTool::fileTypeLookup{FOO} = ['JPEG', 'Foo picture'];
            $Image::ExifTool::mimeType{FOO} = 'image/foo';
            $Image::ExifTool::noWriteFile{JPEG} = ['FOO'];
            $Image::ExifTool::magicNumber{JPEG} = 'GIF';
        "#;
        run(&mut et, "test.config", src).unwrap();
        let main = table::get_tag_table("Image::ExifTool::Exif::Main").unwrap();
        assert_eq!(main.info(0x829a).unwrap().name(), "Seconds");
        assert!(!main.contains(0x110));
        let maker = main.info(0x10f).unwrap();
        assert_eq!((maker.name(), maker.table().unwrap().groups().name(0)), ("Maker".into(), "EXIF".into()));
        let composite = table::get_tag_table("Image::ExifTool::Composite").unwrap();
        assert!(composite.contains("UserDefined-Own"));
        assert_eq!(filetype::get_file_type(b"a.foo").unwrap(), "JPEG");
        assert_eq!(filetype::get_file_description(b"a.foo"), "Foo picture");
        assert_eq!(filetype::mime_type("FOO").unwrap(), "image/foo");
        assert_eq!((filetype::can_write(b"a.foo"), filetype::can_write(b"a.jpg")), (Some(false), Some(true)));
        assert_eq!(filetype::matches_magic("JPEG", b"GIF89a"), Some(true));
        assert_eq!(filetype::matches_magic("JPEG", b"\xff\xd8\xff"), Some(false));
        assert_eq!(filetype::matches_magic("GIF", b"GIF89a"), Some(true));
    }

    /// The example in the documentation of `AddUserDefinedTags`, and tags with the same ID:
    /// perl -MImage::ExifTool=:Public -e 'print AddUserDefinedTags("Image::ExifTool::PDF::Info", ...)'
    #[test]
    fn tags_added_at_run_time() {
        let mut et = ExifTool::new();
        let src = br#"
            my %tags = (TestTagID1 => { Name => 'TestTagName1' }, TestTagID2 => { Name => 'TestTagName2' });
            our $a = Image::ExifTool::AddUserDefinedTags('Image::ExifTool::PDF::Info', %tags);
            our $b = Image::ExifTool::AddUserDefinedTags('Image::ExifTool::PDF::Info', Title => 'NewTitle', NOTES => 'x');
            our $c = Image::ExifTool::AddUserDefinedTags('Image::ExifTool::Composite', Mine => { ValueConv => '1' });
        "#;
        run(&mut et, "test.config", src).unwrap();
        let count = |name: &str| package_scalar(&format!("Image::ExifTool::{name}")).to_int();
        assert_eq!([count("a"), count("b"), count("c")], [2, 1, 1]);
        let info = table::get_tag_table("Image::ExifTool::PDF::Info").unwrap();
        assert_eq!(info.info("TestTagID2").unwrap().name(), "TestTagName2");
        assert_eq!(info.info("Title").unwrap().name(), "NewTitle");
        let composite = table::get_tag_table("Image::ExifTool::Composite").unwrap();
        assert!(composite.info("Mine").unwrap().is_composite());
        assert!(crate::engine::lookup::tag_exists("TestTagName1"));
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
        assert_eq!(msg.to_text(), format!("{first} did not return a true value at Image/ExifTool.pm line 10298.\n"));
        assert!(is_user_lens(&"c".into()));
        assert_eq!(package_array("main::INC").len(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
