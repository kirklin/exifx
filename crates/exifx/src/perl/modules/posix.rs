// SPDX-License-Identifier: GPL-3.0-or-later
//! `POSIX`: functions of the C library. (The rest of this module is written in Perl.)

use super::posix_math as math;
use super::{posix_constants, posix_system as system, text};
use crate::perl::interp::{result, Interp, Out, Want, R};
use crate::perl::{time, PStr, Sv};

/// A function of one number.
macro_rules! f1 {
    ($f:expr) => {
        |it, a, _| real(it, &a[0], $f)
    };
}

fn real(it: &mut Interp, x: &Sv, f: impl Fn(f64) -> f64) -> R<Out> {
    result::number(f(it.nv(x)?))
}

/// A function of two numbers.
macro_rules! f2 {
    ($f:expr) => {
        |it, a, _| two(it, a, $f)
    };
}

fn two(it: &mut Interp, a: &[Sv], f: impl Fn(f64, f64) -> f64) -> R<Out> {
    let (x, y) = (it.nv(&a[0])?, it.nv(&a[1])?);
    result::number(f(x, y))
}

/// A comparison of two numbers.
macro_rules! compare {
    ($f:expr) => {
        |it, a, _| comparison(it, a, $f)
    };
}

fn comparison(it: &mut Interp, a: &[Sv], f: impl Fn(&f64, &f64) -> bool) -> R<Out> {
    two(it, a, |x, y| f64::from(u8::from(f(&x, &y))))
}

/// A function of one number whose result is an integer.
macro_rules! to_int {
    ($f:expr) => {
        |it, a, _| integral(it, &a[0], $f)
    };
}

fn integral(it: &mut Interp, x: &Sv, f: impl Fn(f64) -> i64) -> R<Out> {
    result::value(f(it.nv(x)?))
}

/// A part of the status of a process.
macro_rules! status {
    ($f:expr) => {
        |it, a, _| part(it, &a[0], $f)
    };
}

fn part(it: &mut Interp, status: &Sv, f: impl Fn(i64) -> i64) -> R<Out> {
    result::value(f(it.iv(status)?))
}

