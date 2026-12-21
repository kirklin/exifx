// SPDX-License-Identifier: GPL-3.0-or-later
//! Constants of `POSIX` whose values are different on other systems. A name without a value is known to Perl, but this
//! system hasn't defined it.

/// `None` for constants that the system doesn't have.
type Constant = (&'static str, Option<i64>);

/// The values from the `libc` crate, which Windows doesn't have.
macro_rules! constants {
    ($($name:ident)*) => {
        #[cfg(unix)]
        const UNIX: &[Constant] = &[$((stringify!($name), Some(libc::$name as i64))),*];
        #[cfg(not(unix))]
        const UNIX: &[Constant] = &[$((stringify!($name), None)),*];
    };
}

constants! {
    B0 B110 B1200 B134 B150 B1800 B19200 B200 B2400 B300 B38400 B4800 B50 B600 B75 B9600 BRKINT BUS_ADRALN
    BUS_ADRERR BUS_OBJERR CLD_CONTINUED CLD_DUMPED CLD_EXITED CLD_KILLED CLD_STOPPED CLD_TRAPPED CLOCAL CREAD CS5
    CS6 CS7 CS8 CSIZE CSTOPB EAI_AGAIN EAI_BADFLAGS EAI_FAIL EAI_FAMILY EAI_MEMORY EAI_NONAME EAI_OVERFLOW
    EAI_SERVICE EAI_SOCKTYPE EAI_SYSTEM ECHO ECHOE ECHOK ECHONL FILENAME_MAX HUPCL ICANON ICRNL IEXTEN IGNBRK IGNCR
    IGNPAR INLCR INPCK ISIG ISTRIP IXOFF IXON LC_ALL LC_COLLATE LC_CTYPE LC_MESSAGES LC_MONETARY LC_NUMERIC LC_TIME
    MSG_CTRUNC MSG_DONTROUTE MSG_EOR MSG_OOB MSG_PEEK MSG_TRUNC MSG_WAITALL NCCS NOFLSH OPOST PARENB PARMRK PARODD
    PATH_MAX PIPE_BUF PRIO_PGRP PRIO_PROCESS PRIO_USER SA_NOCLDSTOP SA_NOCLDWAIT SA_NODEFER SA_ONSTACK SA_RESETHAND
    SA_RESTART SA_SIGINFO SIGABRT SIGALRM SIGBUS SIGCHLD SIGCONT SIGFPE SIGHUP SIGILL SIGINT SIGKILL SIGPIPE SIGPROF
    SIGQUIT SIGSEGV SIGSTOP SIGSYS SIGTERM SIGTRAP SIGTSTP SIGTTIN SIGTTOU SIGURG SIGUSR1 SIGUSR2 SIGVTALRM SIGXCPU
    SIGXFSZ SIG_BLOCK SIG_DFL SIG_ERR SIG_IGN SIG_SETMASK SIG_UNBLOCK TCIFLUSH TCIOFF TCIOFLUSH TCION TCOFLUSH
    TCOOFF TCOON TCSADRAIN TCSAFLUSH TCSANOW TMP_MAX TOSTOP VEOF VEOL VERASE VINTR VKILL VMIN VQUIT VSTART VSTOP
    VSUSP VTIME WNOHANG WUNTRACED _PC_CHOWN_RESTRICTED _PC_LINK_MAX _PC_MAX_CANON _PC_MAX_INPUT _PC_NAME_MAX
    _PC_NO_TRUNC _PC_PATH_MAX _PC_PIPE_BUF _PC_VDISABLE _POSIX_VDISABLE _SC_ARG_MAX _SC_CHILD_MAX _SC_CLK_TCK
    _SC_JOB_CONTROL _SC_NGROUPS_MAX _SC_OPEN_MAX _SC_PAGESIZE _SC_SAVED_IDS _SC_STREAM_MAX _SC_TZNAME_MAX
    _SC_VERSION
}

/// The same on macOS and Linux. (These aren't in the `libc` crate.)
#[cfg(unix)]
const COMMON: &[(&str, i64)] = &[
    ("MB_CUR_MAX", 1), ("NAME_MAX", 255), ("POLL_ERR", 4), ("POLL_HUP", 6), ("POLL_IN", 1), ("POLL_MSG", 3),
    ("POLL_OUT", 2), ("POLL_PRI", 5), ("SEGV_ACCERR", 2), ("SEGV_MAPERR", 1), ("TRAP_BRKPT", 1), ("TRAP_TRACE", 2),
    ("_POSIX_ARG_MAX", 4096), ("_POSIX_CHILD_MAX", 25), ("_POSIX_JOB_CONTROL", 1), ("_POSIX_LINK_MAX", 8),
    ("_POSIX_MAX_CANON", 255), ("_POSIX_MAX_INPUT", 255), ("_POSIX_NAME_MAX", 14), ("_POSIX_NGROUPS_MAX", 8),
    ("_POSIX_OPEN_MAX", 20), ("_POSIX_PATH_MAX", 256), ("_POSIX_PIPE_BUF", 512), ("_POSIX_SAVED_IDS", 1),
    ("_POSIX_SSIZE_MAX", 32767), ("_POSIX_STREAM_MAX", 8), ("_POSIX_TZNAME_MAX", 6),
];

#[cfg(target_os = "macos")]
const SYSTEM: &[(&str, i64)] = &[
    ("ARG_MAX", 1_048_576), ("CHILD_MAX", 266), ("EPROCLIM", 67), ("FPE_FLTDIV", 1), ("FPE_FLTINV", 5),
    ("FPE_FLTOVF", 2), ("FPE_FLTRES", 4), ("FPE_FLTSUB", 6), ("FPE_FLTUND", 3), ("FPE_INTDIV", 7), ("FPE_INTOVF", 8),
    ("FP_ILOGB0", i32::MIN as i64), ("FP_ILOGBNAN", i32::MIN as i64), ("FP_INFINITE", 2), ("FP_NAN", 1),
    ("FP_NORMAL", 4), ("FP_SUBNORMAL", 5), ("FP_ZERO", 3), ("ILL_BADSTK", 8), ("ILL_COPROC", 7), ("ILL_ILLADR", 5),
    ("ILL_ILLOPC", 1), ("ILL_ILLOPN", 4), ("ILL_ILLTRP", 2), ("ILL_PRVOPC", 3), ("ILL_PRVREG", 6), ("LINK_MAX", 32767),
    ("L_ctermid", 1024), ("MAX_CANON", 1024), ("MAX_INPUT", 1024), ("MB_LEN_MAX", 6), ("NGROUPS_MAX", 16),
    ("OPEN_MAX", 10240), ("SI_ASYNCIO", 65540), ("SI_MESGQ", 65541), ("SI_QUEUE", 65538), ("SI_TIMER", 65539),
    ("SI_USER", 65537), ("_POSIX_CHOWN_RESTRICTED", 200_112), ("_POSIX_NO_TRUNC", 200_112),
    ("_POSIX_VERSION", 200_112),
];

#[cfg(all(unix, not(target_os = "macos")))]
const SYSTEM: &[(&str, i64)] = &[
    ("ERESTART", 85), ("FPE_FLTDIV", 3), ("FPE_FLTINV", 7), ("FPE_FLTOVF", 4), ("FPE_FLTRES", 6), ("FPE_FLTSUB", 8),
    ("FPE_FLTUND", 5), ("FPE_INTDIV", 1), ("FPE_INTOVF", 2), ("FP_ILOGB0", i32::MIN as i64),
    ("FP_ILOGBNAN", i32::MIN as i64), ("FP_INFINITE", 1), ("FP_NAN", 0), ("FP_NORMAL", 4), ("FP_SUBNORMAL", 3),
    ("FP_ZERO", 2), ("ILL_BADSTK", 8), ("ILL_COPROC", 7), ("ILL_ILLADR", 3), ("ILL_ILLOPC", 1), ("ILL_ILLOPN", 2),
    ("ILL_ILLTRP", 4), ("ILL_PRVOPC", 5), ("ILL_PRVREG", 6), ("LC_ADDRESS", 9), ("LC_IDENTIFICATION", 12),
    ("LC_MEASUREMENT", 11), ("LC_PAPER", 7), ("LC_TELEPHONE", 10), ("LINK_MAX", 127), ("L_ctermid", 9),
    ("MAX_CANON", 255), ("MAX_INPUT", 255), ("MB_LEN_MAX", 16), ("NGROUPS_MAX", 65536), ("SIGPOLL", 29),
    ("SIGRTMAX", 64), ("SIGRTMIN", 34), ("SI_ASYNCIO", -4), ("SI_MESGQ", -3), ("SI_QUEUE", -1), ("SI_TIMER", -2),
    ("SI_USER", 0), ("_POSIX_CHOWN_RESTRICTED", 0), ("_POSIX_NO_TRUNC", 1), ("_POSIX_VERSION", 200_809),
];

#[cfg(not(unix))]
const COMMON: &[(&str, i64)] = &[
    ("EAI_AGAIN", 11002), ("EAI_BADFLAGS", 10022), ("EAI_FAIL", 11003), ("EAI_FAMILY", 10047), ("EAI_MEMORY", 8),
    ("EAI_NONAME", 11001), ("EAI_SERVICE", 10109), ("EAI_SOCKTYPE", 10044), ("LC_ALL", 0), ("LC_COLLATE", 1),
    ("LC_CTYPE", 2), ("LC_MONETARY", 3), ("LC_NUMERIC", 4), ("LC_TIME", 5), ("MSG_CTRUNC", 512), ("MSG_DONTROUTE", 4),
    ("MSG_OOB", 1), ("MSG_PEEK", 2), ("MSG_TRUNC", 256), ("MSG_WAITALL", 8), ("PATH_MAX", 260),
];

#[cfg(not(unix))]
const SYSTEM: &[(&str, i64)] = &[
    ("FILENAME_MAX", 260), ("MB_CUR_MAX", 1), ("MB_LEN_MAX", 5), ("SIGABRT", 22), ("SIGFPE", 8), ("SIGILL", 4),
    ("SIGINT", 2), ("SIGSEGV", 11), ("SIGTERM", 15), ("SIG_DFL", 0), ("SIG_ERR", -1), ("SIG_IGN", 1),
    ("TMP_MAX", 32767),
];

/// Rounding modes of the processor: to nearest, down, up and to zero.
const ROUNDING: [i64; 4] =
    if cfg!(target_arch = "aarch64") { [0, 0x80_0000, 0x40_0000, 0xc0_0000] } else { [0, 0x400, 0x800, 0xc00] };

/// The type `long double` of C.
const LONG_DOUBLE: [i64; 6] = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
    [15, 53, 308, 1024, -307, -1021]
} else {
    [18, 64, 4932, 16384, -4931, -16381]
};

