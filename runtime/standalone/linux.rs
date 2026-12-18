//! Linux LP64 kernel ABI. Negative errno values stay in the calling
//! thread's registers. None of these operations use libc or a TLS slot.
use super::*;
use core::arch::{asm, global_asm};
use core::ptr::null_mut;
use core::sync::atomic::AtomicPtr;

#[inline(always)]
pub(crate) unsafe fn syscall(n: usize, a: [usize; 6]) -> isize {
    let result: isize;
    unsafe {
        #[cfg(target_arch = "x86_64")]
        asm!("syscall", inlateout("rax") n=>result,in("rdi") a[0],in("rsi") a[1],
             in("rdx") a[2],in("r10") a[3],in("r8") a[4],in("r9") a[5],
             lateout("rcx") _,lateout("r11") _,options(nostack));
        #[cfg(target_arch = "aarch64")]
        asm!("svc #0",in("x8") n,inlateout("x0") a[0]=>result,in("x1") a[1],
            in("x2") a[2],in("x3") a[3],in("x4") a[4],in("x5") a[5],options(nostack));
    }
    result
}
// Numbers are listed as x86_64, AArch64. Fill unused registers with zero.
macro_rules! sys {
    ($x:literal,$arm:literal $(,$p:expr)* $(,)?) => {{
        let args:&[usize]=&[$($p as usize),*];
        let mut a=[0usize;6];
        a[..args.len()].copy_from_slice(args);
        $crate::standalone::linux::syscall(if cfg!(target_arch="x86_64"){$x}else{$arm},a)
    }};
}
pub(crate) use sys;
pub static ENV: AtomicPtr<*const u8> = AtomicPtr::new(null_mut());
static PAGE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(4096);