library! {
    "POSIX::acos" ("x") f1!(f64::acos);
    "POSIX::acosh" ("x") f1!(math::acosh);
    "POSIX::asin" ("x") f1!(f64::asin);
    "POSIX::asinh" ("x") f1!(math::asinh);
    "POSIX::atan" ("x") f1!(f64::atan);
    "POSIX::atanh" ("x") f1!(math::atanh);
    "POSIX::cbrt" ("x") f1!(f64::cbrt);
    "POSIX::ceil" ("x") f1!(f64::ceil);
    "POSIX::cosh" ("x") f1!(f64::cosh);
    "POSIX::erf" ("x") f1!(math::erf);
    "POSIX::erfc" ("x") f1!(math::erfc);
    "POSIX::exp2" ("x") f1!(math::exp2);
    "POSIX::expm1" ("x") f1!(f64::exp_m1);
    "POSIX::floor" ("x") f1!(f64::floor);
    "POSIX::j0" ("x") f1!(math::j0);
    "POSIX::j1" ("x") f1!(math::j1);
    "POSIX::lgamma" ("x") f1!(math::lgamma);
    "POSIX::log10" ("x") f1!(f64::log10);
    "POSIX::log1p" ("x") f1!(f64::ln_1p);
    "POSIX::log2" ("x") f1!(f64::log2);
    "POSIX::logb" ("x") f1!(math::logb);
    "POSIX::nearbyint" ("x") f1!(f64::round_ties_even);
    "POSIX::rint" ("x") f1!(f64::round_ties_even);
    "POSIX::round" ("x") f1!(f64::round);
    "POSIX::sinh" ("x") f1!(f64::sinh);
    "POSIX::tan" ("x") f1!(f64::tan);
    "POSIX::tanh" ("x") f1!(f64::tanh);
    "POSIX::tgamma" ("x") f1!(math::tgamma);
    "POSIX::trunc" ("x") f1!(f64::trunc);
    "POSIX::y0" ("x") f1!(math::y0);
    "POSIX::y1" ("x") f1!(math::y1);

    "POSIX::copysign" ("x, y") f2!(f64::copysign);
    "POSIX::fdim" ("x, y") f2!(|x, y| if x.is_nan() || y.is_nan() { f64::NAN } else if x > y { x - y } else { 0.0 });
    "POSIX::fmax" ("x, y") f2!(f64::max);
    "POSIX::fmin" ("x, y") f2!(f64::min);
    "POSIX::fmod" ("x, y") f2!(|x, y| x % y);
    "POSIX::hypot" ("x, y") f2!(f64::hypot);
    "POSIX::nextafter" ("x, y") f2!(math::nextafter);
    "POSIX::nexttoward" ("x, y") f2!(math::nextafter);
    "POSIX::remainder" ("x, y") f2!(math::remainder);
    "POSIX::isgreater" ("x, y") compare!(f64::gt);
    "POSIX::isgreaterequal" ("x, y") compare!(f64::ge);
    "POSIX::isless" ("x, y") compare!(f64::lt);
    "POSIX::islessequal" ("x, y") compare!(f64::le);
    "POSIX::islessgreater" ("x, y") compare!(|x, y| x.partial_cmp(y).is_some_and(|o| o.is_ne()));
    "POSIX::isunordered" ("x, y") compare!(|x, y| x.is_nan() || y.is_nan());

    "POSIX::fpclassify" ("x") to_int!(math::classify);
    "POSIX::ilogb" ("x") to_int!(math::ilogb);
    "POSIX::isfinite" ("x") to_int!(|x| x.is_finite().into());
    "POSIX::isinf" ("x") to_int!(|x| x.is_infinite().into());
    "POSIX::isnan" ("x") to_int!(|x| x.is_nan().into());
    "POSIX::isnormal" ("x") to_int!(|x| x.is_normal().into());
    "POSIX::issignaling" ("x") to_int!(|x| (x.is_nan() && x.to_bits() >> 51 & 1 == 0).into());
    "POSIX::lrint" ("x") to_int!(|x| x.round_ties_even() as i64);
    "POSIX::lround" ("x") to_int!(|x| x.round() as i64);
    "POSIX::signbit" ("x") to_int!(|x| x.is_sign_negative().into());

    "POSIX::fegetround" ("") |_, _, _| result::value(math::rounding());
    "POSIX::fesetround" ("x") |it, a, _| {
        let mode = it.iv(&a[0])?;
        result::value(math::set_rounding(mode))
    };
    "POSIX::fma" ("x, y, z") |it, a, _| {
        let (x, y, z) = (it.nv(&a[0])?, it.nv(&a[1])?, it.nv(&a[2])?);
        result::number(x.mul_add(y, z))
    };
    "POSIX::frexp" ("x") |it, a, _| {
        let (n, exp) = math::frexp(it.nv(&a[0])?);
        result::list(vec![Sv::Num(n), exp.into()])
    };
    "POSIX::ldexp" ("x, exp") |it, a, _| {
        let (x, exp) = (it.nv(&a[0])?, it.iv(&a[1])? as i32);
        result::number(math::scale(x, exp.into()))
    };
    "POSIX::scalbn" ("x, y") |it, a, _| {
        let (x, exp) = (it.nv(&a[0])?, it.iv(&a[1])? as i32);
        result::number(math::scale(x, exp.into()))
    };
    "POSIX::modf" ("x") |it, a, _| {
        let x = it.nv(&a[0])?;
        let whole = x.trunc();
        let rest = if x.is_infinite() { 0.0 } else { x - whole };
        result::list(vec![Sv::Num(rest.copysign(x)), Sv::Num(whole)])
    };
    "POSIX::remquo" ("x, y") |it, a, _| {
        let (x, y) = (it.nv(&a[0])?, it.nv(&a[1])?);
        let (rest, quotient) = math::remquo(x, y);
        result::list(vec![Sv::Num(rest), quotient.into()])
    };
    "POSIX::jn" ("x, y") |it, a, _| {
        let (n, x) = (it.iv(&a[0])?, it.nv(&a[1])?);
        result::number(math::jn(n as i32, x))
    };
    "POSIX::yn" ("x, y") |it, a, _| {
        let (n, x) = (it.iv(&a[0])?, it.nv(&a[1])?);
        result::number(math::yn(n as i32, x))
    };
    "POSIX::nan" ("payload = 0") |it, a, _| {
        let payload = a.first().map_or(Ok(0.0), |v| it.nv(v))?;
        result::number(f64::from_bits(f64::NAN.to_bits() | payload as u64 & (QUIET - 1)))
    };
    "POSIX::getpayload" ("nv") |it, a, _| {
        let n = it.nv(&a[0])?;
        result::number((n.to_bits() & (QUIET - 1)) as f64)
    };
    "POSIX::setpayload" (Args "nv, payload") |it, a, _| {
        let payload = it.nv(&a[1])? as u64 & (QUIET - 1);
        a[0] = Sv::Num(f64::from_bits(EXPONENT | QUIET | payload));
        Ok(Out::Void)
    };
    "POSIX::setpayloadsig" (Args "nv, payload") |it, a, _| {
        let payload = it.nv(&a[1])? as u64 & (QUIET - 1);
        a[0] = Sv::Num(f64::from_bits(EXPONENT | payload));
        Ok(Out::Void)
    };

    "POSIX::strtol" ("str, base = 0") |it, a, want| integer(it, a, want, true);
    "POSIX::strtoul" ("str, base = 0") |it, a, want| integer(it, a, want, false);
    "POSIX::strtod" ("str") |it, a, want| float(it, a, want);
    "POSIX::strtold" ("str") |it, a, want| float(it, a, want);
    "POSIX::strcoll" ("s1, s2") |it, a, _| {
        let (x, y) = (it.pv(&a[0])?, it.pv(&a[1])?);
        let (x, y) = (until_nul(&x), until_nul(&y));
        // (the difference between the first bytes that aren't the same)
        let at = |s: &[u8], i: usize| i64::from(s.get(i).copied().unwrap_or(0));
        let differs = (0..x.len().max(y.len())).find(|&i| at(x, i) != at(y, i));
        result::value(differs.map_or(0, |i| at(x, i) - at(y, i)))
    };
    "POSIX::strxfrm" ("src") |it, a, _| result::value(it.pv(&a[0])?);
    "POSIX::mblen" ("s, n = ~0") |it, a, _| {
        let s = it.pv(&a[0])?;
        let n = a.get(1).map_or(Ok(i64::MAX), |v| it.iv(v))?;
        result::value(match s.first() {
            None => 0,
            Some(_) if n <= 0 => -1,
            Some(c) => i64::from(*c != 0),
        })
    };
    "POSIX::mbtowc" (Args "pwc, s, n = ~0") |it, a, _| {
        let s = it.pv(&a[1])?;
        let Some(c) = s.first() else { return result::value(0) };
        a[0] = Sv::Int((*c).into());
        result::value(i64::from(*c != 0))
    };
    "POSIX::wctomb" (Args "s, wchar") |it, a, _| {
        let c = it.iv(&a[1])?;
        let Ok(byte) = u8::try_from(c) else { return result::value(-1) };
        a[0] = PStr::from(&[byte][..]).into();
        result::value(1)
    };

    "POSIX::asctime" ("sec, min, hour, mday, mon, year, wday = 0, yday = 0, isdst = -1") |it, a, _| {
        let tm = broken_down(it, a)?;
        result::value(asctime(&tm).map_or(Sv::Undef, Sv::from))
    };
    "POSIX::mktime" ("sec, min, hour, mday, mon, year, wday = 0, yday = 0, isdst = -1") |it, a, _| {
        let tm = broken_down(it, a)?;
        result::value(match system::mktime(&tm) {
            -1 => Sv::Undef,
            0 => PStr::from_static(b"0 but true").into(),
            t => Sv::Int(t),
        })
    };
    "POSIX::strftime" ("fmt, sec, min, hour, mday, mon, year, wday = -1, yday = -1, isdst = -1") |it, a, _| {
        for v in &a[..] {
            it.pv(v)?;
        }
        time::strftime_sv(a).map(|s| Out::Scalar(s.into())).map_err(|e| it.error(e))
    };
    "POSIX::ctime" ("time") |it, a, _| {
        let t = it.iv(&a[0])?;
        result::value(time::localtime(t).to_text() + "\n")
    };
    "POSIX::difftime" ("time1, time2") |it, a, _| {
        // (numbers that are too large become the largest ones)
        let (x, y) = (it.nv(&a[0])? as i64, it.nv(&a[1])? as i64);
        result::number(x as f64 - y as f64)
    };
    "POSIX::tzset" ("") |_, _, _| {
        time::forget_tz();
        Ok(Out::Void)
    };
    "POSIX::tzname" ("") |_, _, _| result::list(system::zone_names().map(Sv::from).to_vec());
    "POSIX::clock" ("") |_, _, _| result::value(system::clock());
    "POSIX::times" ("") |_, _, _| result::list(system::times().map(Sv::Int).to_vec());

    "POSIX::WEXITSTATUS" ("status") status!(|s| s >> 8 & 0xff);
    "POSIX::WIFEXITED" ("status") status!(|s| i64::from(s & 0x7f == 0));
    "POSIX::WIFSIGNALED" ("status") status!(|s| i64::from(s & 0x7f != 0 && s & 0x7f != 0x7f));
    "POSIX::WIFSTOPPED" ("status") status!(|s| i64::from(s & 0xff == 0x7f && s >> 8 != 0x13));
    "POSIX::WSTOPSIG" ("status") status!(|s| s >> 8);
    "POSIX::WTERMSIG" ("status") status!(|s| s & 0x7f);

    "POSIX::_exit" ("status") |it, a, _| {
        let status = it.iv(&a[0])?;
        system::exit_now(status as i32)
    };
    "POSIX::abort" ("") |_, _, _| std::process::abort();
    "POSIX::access" ("filename, mode") |it, a, _| {
        let (name, mode) = (it.pv(&a[0])?, it.iv(&a[1])?);
        result::status(system::access(&name, mode))
    };
    "POSIX::mkfifo" ("filename, mode") |it, a, _| {
        let (name, mode) = (it.pv(&a[0])?, it.iv(&a[1])?);
        result::status(system::mkfifo(&name, mode))
    };
    "POSIX::close" ("fd") |it, a, _| {
        let fd = it.iv(&a[0])?;
        result::status(system::close(fd))
    };
    "POSIX::dup" ("fd") |it, a, _| {
        let fd = it.iv(&a[0])?;
        result::status(system::dup(fd))
    };
    "POSIX::dup2" ("fd1, fd2") |it, a, _| {
        let (from, to) = (it.iv(&a[0])?, it.iv(&a[1])?);
        result::status(system::dup2(from, to))
    };
    "POSIX::open" ("filename, flags = O_RDONLY, mode = 0666") |it, a, _| {
        let name = it.pv(&a[0])?;
        let flags = a.get(1).map_or(Ok(0), |v| it.iv(v))?;
        let mode = a.get(2).map_or(Ok(0o666), |v| it.iv(v))?;
        result::status(system::open(&name, flags, mode))
    };
    "POSIX::pipe" ("") |_, _, _| result::list(system::pipe().map_or_else(Vec::new, |p| p.map(Sv::Int).to_vec()));
    "POSIX::read" (Args "fd, buffer, nbytes") |it, a, _| {
        let (fd, count) = (it.iv(&a[0])?, it.iv(&a[2])?);
        let Some(data) = system::read(fd, count.clamp(0, 1 << 30) as usize) else { return result::status(-1) };
        let n = data.len() as i64;
        a[1] = data.into();
        result::status(n)
    };
    "POSIX::write" ("fd, buffer, nbytes") |it, a, _| {
        let (fd, data, count) = (it.iv(&a[0])?, it.pv(&a[1])?, it.iv(&a[2])?);
        result::status(system::write(fd, &data[..data.len().min(count.max(0) as usize)]))
    };
    "POSIX::lseek" ("fd, offset, whence") |it, a, _| {
        let (fd, offset, whence) = (it.iv(&a[0])?, it.iv(&a[1])?, it.iv(&a[2])?);
        result::status(system::lseek(fd, offset, whence))
    };
    "POSIX::ctermid" ("s = 0") |_, _, _| result::value("/dev/tty");
    "POSIX::cuserid" ("s = 0") |_, _, _| result::value("");
    "POSIX::ttyname" ("fd") |it, a, _| {
        let fd = it.iv(&a[0])?;
        result::value(system::terminal_name(fd).map_or(Sv::Undef, Sv::from))
    };
    "POSIX::getcwd" ("") |_, _, _| result::value(super::system::cwd());
    "POSIX::uname" ("") |_, _, _| result::list(system::uname().map(Sv::from).to_vec());
    "POSIX::nice" ("incr") |it, a, _| {
        let n = it.iv(&a[0])?;
        result::list(system::nice(n).map_or_else(Vec::new, |n| {
            vec![if n == 0 { PStr::from_static(b"0 but true").into() } else { Sv::Int(n) }]
        }))
    };
    "POSIX::pause" ("") |_, _, _| result::status(system::pause());
    "POSIX::sleep" ("seconds") |it, a, _| {
        let seconds = u32::try_from(it.iv(&a[0])?).unwrap_or(0);
        std::thread::sleep(std::time::Duration::from_secs(seconds.into()));
        result::value(0) // (nothing is left)
    };
    "POSIX::setgid" ("gid") |it, a, _| {
        let id = it.iv(&a[0])?;
        result::status(system::set_group(id))
    };
    "POSIX::setuid" ("uid") |it, a, _| {
        let id = it.iv(&a[0])?;
        result::status(system::set_user(id))
    };
    "POSIX::setpgid" ("pid, pgid") |it, a, _| {
        let (process, group) = (it.iv(&a[0])?, it.iv(&a[1])?);
        result::status(system::set_process_group(process, group))
    };
    "POSIX::setsid" ("") |_, _, _| result::status(system::new_session());
    "POSIX::tcgetpgrp" ("fd") |it, a, _| {
        let fd = it.iv(&a[0])?;
        result::value(system::terminal_group(fd))
    };
    "POSIX::lchown" ("uid, gid, path") |it, a, _| {
        let (user, group, path) = (it.iv(&a[0])?, it.iv(&a[1])?, it.pv(&a[2])?);
        result::status(system::change_owner_of_link(&path, user, group))
    };
    "POSIX::sysconf" ("name") |it, a, _| {
        let name = it.iv(&a[0])?;
        result::status(system::sysconf(name))
    };
    "POSIX::pathconf" ("filename, name") |it, a, _| {
        let (file, name) = (it.pv(&a[0])?, it.iv(&a[1])?);
        result::status(system::pathconf(&file, name))
    };
    "POSIX::fpathconf" ("fd, name") |it, a, _| {
        let (fd, name) = (it.iv(&a[0])?, it.iv(&a[1])?);
        result::status(system::fpathconf(fd, name))
    };
    "POSIX::setlocale" ("category, locale = 0") |it, a, _| {
        it.iv(&a[0])?;
        // (only the locale "C" is supported, which all systems have)
        let name = a.get(1).filter(|v| v.is_defined()).map(Sv::to_pstr);
        let is_known = name.is_none_or(|n| n.is_empty() || n == "C" || n == "POSIX");
        result::value(if is_known { Sv::str("C") } else { Sv::Undef })
    };
    "POSIX::localeconv" ("") |_, _, _| {
        result::value(Sv::hash([(PStr::from("decimal_point"), Sv::str("."))].into_iter().collect()))
    };
    "POSIX::constant" ("sv") |it, a, _| {
        let name = text(a, 0);
        // (the position is the one where `AUTOLOAD` was called)
        let position = it.caller_position();
        Err(it.error(if posix_constants::is_known(&name.to_text()) {
            [b"Your vendor has not defined POSIX macro ", &name[..], b", used", &position, b"\n"].concat()
        } else {
            [&name[..], b" is not a valid POSIX macro", &position, b"\n"].concat()
        }))
    };
}

