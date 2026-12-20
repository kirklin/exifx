// SPDX-License-Identifier: GPL-3.0-or-later
//! File formats and metadata types: one module for each ExifTool module that has
//! code. (Modules that only define tag tables have no counterpart here, since the
//! tables are in the static data.)

pub mod aac;
pub mod aes;
pub mod afcp;
pub mod aiff;
pub mod ape;
pub mod app12;
pub mod apple;
pub mod asf;
pub mod audible;
pub mod bigtiff;
pub mod bmp;
pub mod bpg;
pub mod bzz;
pub mod canon;
pub mod canon_custom;
pub mod canon_raw;
pub mod canon_vrd;
pub mod capture_one;
pub mod cbor;
pub mod dicom;
pub mod dji;
pub mod djvu;
pub mod dng;
pub mod dpx;
pub mod dsf;
pub mod dv;
pub mod exe;
pub mod exif;
pub mod fits;
pub mod flac;
pub mod flash;
pub mod flashpix;
pub mod flif;
pub mod flir;
pub mod font;
pub mod foto_station;
pub mod fujifilm;
pub mod garmin;
pub mod geolocation;
pub mod geotag;
pub mod geotiff;
pub mod gif;
pub mod gimp;
pub mod gm;
pub mod google;
pub mod gopro;
pub mod gps;
pub mod h264;
pub mod hp;
pub mod html;
pub mod html_dump;
pub mod icc_profile;
pub mod ico;
pub mod id3;
pub mod import;
pub mod indesign;
pub mod iptc;
pub mod iso;
pub mod itc;
pub mod iwork;
pub mod jpeg;
pub mod jpeg2000;
pub mod jpeg_digest;
pub mod json;
pub mod jvc;
pub mod jxl;
pub mod kandao;
pub mod kodak;
pub mod kyocera_raw;
pub mod leaf;
pub mod lif;
pub mod ligo_gps;
pub mod lnk;
pub mod lytro;
pub mod m2ts;
pub mod mac_os;
pub mod maker_notes;
pub mod matroska;
pub mod microsoft;
pub mod mie;
pub mod miff;
pub mod mini;
pub mod minolta;
pub mod minolta_raw;
pub mod misb;
pub mod moi;
pub mod mpc;
pub mod mpeg;
pub mod mpf;
pub mod mrc;
pub mod mwg;
pub mod mxf;
pub mod nikon;
pub mod nikon_capture;
pub mod nikon_settings;
pub mod ogg;
pub mod olympus;
pub mod ooxml;
pub mod open_exr;
pub mod other;
pub mod palm;
pub mod panasonic;
pub mod panasonic_raw;
pub mod parrot;
pub mod pcap;
pub mod pcx;
pub mod pdf;
pub mod pentax;
pub mod pgf;
pub mod phase_one;
pub mod photo_cd;
pub mod photo_mechanic;
pub mod photoshop;
pub mod pict;
pub mod plist;
pub mod plot;
pub mod plus;
pub mod png;
pub mod postscript;
pub mod ppm;
pub mod print_im;
pub mod protobuf;
pub mod psp;
pub mod qualcomm;
pub mod quicktime;
pub mod quicktime_stream;
pub mod radiance;
pub mod rawzor;
pub mod real;
pub mod red;
pub mod ricoh;
pub mod riff;
pub mod rsrc;
pub mod rtf;
pub mod samsung;
pub mod sanyo;
pub mod scalado;
pub mod seven_z;
pub mod sigma_raw;
pub mod sony;
pub mod sony_idc;
pub mod tag_info_xml;
#[cfg(test)]
mod testing;
pub mod text;
pub mod tnef;
pub mod torrent;
pub mod trailer;
pub mod validate;
pub mod vcard;
pub mod vorbis;
pub mod wavpack;
pub mod wpg;
pub mod wtv;
pub mod xisf;
pub mod xmp;
pub mod xmp2;
pub mod xmp_struct;
pub mod zip;
pub mod zisraw;