/// Names that Perl knows, but that not all systems have.
const RARE: &[&str] = &[
    "ARG_MAX", "CHILD_MAX", "EOTHER", "EPROCLIM", "ERESTART", "LC_ADDRESS", "LC_IDENTIFICATION", "LC_MEASUREMENT",
    "LC_PAPER", "LC_TELEPHONE", "LDBL_EPSILON", "LDBL_MAX", "LDBL_MIN", "OPEN_MAX", "SIGPOLL", "SIGRTMAX", "SIGRTMIN",
    "STREAM_MAX", "TZNAME_MAX",
];

/// All constants that this system has.
pub fn values() -> impl Iterator<Item = (&'static str, i64)> {
    let rounding = ["FE_TONEAREST", "FE_DOWNWARD", "FE_UPWARD", "FE_TOWARDZERO"].into_iter().zip(ROUNDING);
    let names =
        ["LDBL_DIG", "LDBL_MANT_DIG", "LDBL_MAX_10_EXP", "LDBL_MAX_EXP", "LDBL_MIN_10_EXP", "LDBL_MIN_EXP"];
    let own = COMMON.iter().chain(SYSTEM).copied();
    let of_libc = UNIX.iter().filter_map(|(name, v)| v.map(|v| (*name, v)));
    of_libc.chain(own).chain(rounding).chain(names.into_iter().zip(LONG_DOUBLE))
}

/// Does Perl know this name, although this system may not have it?
pub fn is_known(name: &str) -> bool {
    RARE.contains(&name) || UNIX.iter().any(|(n, _)| *n == name)
}
