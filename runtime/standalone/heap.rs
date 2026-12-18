//! Small objects share a 64 KiB region. A page is linked into its size
//! class only while it has free blocks. Empty pages and large mappings
//! go straight back to the OS. A failed resize never consumes the input.
use super::*;
use core::{ptr::null_mut, sync::atomic::AtomicPtr};
const PAGE: usize = 65536;

// The private Memory wrappers lend a zero-initialized range for one
// callback. A reused small block must not disclose a previous allocation.
#[unsafe(no_mangle)]
pub extern "C" fn eidos_reserve(size: usize, pages: u32) -> usize {
    if size == 0 || size > isize::MAX as usize {
        return 0;
    }
    if pages != 0 {
        return os::map(size) as usize;
    }
    unsafe {
        let p = eidos_host_alloc(size).cast::<u8>();
        if !p.is_null() {
            p.write_bytes(0, size)
        }
        p as usize
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_release(base: usize, size: usize, pages: u32) {
    unsafe {
        if pages != 0 {
            os::unmap(base as *mut u8, size)
        } else {
            eidos_host_free(base as *mut c_void)
        }
    }
}
const CLASSES: usize = 11; // 32 through 32768, including the private prefix
static LOCK: AtomicU32 = AtomicU32::new(0);
static HEAD: [AtomicPtr<Page>; CLASSES] = [const { AtomicPtr::new(null_mut()) }; CLASSES];

#[repr(C, align(16))]
struct Page {
    next: *mut Page,
    prev: *mut Page,
    free: *mut Block,
    live: usize,
    class: usize,
}
#[repr(C, align(16))]
struct Block {
    page: *mut Page,
    size: usize,
}

unsafe fn insert(p: *mut Page) {
    // SAFETY: LOCK protects every list and all per-page bookkeeping.
    unsafe {
        let old = HEAD[(*p).class].swap(p, Ordering::Relaxed);
        (*p).prev = null_mut();
        (*p).next = old;
        if !old.is_null() {
            (*old).prev = p
        }
    }
}
unsafe fn unlink(p: *mut Page) {
    unsafe {
        let Page {
            prev, next, class, ..
        } = *p;
        if prev.is_null() {
            HEAD[class].store(next, Ordering::Relaxed)
        } else {
            (*prev).next = next
        }
        if !next.is_null() {
            (*next).prev = prev
        }
    }
}
unsafe fn create(class: usize) -> *mut Page {
    let p = os::map(PAGE).cast::<Page>();
    if p.is_null() {
        return p;
    }
    // Every block starts on a 16-byte boundary. While a block is unused
    // its first word holds the free list link.
    unsafe {
        let stride = 32 << class;
        let mut free = null_mut();
        for i in 0..(PAGE - size_of::<Page>()) / stride {
            let slot = p.add(1).cast::<u8>().add(i * stride).cast::<Block>();
            slot.cast::<*mut Block>().write(free);
            free = slot;
        }
        p.write(Page {
            next: null_mut(),
            prev: null_mut(),
            free,
            live: 0,
            class,
        });
        insert(p);
    }
    p
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_host_alloc(n: usize) -> *mut c_void {
    let Some(total) = n
        .checked_add(size_of::<Block>())
        .filter(|&m| m <= isize::MAX as usize)
    else {
        return null_mut();
    };
    // SAFETY: each allocated block is removed from the list before its
    // caller receives exclusive access to the bytes following the prefix.
    unsafe {
        let (block, page) = if total > PAGE / 2 {
            let b = os::map(total).cast::<Block>();
            if b.is_null() {
                return null_mut();
            }
            (b, null_mut())
        } else {
            let class = total.max(32).next_power_of_two().trailing_zeros() as usize - 5;
            eidos_lock(&LOCK);
            let mut p = HEAD[class].load(Ordering::Relaxed);
            if p.is_null() {
                p = create(class)
            }
            if p.is_null() {
                eidos_unlock(&LOCK);
                return null_mut();
            }
            let b = (*p).free;
            (*p).free = b.cast::<*mut Block>().read();
            (*p).live += 1;
            if (*p).free.is_null() {
                unlink(p)
            }
            eidos_unlock(&LOCK);
            (b, p)
        };
        block.write(Block { page, size: n });
        block.add(1).cast()
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_host_free(ptr: *mut c_void) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: the caller transfers exactly one live block.
    unsafe {
        let b = ptr.cast::<Block>().sub(1);
        let p = (*b).page;
        if p.is_null() {
            os::unmap(b.cast(), (*b).size + size_of::<Block>());
            return;
        }
        eidos_lock(&LOCK);
        if (*p).free.is_null() {
            insert(p)
        }
        b.cast::<*mut Block>().write((*p).free);
        (*p).free = b;
        (*p).live -= 1;
        let empty = (*p).live == 0;
        if empty {
            unlink(p)
        }
        eidos_unlock(&LOCK);
        if empty {
            os::unmap(p.cast(), PAGE)
        }
    }
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn eidos_host_realloc(ptr: *mut c_void, n: usize) -> *mut c_void {
    unsafe {
        if ptr.is_null() {
            return eidos_host_alloc(n);
        }
        let b = ptr.cast::<Block>().sub(1);
        let old = (*b).size;
        let p = (*b).page;
        if old == n || (!p.is_null() && n <= (32usize << (*p).class) - size_of::<Block>()) {
            (*b).size = n;
            return ptr;
        }
        let out = eidos_host_alloc(n);
        if !out.is_null() {
            core::ptr::copy_nonoverlapping(ptr.cast::<u8>(), out.cast(), old.min(n));
            eidos_host_free(ptr)
        }
        out
    }
}
