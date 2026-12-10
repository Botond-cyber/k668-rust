//! The only `unsafe` code in the crate: hidraw feature-report ioctls and `poll(2)`.
#![allow(unsafe_code)]

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::time::Duration;

/// `_IOC(dir, type, nr, size)` from `<asm-generic/ioctl.h>`.
const fn ioc(dir: u64, ty: u8, nr: u8, size: usize) -> u64 {
    (dir << 30) | ((size as u64) << 16) | ((ty as u64) << 8) | nr as u64
}

const IOC_READ_WRITE: u64 = 3;
const HIDIOCSFEATURE: u8 = 0x06;
const HIDIOCGFEATURE: u8 = 0x07;

fn feature_ioctl(f: &File, nr: u8, buf: &mut [u8]) -> io::Result<usize> {
    let req = ioc(IOC_READ_WRITE, b'H', nr, buf.len());
    // SAFETY: HIDIOCSFEATURE/HIDIOCGFEATURE(len) read and write at most `len` bytes of `buf`,
    // and `buf` is a valid, exclusively borrowed buffer of exactly that length.
    let r = unsafe { libc::ioctl(f.as_raw_fd(), req as _, buf.as_mut_ptr()) };
    usize::try_from(r).map_err(|_| io::Error::last_os_error())
}

/// Send a feature report. `buf[0]` is the report ID.
pub(crate) fn set_feature(f: &File, buf: &mut [u8]) -> io::Result<()> {
    feature_ioctl(f, HIDIOCSFEATURE, buf).map(drop)
}

/// Read a feature report into `buf` (`buf[0]` must hold the report ID). Returns the number of bytes read.
pub(crate) fn get_feature(f: &File, buf: &mut [u8]) -> io::Result<usize> {
    feature_ioctl(f, HIDIOCGFEATURE, buf)
}

/// Outcome of [`poll_readable`].
pub(crate) enum Poll {
    Readable,
    Timeout,
    Hangup,
}

/// Wait until `f` is readable, for at most `timeout`. `EINTR` counts as a timeout.
pub(crate) fn poll_readable(f: &File, timeout: Duration) -> io::Result<Poll> {
    let mut pfd = libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    let ms = libc::c_int::try_from(timeout.as_millis()).unwrap_or(libc::c_int::MAX);
    // SAFETY: `pfd` is one valid, exclusively borrowed `pollfd`, and nfds is 1.
    let r = unsafe { libc::poll(&mut pfd, 1, ms) };
    if r < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted { Ok(Poll::Timeout) } else { Err(e) };
    }
    if r == 0 {
        return Ok(Poll::Timeout);
    }
    if pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
        return Ok(Poll::Hangup);
    }
    Ok(Poll::Readable)
}
