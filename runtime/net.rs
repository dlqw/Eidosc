// Socket ABI shared by the evaluator, generated Rust and the no_std runtime.
// Addresses are numeric IPv4/IPv6. All waits use a single monotonic budget.
use core::fmt::{self, Write};
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};
type Result<T> = core::result::Result<T, i32>;
const ADDRESS: i32 = 1;
const OPEN: i32 = 2;
const BIND: i32 = 3;
const LISTEN: i32 = 4;
const CONNECT: i32 = 5;
const ACCEPT: i32 = 6;
const TIMEOUT: i32 = 7;
const CLOCK: i32 = 8;
const READ: i32 = 9;
const WRITE: i32 = 10;
const EOF: i32 = 11;
const LIMIT: i32 = 12;
const LOCAL: i32 = 13;
const CLOSE: i32 = 14;
const WAIT: i32 = 15;

#[cfg(windows)]
mod os {
    pub type Socket = usize;
    pub type Count = i32;
    pub type Length = i32;
    pub const V6: u16 = 23;
    pub const BAD: Socket = usize::MAX;
    pub const SEND: i32 = 0;
    pub const LEVEL: i32 = 0xffff;
    pub const ERROR: i32 = 0x1007;
    pub const INPUT: i16 = 0x100;
    pub const OUTPUT: i16 = 0x10;

    #[link(name = "ws2_32")]
    unsafe extern "system" {
        fn WSAStartup(version: u16, data: *mut u8) -> i32;
        fn WSACleanup() -> i32;
        fn WSAGetLastError() -> i32;
        fn WSASocketW(
            family: i32,
            kind: i32,
            protocol: i32,
            info: *const u8,
            group: u32,
            flags: u32,
        ) -> Socket;
        fn ioctlsocket(fd: Socket, command: i32, value: *mut u32) -> i32;
        fn closesocket(fd: Socket) -> i32;
        fn WSAPoll(fds: *mut super::Poll, n: u32, ms: i32) -> i32;
    }
    unsafe extern "system" {
        fn SetHandleInformation(handle: usize, mask: u32, flags: u32) -> i32;
    }
    pub fn begin() -> bool {
        let mut data = [0u64; 64];
        unsafe { WSAStartup(0x202, data.as_mut_ptr().cast()) == 0 }
    }
    pub fn end() {
        unsafe { WSACleanup() };
    }
    pub fn open(family: u16, kind: i32) -> Socket {
        unsafe { WSASocketW(family as i32, kind, 0, core::ptr::null(), 0, 0x81) }
    }
    pub fn prepare(s: Socket) -> bool {
        let mut on = 1;
        unsafe {
            SetHandleInformation(s, 1, 0) != 0 && ioctlsocket(s, 0x8004667eu32 as i32, &mut on) == 0
        }
    }
    pub fn close(s: Socket) -> bool {
        unsafe { closesocket(s) == 0 }
    }
    pub fn poll(p: &mut super::Poll, ms: i32) -> i32 {
        unsafe { WSAPoll(p, 1, ms) }
    }
    pub fn pending(_: i32) -> bool {
        matches!(unsafe { WSAGetLastError() }, 10035..=10037)
    }
    pub fn interrupted(_: i32) -> bool {
        unsafe { WSAGetLastError() == 10004 }
    }
}