/// The bit of a value that isn't a number that says that it can be used without an error.
const QUIET: u64 = 1 << 51;
const EXPONENT: u64 = 0x7ff << 52;

/// The text up to the first NUL, where a string ends in C.
fn until_nul(s: &[u8]) -> &[u8] {
    &s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())]
}

/// The members of `struct tm`, without the day of the week and of the year.
fn broken_down(it: &mut Interp, a: &[Sv]) -> R<[i64; 9]> {
    let mut tm = [0, 0, 0, 0, 0, 0, 0, 0, -1];
    for (n, v) in tm.iter_mut().zip(a) {
        *n = it.iv(v)?;
    }
    Ok(tm)
}

/// The number, and in list context how many characters are left.
fn number_and_rest(n: Sv, rest: usize, want: Want) -> R<Out> {
    if want == Want::List { result::list(vec![n, rest.into()]) } else { result::value(n) }
}

/// `strtol($text, $base)` and `strtoul`
fn integer(it: &mut Interp, a: &[Sv], want: Want, signed: bool) -> R<Out> {
    let s = it.pv(&a[0])?;
    let base = a.get(1).map_or(Ok(0), |v| it.iv(v))?;
    if base != 0 && !(2..=36).contains(&base) {
        crate::perl::io::set_errno(super::constants::EINVAL);
        return if want == Want::List { result::list(vec![Sv::Undef; 2]) } else { result::value(Sv::Undef) };
    }
    let s = until_nul(&s);
    let (digits, negative, base) = start_of_number(s, base);
    let mut n = 0u128;
    let mut used = 0;
    for &c in digits {
        let Some(d) = (c as char).to_digit(base) else { break };
        n = n.saturating_mul(base.into()).saturating_add(d.into());
        used += 1;
    }
    // (nothing is used if there is no digit, except for the 0 of "0x")
    let rest = if used > 0 {
        digits.len() - used
    } else {
        let before = &s[..s.len() - digits.len()];
        let is_prefix = before.ends_with(b"0x") || before.ends_with(b"0X");
        if is_prefix { digits.len() + 1 } else { s.len() }
    };
    let n = if signed {
        let limit = if negative { 1u128 << 63 } else { i64::MAX as u128 };
        let n = n.min(limit) as i128;
        Sv::Int(if negative { -n } else { n } as i64)
    } else {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        let n = if negative && n != u64::MAX { n.wrapping_neg() } else { n };
        i64::try_from(n).map_or(Sv::Num(n as f64), Sv::Int)
    };
    number_and_rest(n, rest, want)
}

