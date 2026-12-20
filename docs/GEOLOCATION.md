# Making a database of cities

exifx knows the names and positions of about 120,000 cities and other places. With `-api geolocation` it shows the city for the
position in a file, and `-geolocate` writes it (see the [description](https://exiftool.org/geolocation.html)
of ExifTool). The database has all cities with at least 2000 people.

`build_geolocation` makes another database: with smaller places or newer data, with fewer countries, or with
other kinds of places, such as mountains and lakes. It is the program with this name that comes with ExifTool,
rewritten in Rust like the rest of exifx. It has the same options, prints the same messages, and writes the same
files byte by byte (only the date in the second line is that of the day).

## Usage

1.  Get these files from <https://download.geonames.org/export/dump/>, and put them into one directory:

    | File | |
    |---|---|
    | `allCountries.txt` | The places. The smaller files `cities500.txt`, `cities1000.txt` and so on, or the one of a country, such as `CA.txt`, can be used instead of it. |
    | `countryInfo.txt` | Names of the countries |
    | `admin1CodesASCII.txt` | Names of the regions |
    | `admin2Codes.txt` | Names of the subregions |
    | `featureCodes_en.txt` | Optional: descriptions of the types of places. With others, such as `featureCodes_ru.txt`, they are translated. |
    | `alternateNamesV2.txt` | Optional: other names, and names in other languages |

2.  Run the program. For example, for all places with at least 500 people:

    ```sh
    build_geolocation -v -p 500 geonames
    ```

    The files are in the new directory `geonames/Geolocation_out`: `Geolocation.dat` with the places,
    `AltNames.dat` with their other names, and `GeoLang` with a file of translations for each language.

3.  Use the database, with an option or for all commands with a line in the [configuration
    file](../config_files/example.config). It can also be used with ExifTool.

    ```sh
    exifx -api geodir=geonames/Geolocation_out -api geolocation "-geolocation*" photo.jpg
    ```

    ```perl
    $Image::ExifTool::Geolocation::geoDir = '/path/to/Geolocation_out';
    ```

    `exifx -api geodir=geonames/Geolocation_out -listgeo` shows all places.

`cargo install` installs `build_geolocation` together with `exifx`. In a copy of the source,
`cargo run --release --bin build_geolocation -- ARGUMENTS` runs it.

## Options

`build_geolocation [OPTIONS] [DBFILE]...`

`DBFILE` is a file with places, or a directory that has `allCountries.txt` (default: the current directory). If there
are several, their places are put together. The other files must be in the directory of the first one.

The options `-p`, `-c` and `-cp` are for the next `DBFILE`, and can be used more than once. They have the form
`VALUE`, or `PLACES=VALUE` for some countries only. `PLACES` is a list of country codes such as `CA,US`.

| Option | |
|---|---|
| `-p POP` | Leave out places with fewer people (default: 2000) |
| `-c CODES` | Types of places that are always kept, without regard to the population (default: `PPLA,PPLA2`, the capitals of regions and subregions). The [codes](https://www.geonames.org/export/codes.html) are separated by commas. `+LK` adds a code to the default ones, and `-PPLA2` removes it. |
| `-cp CODES` | Types of places that are kept if they have enough people. The default has all types of cities and towns: `PPL,PPLA,PPLA2,PPLA3,PPLA4,PPLA5,PPLC,PPLCH,PPLF,PPLG,PPLH,PPLL,PPLQ,PPLR,PPLS,PPLW,PPLX,STLMT` |
| `-l LANGUAGES` | Languages to read from `alternateNamesV2.txt`, such as `de,fr`, or `-de` for all but this one (default: all that ExifTool supports). With `-l ""` there are no translations and no other names. |
| `-o DIR` | Directory for the new files (default: `Geolocation_out` in the directory of the first `DBFILE`) |
| `-ver VERSION` | Version of the database: 1.03 (default), or 1.02 for versions of ExifTool before the tag `GeolocationFeatureType` was added |
| `-v` | Show the settings and what is found |
| `-h` | Show the help |

For example, this database has all cities, towns and lakes in Switzerland and Austria, and cities with at least 100,000
people everywhere else:

```sh
build_geolocation -p 100000 -p CH,AT=0 -c CH,AT=+LK -c "" geonames
```

## Limits

A database can have up to 256 countries, 4095 regions, 65,535 subregions, 510 time zones and 64 types of places.
There is an error if there are more. Only types of places for which there is no more room are stored as "Other".
Version 1.02 has fixed types, and up to 32,767 subregions; version 1.03 is used if this isn't enough. The population
is rounded to two digits, and the position to about 40 meters.

Some things are different from what the help says. exifx does the same as ExifTool, so that the databases don't differ:

- `-p`, `-c` and `-cp` also accept regions, with their name or their code in `admin1CodesASCII.txt`, such as
  `-p CA.Ontario=100`. But this has no effect: the places in Ontario are selected like all others.
- `-l -de,fr` removes only the first language of the list.
- `-o` is the directory of the files itself. No directory with the name `Geolocation_out` is created in it.