#[cfg(all(unix, not(eidos_standalone)))]
mod os {
    pub type Socket = i32;
    pub type Count = isize;
    pub type Length = usize;
    pub const BAD: Socket = -1;
    pub const INPUT: i16 = 1;
    pub const OUTPUT: i16 = 4;
    #[cfg(target_vendor = "apple")]
    pub const V6: u16 = 30;
    #[cfg(target_os = "freebsd")]
    pub const V6: u16 = 28;
    #[cfg(not(any(target_vendor = "apple", target_os = "freebsd")))]
    pub const V6: u16 = 10;
    const BSD: bool = cfg!(any(target_vendor = "apple", target_os = "freebsd"));
    pub const LEVEL: i32 = if BSD { 0xffff } else { 1 };
    pub const ERROR: i32 = if BSD { 0x1007 } else { 4 };
    pub const SEND: i32 = if cfg!(target_vendor = "apple") {
        0x80000
    } else if BSD {
        0x20000
    } else {
        0x4000
    };
    const NONBLOCK: i32 = if BSD { 4 } else { 0x800 };
    #[cfg(any(target_vendor = "apple", target_os = "freebsd"))]
    type Nfds = u32;
    #[cfg(not(any(target_vendor = "apple", target_os = "freebsd")))]
    type Nfds = usize;
    unsafe extern "C" {
        fn socket(domain: i32, kind: i32, protocol: i32) -> Socket;
        fn fcntl(s: Socket, cmd: i32, ...) -> i32;
        #[link_name = "poll"]
        fn raw_poll(p: *mut super::Poll, n: Nfds, ms: i32) -> i32;
        #[link_name = "close"]
        fn raw_close(fd: Socket) -> i32;
        #[cfg_attr(
            any(target_vendor = "apple", target_os = "freebsd"),
            link_name = "__error"
        )]
        #[cfg_attr(target_os = "android", link_name = "__errno")]
        #[cfg_attr(
            not(any(target_vendor = "apple", target_os = "freebsd", target_os = "android")),
            link_name = "__errno_location"
        )]
        fn errno() -> *mut i32;
    }
    pub fn begin() -> bool {
        true
    }
    pub fn end() {}
    pub fn open(family: u16, kind: i32) -> Socket {
        let flags = if BSD { 0 } else { 0x80000 | NONBLOCK };
        unsafe { socket(family as i32, kind | flags, 0) }
    }
    pub fn prepare(s: Socket) -> bool {
        unsafe { fcntl(s, 2, 1) == 0 && fcntl(s, 4, NONBLOCK) == 0 }
    }
    pub fn close(s: Socket) -> bool {
        unsafe { raw_close(s) == 0 }
    }
    pub fn poll(p: &mut super::Poll, ms: i32) -> i32 {
        unsafe { raw_poll(p, 1, ms) }
    }
    pub fn pending(_: i32) -> bool {
        let n = unsafe { *errno() };
        if BSD {
            matches!(n, 35..=37)
        } else {
            matches!(n, 11 | 114 | 115)
        }
    }
    pub fn interrupted(_: i32) -> bool {
        unsafe { *errno() == 4 }
    }
}
#[cfg(not(all(eidos_standalone, target_os = "linux")))]
use os::Count;
use os::{Length, Socket};

#[repr(C)]
struct Poll {
    fd: Socket,
    events: i16,
    returned: i16,
}

#[repr(C, align(8))]
struct Address([u8; 128]);

impl Address {
    fn new(text: &str, port: u16) -> Result<Self> {
        let mut a = Self([0; 128]);
        let family = match text.parse::<IpAddr>().map_err(|_| ADDRESS)? {
            IpAddr::V4(ip) => {
                a.0[4..8].copy_from_slice(&ip.octets());
                2
            }
            IpAddr::V6(ip) => {
                a.0[8..24].copy_from_slice(&ip.octets());
                os::V6
            }
        };
        if cfg!(any(target_vendor = "apple", target_os = "freebsd")) {
            a.0[0] = if family == 2 { 16 } else { 28 };
            a.0[1] = family as u8;
        } else {
            a.0[..2].copy_from_slice(&family.to_ne_bytes());
        }
        a.0[2..4].copy_from_slice(&port.to_be_bytes());
        Ok(a)
    }
    fn family(&self) -> u16 {
        if cfg!(any(target_vendor = "apple", target_os = "freebsd")) {
            self.0[1] as u16
        } else {
            u16::from_ne_bytes([self.0[0], self.0[1]])
        }
    }
    fn len(&self) -> u32 {
        if self.family() == 2 { 16 } else { 28 }
    }
    fn port(&self) -> u16 {
        u16::from_be_bytes([self.0[2], self.0[3]])
    }
    fn ip(&self) -> Result<IpAddr> {
        match self.family() {
            2 => Ok(IpAddr::V4(Ipv4Addr::from(
                <[u8; 4]>::try_from(&self.0[4..8]).unwrap(),
            ))),
            os::V6 => Ok(IpAddr::V6(Ipv6Addr::from(
                <[u8; 16]>::try_from(&self.0[8..24]).unwrap(),
            ))),
            _ => Err(ADDRESS),
        }
    }
}

#[cfg(all(eidos_standalone, target_os = "linux"))]
#[path = "standalone/net.rs"]
mod os;
#[cfg(all(eidos_standalone, target_os = "linux"))]
use os::{accept4, bind, connect, getsockname, getsockopt, listen, recv, recvfrom, send, sendto};
#[cfg(not(all(eidos_standalone, target_os = "linux")))]
unsafe extern "system" {
    fn bind(s: Socket, addr: *const Address, len: u32) -> i32;
    fn listen(s: Socket, backlog: i32) -> i32;
    fn connect(s: Socket, addr: *const Address, len: u32) -> i32;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    fn accept4(s: Socket, addr: *mut Address, len: *mut u32, flags: i32) -> Socket;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    fn accept(s: Socket, addr: *mut Address, len: *mut u32) -> Socket;
    fn getsockname(s: Socket, addr: *mut Address, len: *mut u32) -> i32;
    fn getsockopt(s: Socket, level: i32, option: i32, value: *mut i32, len: *mut u32) -> i32;
    fn send(s: Socket, buf: *const u8, n: Length, flags: i32) -> Count;
    fn sendto(
        s: Socket,
        buf: *const u8,
        n: Length,
        flags: i32,
        addr: *const Address,
        len: u32,
    ) -> Count;
    fn recv(s: Socket, buf: *mut u8, n: Length, flags: i32) -> Count;
    fn recvfrom(
        s: Socket,
        buf: *mut u8,
        n: Length,
        flags: i32,
        addr: *mut Address,
        len: *mut u32,
    ) -> Count;
}