/// The text for the members of `struct tm`, which are used as they are. There is none if it is longer than usual.
fn asctime(tm: &[i64; 9]) -> Option<PStr> {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] =
        ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let [sec, min, hour, mday, mon, year, wday, ..] = tm.map(|n| i64::from(n as i32));
    let name = |names: &[&'static str], i: i64| usize::try_from(i).ok().and_then(|i| names.get(i).copied()).unwrap_or("???");
    let (day, month) = (name(&DAYS, wday), name(&MONTHS, mon));
    // (the sign isn't one of the two digits)
    let two = |n: i64| format!("{}{:02}", if n < 0 { "-" } else { "" }, n.abs());
    let (hour, min, sec) = (two(hour), two(min), two(sec));
    let text = format!("{day} {month}{mday:3} {hour}:{min}:{sec} {:04}\n", year + 1900);
    (text.len() < 26).then(|| text.into())
}

/// The digits of a number after white space, a sign and "0x", whether it is negative, and its base.
fn start_of_number(s: &[u8], base: i64) -> (&[u8], bool, u32) {
    let space = s.iter().take_while(|c| matches!(c, b' ' | 9..=13)).count();
    let mut t = &s[space..];
    let negative = t.first() == Some(&b'-');
    if matches!(t.first(), Some(b'-' | b'+')) {
        t = &t[1..];
    }
    let is_hex = matches!(t, [b'0', b'x' | b'X', ..]);
    match base {
        0 | 16 if is_hex => (&t[2..], negative, 16),
        0 => (t, negative, if t.first() == Some(&b'0') { 8 } else { 10 }),
        n => (t, negative, n as u32),
    }
}

