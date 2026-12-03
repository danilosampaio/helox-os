//! Terminals: a shell on the far side of a pseudo-terminal, whose near side the desktop reads and writes.

use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::{env, ptr};

pub struct Terminal {
    /// The near side: what is written here the shell reads, and what the shell prints is read here.
    pub master: File,
    pub child: Child,
}

fn window_size(cols: u16, rows: u16) -> libc::winsize {
    libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 }
}

pub fn open(cols: u16, rows: u16) -> io::Result<Terminal> {
    let size = window_size(cols, rows);
    let (mut master, mut slave) = (0, 0);
    // SAFETY: the two integers and the size are valid for the call; the name and the terminal modes are not asked for.
    if unsafe { libc::openpty(&mut master, &mut slave, ptr::null_mut(), ptr::null(), &size) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openpty has just handed these two descriptors to us, and nothing else owns them.
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    // The shell must not inherit the near side.
    // SAFETY: a plain flag change on a descriptor we own.
    unsafe { libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };

    let shell = env::var("SHELL").ok().filter(|shell| !shell.is_empty()).unwrap_or_else(|| "/bin/sh".into());
    let mut command = Command::new(shell);
    command
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave))
        .env("TERM", "xterm-256color");
    if let Ok(home) = env::var("HOME") {
        command.current_dir(home);
    }
    // SAFETY: between fork and exec only async-signal-safe calls are made (setsid, ioctl, getpid, tcsetpgrp).
    unsafe {
        command.pre_exec(|| {
            // A session of its own, with the terminal as its controlling one: what makes Ctrl+C and job control work.
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            // Redox has no controlling terminals yet, and its own login terminal leaves this call out: made
            // there, Ctrl+C no longer reached the command in the foreground.
            #[cfg(not(target_os = "redox"))]
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            // A new pseudo-terminal on Redox starts with no foreground group at all: the shell is named as
            // that group here, or it finds itself "in the background" and gives up job control. Elsewhere
            // this only repeats what is already so.
            if libc::tcsetpgrp(0, libc::getpid()) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = command.spawn()?;
    Ok(Terminal { master: File::from(master), child })
}

pub fn resize(master: &File, cols: u16, rows: u16) -> io::Result<()> {
    let size = window_size(cols, rows);
    // SAFETY: the descriptor is open and the size is valid for the call.
    if unsafe { libc::ioctl(master.as_raw_fd(), libc::TIOCSWINSZ as _, &size) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Hangs the terminal up: the shell and what runs in it are told to end.
pub fn hang_up(child: &Child) {
    // SAFETY: a signal to a process we started; if it is already gone the call fails harmlessly.
    unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGHUP) };
}