struct Budget {
    start: u64,
    ms: u32,
}
impl Budget {
    fn new(ms: u32) -> Result<Self> {
        Ok(Self {
            start: super::clock::read(true).ok_or(CLOCK)?,
            ms,
        })
    }
    fn remaining(&self) -> Result<u32> {
        let elapsed = super::clock::read(true)
            .ok_or(CLOCK)?
            .saturating_sub(self.start)
            / 1_000_000;
        Ok(u64::from(self.ms).saturating_sub(elapsed) as u32)
    }
    fn wait(&self, fd: Socket, writing: bool) -> Result<()> {
        let mut poll = Poll {
            fd,
            events: if writing { os::OUTPUT } else { os::INPUT },
            returned: 0,
        };
        loop {
            let ms = self.remaining()?.min(i32::MAX as u32);
            match os::poll(&mut poll, ms as i32) {
                n if n < 0 && !os::interrupted(n) => return Err(WAIT),
                n if n <= 0 && self.remaining()? == 0 => return Err(TIMEOUT),
                n if n <= 0 => continue,
                _ => return Ok(()),
            }
        }
    }
}

// Each successful open transfers one socket and, on Windows, one startup
// reference. All earlier return paths unwind both using this guard.
struct Guard(Socket);
impl Drop for Guard {
    fn drop(&mut self) {
        if self.0 != os::BAD {
            os::close(self.0);
        }
        os::end();
    }
}
fn open(mode: i32, parent: Socket, host: &str, port: u16, ms: u32) -> Result<usize> {
    if !os::begin() {
        return Err(OPEN);
    }
    let mut guard = Guard(os::BAD);
    if mode == 3 {
        let budget = Budget::new(ms)?;
        loop {
            budget.wait(parent, false)?;
            #[cfg(any(target_os = "linux", target_os = "android"))]
            let s = unsafe {
                accept4(
                    parent,
                    core::ptr::null_mut(),
                    core::ptr::null_mut(),
                    0x80800,
                )
            };
            #[cfg(not(any(target_os = "linux", target_os = "android")))]
            let s = unsafe { accept(parent, core::ptr::null_mut(), core::ptr::null_mut()) };
            #[cfg(all(eidos_standalone, target_os = "linux"))]
            let accepted = s >= 0;
            #[cfg(not(all(eidos_standalone, target_os = "linux")))]
            let accepted = s != os::BAD;
            if accepted {
                guard.0 = s;
                break;
            }
            if !os::pending(s as i32) && !os::interrupted(s as i32) {
                return Err(ACCEPT);
            }
            if budget.remaining()? == 0 {
                return Err(TIMEOUT);
            }
        }
        if !os::prepare(guard.0) {
            return Err(OPEN);
        }
    } else {
        let addr = Address::new(host, port)?;
        let s = os::open(addr.family(), if mode == 2 { 2 } else { 1 });
        guard.0 = s;
        if s == os::BAD || !os::prepare(s) {
            return Err(OPEN);
        }
        if mode == 0 {
            let budget = Budget::new(ms)?;
            let status = unsafe { connect(s, &addr, addr.len()) };
            if status != 0 {
                if !os::pending(status) {
                    return Err(CONNECT);
                }
                budget.wait(s, true)?;
                let mut error = 0;
                let mut n = 4;
                if unsafe { getsockopt(s, os::LEVEL, os::ERROR, &mut error, &mut n) } != 0
                    || error != 0
                {
                    return Err(CONNECT);
                }
            }
        } else {
            if unsafe { bind(s, &addr, addr.len()) } != 0 {
                return Err(BIND);
            }
            if mode == 1 && unsafe { listen(s, 128) } != 0 {
                return Err(LISTEN);
            }
        }
    }
    let fd = guard.0;
    core::mem::forget(guard);
    #[cfg(unix)]
    let fd = fd as usize;
    Ok(fd)
}

pub struct Request<'a> {
    pub mode: i32,
    pub handle: usize,
    pub host: &'a str,
    pub port: u16,
    pub ms: u32,
    pub limit: usize,
    pub data: &'a [u8],
}