/// Functions that can be called by their Perl name.
pub(crate) const SUBS: &[&[crate::engine::registry::SubDef]] = &[
    aac::SUBS,
    aes::SUBS,
    afcp::SUBS,
    aiff::SUBS,
    ape::SUBS,
    app12::SUBS,
    apple::SUBS,
    asf::SUBS,
    audible::SUBS,
    bigtiff::SUBS,
    bmp::SUBS,
    bpg::SUBS,
    bzz::SUBS,
    canon::SUBS,
    canon_custom::SUBS,
    canon_raw::SUBS,
    canon_vrd::SUBS,
    capture_one::SUBS,
    cbor::SUBS,
    dicom::SUBS,
    dji::SUBS,
    djvu::SUBS,
    dng::SUBS,
    dpx::SUBS,
    dsf::SUBS,
    dv::SUBS,
    exe::SUBS,
    exif::SUBS,
    fits::SUBS,
    flac::SUBS,
    flash::SUBS,
    flashpix::SUBS,
    flif::SUBS,
    flir::SUBS,
    font::SUBS,
    foto_station::SUBS,
    fujifilm::SUBS,
    garmin::SUBS,
    geolocation::SUBS,
    geotag::SUBS,
    geotiff::SUBS,
    gif::SUBS,
    gimp::SUBS,
    gm::SUBS,
    google::SUBS,
    gopro::SUBS,
    gps::SUBS,
    h264::SUBS,
    hp::SUBS,
    html::SUBS,
    html_dump::SUBS,
    icc_profile::SUBS,
    ico::SUBS,
    id3::SUBS,
    import::SUBS,
    indesign::SUBS,
    iptc::SUBS,
    iso::SUBS,
    itc::SUBS,
    iwork::SUBS,
    jpeg::SUBS,
    jpeg2000::SUBS,
    jpeg_digest::SUBS,
    json::SUBS,
    jvc::SUBS,
    jxl::SUBS,
    kandao::SUBS,
    kodak::SUBS,
    kyocera_raw::SUBS,
    leaf::SUBS,
    lif::SUBS,
    ligo_gps::SUBS,
    lnk::SUBS,
    lytro::SUBS,
    m2ts::SUBS,
    mac_os::SUBS,
    maker_notes::SUBS,
    matroska::SUBS,
    microsoft::SUBS,
    mie::SUBS,
    miff::SUBS,
    mini::SUBS,
    minolta::SUBS,
    minolta_raw::SUBS,
    misb::SUBS,
    moi::SUBS,
    mpc::SUBS,
    mpeg::SUBS,
    mpf::SUBS,
    mrc::SUBS,
    mwg::SUBS,
    mxf::SUBS,
    nikon::SUBS,
    nikon_capture::SUBS,
    nikon_settings::SUBS,
    ogg::SUBS,
    olympus::SUBS,
    ooxml::SUBS,
    open_exr::SUBS,
    other::SUBS,
    palm::SUBS,
    panasonic::SUBS,
    panasonic_raw::SUBS,
    parrot::SUBS,
    pcap::SUBS,
    pcx::SUBS,
    pdf::SUBS,
    pentax::SUBS,
    pgf::SUBS,
    phase_one::SUBS,
    photo_cd::SUBS,
    photo_mechanic::SUBS,
    photoshop::SUBS,
    pict::SUBS,
    plist::SUBS,
    plot::SUBS,
    plus::SUBS,
    png::SUBS,
    postscript::SUBS,
    ppm::SUBS,
    print_im::SUBS,
    protobuf::SUBS,
    psp::SUBS,
    qualcomm::SUBS,
    quicktime::SUBS,
    quicktime_stream::SUBS,
    radiance::SUBS,
    rawzor::SUBS,
    real::SUBS,
    red::SUBS,
    ricoh::SUBS,
    riff::SUBS,
    rsrc::SUBS,
    rtf::SUBS,
    samsung::SUBS,
    sanyo::SUBS,
    scalado::SUBS,
    seven_z::SUBS,
    sigma_raw::SUBS,
    sony::SUBS,
    sony_idc::SUBS,
    tag_info_xml::SUBS,
    text::SUBS,
    tnef::SUBS,
    torrent::SUBS,
    trailer::SUBS,
    validate::SUBS,
    vcard::SUBS,
    vorbis::SUBS,
    wavpack::SUBS,
    wpg::SUBS,
    wtv::SUBS,
    xisf::SUBS,
    xmp::SUBS,
    xmp2::SUBS,
    xmp_struct::SUBS,
    zip::SUBS,
    zisraw::SUBS,
];