/// `strtod($text)`
fn float(it: &mut Interp, a: &mut [Sv], want: Want) -> R<Out> {
    let s = it.pv(&a[0])?;
    let s = until_nul(&s);
    let (n, used) = math::strtod(s);
    number_and_rest(Sv::Num(n), s.len() - used, want)
}

#[cfg(test)]
mod tests {
    use crate::engine::ExifTool;
    use crate::perl::{symtab, Sv};

    fn run(name: &str, args: &[Sv]) -> String {
        super::super::load_native("POSIX");
        let code = symtab::glob(format!("POSIX::{name}").as_bytes()).code();
        let r = ExifTool::new().call_code_list(&code, &mut args.to_vec());
        let show = |l: Vec<Sv>| l.iter().map(Sv::to_text).collect::<Vec<_>>().join("|");
        r.map_or_else(|e| e.to_text().into_owned(), show)
    }

    /// perl -MPOSIX -e 'print join "|", strtol("0x1fz", 0)'
    #[test]
    fn functions_of_the_c_library() {
        let s = |t: &str| Sv::str(t);
        assert_eq!(run("floor", &[Sv::Num(-1.5)]), "-2");
        assert_eq!(run("floor", &[Sv::Int(1_000_000_000_000_000)]), "1e+15");
        assert_eq!(run("strtol", &[s("0x1fz"), Sv::Int(0)]), "31|1");
        assert_eq!(run("strtol", &[s("0xz"), Sv::Int(16)]), "0|2");
        assert_eq!(run("strtol", &[s("-"), Sv::Int(10)]), "0|1");
        assert_eq!(run("strtol", &[s(" -99999999999999999999 ")]), "-9223372036854775808|1");
        assert_eq!(run("strtoul", &[s("-ff "), Sv::Int(10)]), "0|4");
        assert_eq!(run("strtoul", &[s("-1")]), "1.84467440737096e+19|0");
        assert_eq!(run("strtod", &[s("1.5e3abc")]), "1500|3");
        assert_eq!(run("strtod", &[s(" 0x1fq")]), "31|1");
        assert_eq!(run("lround", &[Sv::Num(-2.5)]), "-3");
        assert_eq!(run("frexp", &[Sv::Int(10)]), "0.625|4");
        assert_eq!(run("modf", &[Sv::Num(-3.25)]), "-0.25|-3");
        assert_eq!(run("strcoll", &[s("a"), s("abc")]), "-98");
        assert!(run("floor", &[]).starts_with("Usage: POSIX::floor(x) at "));
    }
}
