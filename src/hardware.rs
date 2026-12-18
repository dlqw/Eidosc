//! Classification shared by the checker, evaluator and code generators.
//! Only compiler builtins are classified here, never user-defined functions.
#[derive(Clone, Copy)]
pub(crate) enum Operation {
    SpinHint,
    MemoryBarrier,
    DisableInterrupts,
    EnableInterrupts,
    WaitForInterrupt,
    Register { space: Space, read: bool, bits: u8 },
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Space {
    Port,
    Mmio,
    Ram,
}

pub(crate) fn lookup(name: &str) -> Option<Operation> {
    use Operation::*;
    Some(match name {
        "Cpu.spinHint" => SpinHint,
        "Cpu.memoryBarrier" => MemoryBarrier,
        "Cpu.disableInterrupts" => DisableInterrupts,
        "Cpu.enableInterrupts" => EnableInterrupts,
        "Cpu.waitForInterrupt" => WaitForInterrupt,
        _ => {
            let (module, op) = name.split_once('.')?;
            let (space, load, store) = match module {
                "IoPort" => (Space::Port, "read", "write"),
                "Mmio" => (Space::Mmio, "read", "write"),
                "Memory" => (Space::Ram, "rawRead", "rawWrite"),
                _ => return None,
            };
            let (read, width) = if let Some(width) = op.strip_prefix(load) {
                (true, width)
            } else {
                (false, op.strip_prefix(store)?)
            };
            let bits = match width {
                "8" => 8,
                "16" => 16,
                "32" => 32,
                "64" if space != Space::Port => 64,
                _ => return None,
            };
            Register { space, read, bits }
        }
    })
}

pub(crate) fn validate_declaration(f: &crate::ast::Function) -> crate::ast::Result<()> {
    use crate::ast::{Body, Error};
    let h = &f.head;
    let fail = |message: &str| Error::new("E401", h.at, message);
    if h.public || !f.requires.is_empty() || h.has("export") {
        return Err(fail(
            "native storage and host services must be private and monomorphic",
        ));
    }
    let signature = if h.address_declaration() {
        if h.attrs.len() != 1 || !matches!(f.body, Body::Foreign) {
            return Err(fail("expected exactly one native address attribute"));
        }
        if let Some(params) = h.attrs.get("storage") {
            let [size, align] = params.as_slice() else {
                return Err(fail("expected @storage(bytes, alignment)"));
            };
            if !matches!(size.parse::<u64>(), Ok(1..=0x7fff_ffff_ffff_ffff))
                || !align.parse::<u32>().is_ok_and(u32::is_power_of_two)
            {
                return Err(fail(
                    "storage requires positive bytes and a power-of-two alignment",
                ));
            }
        } else if let Some(literal) = h.attrs.get("utf8z").or_else(|| h.attrs.get("utf16z")) {
            if !matches!(literal.as_slice(), [s] if crate::parse::valid_text_literal(s) && !crate::parse::decode_text(s).contains('\0'))
            {
                return Err(fail(
                    "native strings require one literal without interior NUL",
                ));
            }
        } else if !matches!(h.attrs["linkAddress"].as_slice(), [s] if crate::parse::identifier(s)) {
            return Err(fail("expected @linkAddress(symbol)"));
        }
        "() ->{IO} usize"
    } else {
        if !h.has("noalloc") || h.has("requireSimd") {
            return Err(fail(
                "host services require @noalloc and a scalar signature",
            ));
        }
        let [service] = h.attrs["host"].as_slice() else {
            return Err(fail("expected one host service name"));
        };
        match service.as_str() {
            "alloc" => "usize ->{IO} usize",
            "realloc" => "usize -> usize ->{IO} usize",
            "free" => "usize ->{IO} ()",
            "abort" => "() ->{IO} ()",
            "putchar" => "i32 ->{IO} i32",
            _ => return Err(fail("unknown host service")),
        }
    };
    let ty = crate::parse::parse_type(signature)?;
    if f.sig.as_ref() != Some(&ty)
        || matches!(&f.body, Body::Arms(arms) if arms[0].args.len() != ty.split(usize::MAX).0.len())
    {
        return Err(fail(&format!(
            "expected a fully saturated {signature} declaration"
        )));
    }
    Ok(())
}

pub(crate) fn is_operation(name: &str) -> bool {
    lookup(name).is_some()
}

pub(crate) fn privileged(name: &str) -> bool {
    matches!(name, "Memory.rawReserve" | "Memory.rawRelease")
        || lookup(name).is_some_and(Operation::privileged)
}

impl Operation {
    pub(crate) fn privileged(self) -> bool {
        !matches!(self, Self::SpinHint | Self::MemoryBarrier)
    }
}
