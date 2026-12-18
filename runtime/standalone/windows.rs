use super::*;
use core::ptr::{null, null_mut};

// A Win64 large frame must touch each guard page before moving RSP.
// LLVM can keep temporaries live across a dynamic probe, including R10
// and R11. The caller's RSP precedes two saved registers and the return PC.
core::arch::global_asm!(
    r#"
.text
.globl __chkstk
__chkstk:
    push r10
    push r11
    lea r10, [rsp+24]
    mov r11, rax
2:
    cmp r11, 4096
    jbe 3f
    sub r10, 4096
    test byte ptr [r10], 0
    sub r11, 4096
    jmp 2b
3:
    sub r10, r11
    test byte ptr [r10], 0
    pop r11
    pop r10
    ret
"#
);

unsafe extern "system" {
    fn LockFileEx(file:usize, flags:u32,reserved:u32,low:u32,high:u32,overlapped:*mut usize)->i32;
    fn GetCommandLineW() -> *const u16;
    fn CommandLineToArgvW(cmd: *const u16, count: *mut i32) -> *mut *const c_void;
    fn LocalFree(ptr: *mut c_void) -> *mut c_void;
    fn ExitProcess(code: u32) -> !;
    fn GetStdHandle(id: u32) -> usize;
    fn VirtualAlloc(p: *mut u8, n: usize, kind: u32, protect: u32) -> *mut u8;
    fn VirtualFree(p: *mut u8, n: usize, kind: u32) -> i32;
    fn GetLastError() -> u32;
    fn CreateFileW(
        path: *const u16,
        access: u32,
        share: u32,
        security: *const u8,
        creation: u32,
        flags: u32,
        template: usize,
    ) -> usize;
    fn ReadFile(file: usize, dst: *mut u8, n: u32, used: *mut u32, overlap: *mut u8) -> i32;
    fn WriteFile(file: usize, src: *const u8, n: u32, used: *mut u32, overlap: *mut u8) -> i32;
    fn CloseHandle(h: *mut c_void) -> i32;
    fn BCryptGenRandom(provider: usize, data: *mut u8, len: u32, flags: u32) -> i32;
    fn CreateThread(
        sa: *const u8,
        stack: usize,
        callback: *const c_void,
        arg: *mut c_void,
        flags: u32,
        id: *mut u32,
    ) -> usize;
    fn WaitForSingleObject(h: *mut c_void, ms: u32) -> u32;
    fn GetActiveProcessorCount(group: u16) -> u32;
    fn WaitOnAddress(addr: *const u32, expected: *const u32, size: usize, ms: u32) -> i32;
    fn WakeByAddressSingle(addr: *const u32);
    fn WakeByAddressAll(addr: *const u32);
}
#[unsafe(no_mangle)]
pub extern "system" fn eidos_start() -> ! {
    let mut n = 0;
    // argv stays valid until all scoped workers have joined.
    unsafe {
        let args = CommandLineToArgvW(GetCommandLineW(), &mut n);
        if args.is_null() {
            exit(127)
        }
        let code = eidos_main(n, args);
        LocalFree(args.cast());
        exit(code as u32)
    }
}
pub fn exit(code: u32) -> ! {
    unsafe { ExitProcess(code) }
}
pub fn map(n: usize) -> *mut u8 {
    unsafe { VirtualAlloc(null_mut(), n, 0x3000, 4) }
}
pub unsafe fn unmap(p: *mut u8, _n: usize) {
    if unsafe { VirtualFree(p, 0, 0x8000) } == 0 {
        exit(134)
    }
}
pub fn seed() -> Option<u64> {
    let mut bits = 0u64;
    (unsafe { BCryptGenRandom(0, (&raw mut bits).cast(), 8, 2) } == 0).then_some(bits)
}
pub fn stdio(index: u32) -> usize {
    unsafe { GetStdHandle((-10i32 - index as i32) as u32) }
}
pub fn open(text: &str, mode: u32) -> Result<usize, u32> {
    let n = text
        .len()
        .checked_add(1)
        .and_then(|n| n.checked_mul(2))
        .ok_or(5u32)?;
    unsafe {
        let path = eidos_host_alloc(n).cast::<u16>();
        if path.is_null() {
            return Err(5);
        }
        for (i, c) in text.encode_utf16().chain([0]).enumerate() {
            path.add(i).write(c)
        }
        let access = if mode == 0 { 0x80000000 } else { 0x40000000 };
        let file = CreateFileW(path, access, 7, null(), [3, 2, 1, 4][mode as usize], 128, 0);
        let error = GetLastError();
        eidos_host_free(path.cast());
        if file == usize::MAX {
            return Err(match error {
                2 | 3 => 2,
                80 | 183 => 3,
                5 | 32 => 4,
                87 | 123 | 206 => 1,
                _ => 5,
            });
        }
        if mode==3 && LockFileEx(file,2,0,u32::MAX,u32::MAX,[0usize;4].as_mut_ptr())==0 {
            close(file);
            return Err(5);
        }
        Ok(file)
    }
}
pub fn close(h: usize) -> bool {
    unsafe { CloseHandle(h as *mut c_void) != 0 }
}
pub unsafe fn read(h: usize, p: *mut u8, n: usize) -> isize {
    let mut used = 0;
    if unsafe { ReadFile(h, p, n.min(i32::MAX as usize) as u32, &mut used, null_mut()) } == 0 {
        if unsafe { GetLastError() } == 109 {
            return 0;
        }
        return -1;
    }
    used as isize
}
pub fn write(h: usize, bytes: &[u8]) -> isize {
    let mut used = 0;
    if unsafe {
        WriteFile(
            h,
            bytes.as_ptr(),
            bytes.len().min(i32::MAX as usize) as u32,
            &mut used,
            null_mut(),
        )
    } == 0
    {
        return -1;
    }
    used as isize
}
#[unsafe(no_mangle)]
pub extern "C" fn eidos_cpu_count() -> u32 {
    unsafe { GetActiveProcessorCount(u16::MAX) }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_launch(worker: *const c_void, ctx: *mut c_void) -> usize {
    unsafe { CreateThread(null(), 0, worker, ctx, 0, null_mut()) }
}
#[unsafe(no_mangle)]
pub extern "C" fn eidos_join(thread: usize) {
    if unsafe { WaitForSingleObject(thread as *mut c_void, u32::MAX) } != 0 || !close(thread) {
        exit(134)
    }
}
pub fn wait(p: *const u32, old: u32, ms: Option<u32>) {
    unsafe {
        WaitOnAddress(
            p,
            &old,
            4,
            ms.map(|m| m.min(u32::MAX - 1)).unwrap_or(u32::MAX),
        );
    }
}
pub fn wake(p: *const u32, all: bool) {
    unsafe {
        if all {
            WakeByAddressAll(p)
        } else {
            WakeByAddressSingle(p)
        }
    }
}