#[derive(Default)]
pub struct Reply {
    pub code: i32,
    pub number: usize,
    pub used: usize,
    pub peer: Peer,
}

pub struct Peer([u8; 48], usize);
impl Default for Peer {
    fn default() -> Self {
        Self([0; 48], 0)
    }
}
impl Peer {
    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.0[..self.1]).unwrap()
    }
}
impl fmt::Write for Peer {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let end = self.1 + s.len();
        self.0
            .get_mut(self.1..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(s.as_bytes());
        self.1 = end;
        Ok(())
    }
}

pub fn capacity(mode: i32, limit: usize) -> usize {
    match mode {
        6 => limit.min(65536),
        8 => 65536,
        _ => 0,
    }
}
pub fn close(handle: usize) -> bool {
    let ok = os::close(handle as Socket);
    os::end();
    ok
}
impl Request<'_> {
    pub fn run(self, out: &mut [u8]) -> Reply {
        debug_assert_eq!(out.len(), capacity(self.mode, self.limit));
        let mut reply = Reply::default();
        if let Err(code) = self.execute(out, &mut reply) {
            reply.code = code;
        }
        reply
    }
    fn execute(&self, out: &mut [u8], reply: &mut Reply) -> Result<()> {
        let fd = self.handle as Socket;
        match self.mode {
            0..=3 => reply.number = open(self.mode, fd, self.host, self.port, self.ms)?,
            4 => {
                let mut local = Address([0; 128]);
                let mut n = 128;
                if unsafe { getsockname(fd, &mut local, &mut n) } != 0 {
                    return Err(LOCAL);
                }
                reply.number = usize::from(local.port());
            }
            5 | 7 => {
                let dest = if self.mode == 7 {
                    let address = Address::new(self.host, self.port)?;
                    let max = if address.family() == 2 { 65507 } else { 65527 };
                    if self.data.len() > max {
                        return Err(LIMIT);
                    }
                    Some(address)
                } else {
                    None
                };
                // Stream retries borrow the unwritten suffix. Datagram
                // sends always use the entire buffer.
                let offset = if self.mode == 5 { self.limit.min(self.data.len()) } else { 0 };
                let budget = Budget::new(self.ms)?;
                loop {
                    let bytes = &self.data[offset + reply.number..];
                    if dest.is_none() && bytes.is_empty() {
                        break;
                    }
                    if reply.number > 0 && budget.remaining()? == 0 {
                        return Err(TIMEOUT);
                    }
                    budget.wait(fd, true)?;
                    let n = bytes.len().min(i32::MAX as usize) as Length;
                    let count = match &dest {
                        Some(a) => unsafe { sendto(fd, bytes.as_ptr(), n, os::SEND, a, a.len()) },
                        None => unsafe { send(fd, bytes.as_ptr(), n, os::SEND) },
                    };
                    if count < 0 {
                        if !os::pending(count as i32) && !os::interrupted(count as i32) {
                            return Err(WRITE);
                        }
                        if budget.remaining()? == 0 {
                            return Err(TIMEOUT);
                        }
                        continue;
                    }
                    reply.number += count as usize;
                    if dest.is_some() {
                        if reply.number != self.data.len() {
                            return Err(WRITE);
                        }
                        break;
                    }
                    if count == 0 {
                        return Err(WRITE);
                    }
                }
            }
            6 | 8 => {
                if out.is_empty() {
                    return Err(LIMIT);
                }
                let budget = Budget::new(self.ms)?;
                let mut remote = Address([0; 128]);
                loop {
                    budget.wait(fd, false)?;
                    let mut len = 128;
                    let count = if self.mode == 6 {
                        unsafe { recv(fd, out.as_mut_ptr(), out.len() as Length, 0) }
                    } else {
                        unsafe {
                            recvfrom(
                                fd,
                                out.as_mut_ptr(),
                                out.len() as Length,
                                0,
                                &mut remote,
                                &mut len,
                            )
                        }
                    };
                    if count < 0 {
                        if !os::pending(count as i32) && !os::interrupted(count as i32) {
                            return Err(READ);
                        }
                        if budget.remaining()? == 0 {
                            return Err(TIMEOUT);
                        }
                        continue;
                    }
                    if self.mode == 8 {
                        write!(reply.peer, "{}", remote.ip()?).map_err(|_| ADDRESS)?;
                        reply.number = usize::from(remote.port());
                    } else if count == 0 {
                        return Err(EOF);
                    }
                    reply.used = count as usize;
                    break;
                }
            }
            9 => {
                if !close(self.handle) {
                    return Err(CLOSE);
                }
            }
            _ => return Err(OPEN),
        }
        Ok(())
    }
}