#[cfg(target_arch = "x86_64")]
global_asm!(
    r#"
.text
.globl _start
_start:
    xor rbp, rbp
    mov rdi, rsp
    and rsp, -16
    call eidos_start
    ud2
.globl eidos_exit_group
eidos_exit_group:
    mov eax, 231
    syscall
    ud2
.globl eidos_clone
eidos_clone:
    mov r10, rdx
    xor r8d, r8d
    mov eax, 56
    syscall
    test rax, rax
    jnz 1f
    pop rax
    pop rdi
    call rax
    xor edi, edi
    mov eax, 60
    syscall
    ud2
1:  ret
"#
);
#[cfg(target_arch = "aarch64")]
global_asm!(
    r#"
.text
.globl _start
_start:
    mov x0, sp
    bl eidos_start
    brk #0
.globl eidos_exit_group
eidos_exit_group:
    mov x8,#94
    svc #0
    brk #0
.globl eidos_clone
eidos_clone:
    mov x4, x2
    mov x3, xzr
    mov x8, #220
    svc #0
    cbnz x0, 1f
    ldp x9, x0, [sp], #16
    blr x9
    mov x0, xzr
    mov x8, #93
    svc #0
    brk #0
1:  ret
"#
);
#[unsafe(no_mangle)]
unsafe extern "C" fn eidos_start(stack: *const usize) -> ! {
    // Kernel layout: argc, argv..., NULL, envp..., NULL, auxiliary pairs.
    unsafe {
        let argc = *stack;
        let argv = stack.add(1);
        let mut aux = argv.add(argc + 1);
        ENV.store(aux.cast_mut().cast(), Ordering::Release);
        while *aux != 0 {
            aux = aux.add(1)
        }
        aux = aux.add(1);
        while *aux != 0 {
            if *aux == 6 {
                PAGE.store(*aux.add(1), Ordering::Relaxed);
                break;
            }
            aux = aux.add(2);
        }
        exit(eidos_main(argc as i32, argv.cast()) as u32)
    }
}
pub fn exit(code: u32) -> ! {
    unsafe extern "C" {
        fn eidos_exit_group(code: u32) -> !;
    }
    unsafe { eidos_exit_group(code) }
}
pub fn map(n: usize) -> *mut u8 {
    let p = unsafe { sys!(9, 222, 0, n, 3, 0x22, -1isize, 0) };
    if p < 0 { null_mut() } else { p as *mut u8 }
}
pub unsafe fn unmap(p: *mut u8, n: usize) {
    if unsafe { sys!(11, 215, p, n) } != 0 {
        exit(134)
    }
}
pub fn seed() -> Option<u64> {
    let mut bytes = [0u8; 8];
    let mut total = 0;
    while total < bytes.len() {
        let n = unsafe { sys!(318, 278, bytes[total..].as_mut_ptr(), 8 - total, 0) };
        if n == -4 {
            continue;
        }
        if n <= 0 {
            return None;
        }
        total += n as usize;
    }
    Some(u64::from_ne_bytes(bytes))
}
pub mod clock {
    use super::sys;
    pub fn read(monotonic: bool) -> Option<u64> {
        let mut ts = [0i64; 2];
        if unsafe { sys!(228, 113, monotonic, ts.as_mut_ptr()) } != 0
            || !(0..1_000_000_000).contains(&ts[1])
        {
            return None;
        }
        if monotonic {
            u64::try_from(ts[0])
                .ok()?
                .checked_mul(1_000_000_000)?
                .checked_add(ts[1] as u64)
        } else {
            Some(ts[0].checked_mul(1000)?.checked_add(ts[1] / 1_000_000)? as u64)
        }
    }
}
pub fn interval(ms: u32) -> [i64; 2] {
    [(ms / 1000) as i64, ((ms % 1000) * 1_000_000) as i64]
}
pub fn sleep(ms: u32) {
    let mut t = interval(ms);
    while unsafe { sys!(35, 101, t.as_mut_ptr(), t.as_mut_ptr()) } == -4 {}
}
pub fn stdio(index: u32) -> usize {
    index as usize
}
pub fn open(text: &str, mode: u32) -> Result<usize, u32> {
    let n = text.len() + 1;
    unsafe {
        let path = eidos_host_alloc(n).cast::<u8>();
        if path.is_null() {
            return Err(5);
        }
        core::ptr::copy_nonoverlapping(text.as_ptr(), path, n - 1);
        path.add(n - 1).write(0);
        let flags = 0x80000 | [0, 0x241, 0xc1, 0x41][mode as usize];
        let fd = loop {
            let r = sys!(257, 56, -100isize, path, flags, 0o666);
            if r != -4 {
                break r;
            }
        };
        eidos_host_free(path.cast());
        if fd >= 0 {
            if mode == 3 {
                loop {
                    match sys!(73, 32, fd, 2) {
                        0=>break,
                        -4=>continue,
                        _=> { close(fd as usize);return Err(5); }
                    }
                }
            }
            Ok(fd as usize)
        } else {
            Err(match -fd {
                2 => 2,
                17 => 3,
                1 | 13 => 4,
                22 | 36 => 1,
                _ => 5,
            })
        }
    }
}
pub fn close(fd: usize) -> bool {
    unsafe { sys!(3, 57, fd) == 0 }
}
pub unsafe fn read(fd: usize, dst: *mut u8, n: usize) -> isize {
    loop {
        let r = unsafe { sys!(0, 63, fd, dst, n) };
        if r != -4 {
            return r;
        }
    }
}
pub fn write(fd: usize, bytes: &[u8]) -> isize {
    loop {
        let r = unsafe { sys!(1, 64, fd, bytes.as_ptr(), bytes.len()) };
        if r != -4 {
            return r;
        }
    }
}
pub fn wait(p: *const u32, old: u32, ms: Option<u32>) {
    let t = interval(ms.unwrap_or(0));
    let timeout = if ms.is_some() {
        t.as_ptr()
    } else {
        core::ptr::null()
    };
    unsafe {
        sys!(202, 98, p, 128, old, timeout);
    }
}
pub fn wake(p: *const u32, all: bool) {
    unsafe {
        sys!(202, 98, p, 129, if all { i32::MAX } else { 1 });
    }
}
#[unsafe(no_mangle)]
pub extern "C" fn eidos_cpu_count() -> u32 {
    let mut mask = [0u8; 1024];
    if unsafe { sys!(204, 123, 0, mask.len(), mask.as_mut_ptr()) } < 0 {
        return 1;
    }
    mask.iter().map(|v| v.count_ones()).sum()
}

const STACK: usize = 8 * 1024 * 1024;
unsafe extern "C" {
    fn eidos_clone(flags: usize, stack: *mut usize, tid: *mut u32) -> isize;
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_launch(worker: usize, ctx: usize) -> *mut u8 {
    let page = PAGE.load(Ordering::Relaxed);
    let bytes = STACK + 2 * page;
    let base = map(bytes);
    if base.is_null() {
        return base;
    }
    // The first page contains the join word, the next is inaccessible.
    // CLONE_PARENT_SETTID publishes it before returning to the parent.
    // CLONE_CHILD_CLEARTID clears it and wakes a shared futex on thread exit.
    unsafe {
        let sp = base.add(bytes - 16).cast::<usize>();
        sp.write(worker);
        sp.add(1).write(ctx);
        if sys!(10, 226, base.add(page), page, 0) != 0 || eidos_clone(0x350f00, sp, base.cast()) < 0
        {
            unmap(base, bytes);
            return null_mut();
        }
    }
    base
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_join(base: *mut u8) {
    unsafe {
        let tid = &*base.cast::<AtomicU32>();
        loop {
            let n = tid.load(Ordering::Acquire);
            if n == 0 {
                break;
            }
            if !matches!(sys!(202, 98, tid.as_ptr(), 0, n, 0), 0 | -4 | -11) {
                exit(134)
            }
        }
        unmap(base, STACK + 2 * PAGE.load(Ordering::Relaxed));
    }
}
