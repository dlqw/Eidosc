//! Direct Linux socket operations return negative errno values, even
//! across a context switch. All descriptors start nonblocking and CLOEXEC.
use super::{Address, Poll};
use crate::standalone::linux::{self, sys};
pub type Socket = i32;
pub type Length = usize;
pub const BAD: i32 = -1;
pub const INPUT: i16 = 1;
pub const OUTPUT: i16 = 4;
pub const V6: u16 = 10;
pub const LEVEL: i32 = 1;
pub const ERROR: i32 = 4;
pub const SEND: i32 = 0x4000; // MSG_NOSIGNAL
pub fn begin() -> bool {
    true
}
pub fn end() {}
pub fn open(family: u16, kind: i32) -> i32 {
    unsafe { sys!(41, 198, family, kind | 0x80800, 0).max(-1) as i32 }
}
pub fn prepare(s: i32) -> bool {
    s >= 0
}
pub fn close(s: i32) -> bool {
    linux::close(s as usize)
}
pub fn poll(p: &mut Poll, ms: i32) -> i32 {
    let mut t = linux::interval(ms as u32);
    unsafe { sys!(271, 73, p as *mut Poll, 1, t.as_mut_ptr(), 0, 8) as i32 }
}
pub fn pending(n: i32) -> bool {
    matches!(n, -11 | -114 | -115)
}
pub fn interrupted(n: i32) -> bool {
    n == -4
}
pub unsafe fn bind(fd: i32, addr: *const Address, len: u32) -> i32 {
    unsafe { sys!(49, 200, fd, addr, len) as i32 }
}
pub unsafe fn listen(fd: i32, n: i32) -> i32 {
    unsafe { sys!(50, 201, fd, n) as i32 }
}
pub unsafe fn connect(fd: i32, p: *const Address, n: u32) -> i32 {
    unsafe { sys!(42, 203, fd, p, n) as i32 }
}
pub unsafe fn accept4(fd: i32, p: *mut Address, n: *mut u32, flags: i32) -> i32 {
    unsafe { sys!(288, 242, fd, p, n, flags) as i32 }
}
pub unsafe fn getsockname(fd: i32, p: *mut Address, n: *mut u32) -> i32 {
    unsafe { sys!(51, 204, fd, p, n) as i32 }
}
pub unsafe fn getsockopt(fd: i32, level: i32, opt: i32, p: *mut i32, n: *mut u32) -> i32 {
    unsafe { sys!(55, 209, fd, level, opt, p, n) as i32 }
}
pub unsafe fn send(fd: i32, p: *const u8, n: usize, flags: i32) -> isize {
    unsafe { sys!(44, 206, fd, p, n, flags, 0, 0) }
}
pub unsafe fn sendto(
    fd: i32,
    p: *const u8,
    n: usize,
    flags: i32,
    a: *const Address,
    len: u32,
) -> isize {
    unsafe { sys!(44, 206, fd, p, n, flags, a, len) }
}
pub unsafe fn recv(fd: i32, p: *mut u8, n: usize, flags: i32) -> isize {
    unsafe { sys!(45, 207, fd, p, n, flags, 0, 0) }
}
pub unsafe fn recvfrom(
    fd: i32,
    p: *mut u8,
    n: usize,
    flags: i32,
    a: *mut Address,
    len: *mut u32,
) -> isize {
    unsafe { sys!(45, 207, fd, p, n, flags, a, len) }
}
