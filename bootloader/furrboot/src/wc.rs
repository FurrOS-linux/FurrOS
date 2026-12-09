//! Use the firmware's DXE services to accelerate writes to the GOP frame buffer.

use alloc::{format, string::String};
use core::mem::size_of;
use uefi::proto::console::gop::{GraphicsOutput, PixelFormat};
use uefi::table::cfg::ConfigTableEntry;
use uefi::Status;

const PAGE_MASK: u64 = 0xfff;
const EFI_MEMORY_WC: u64 = 0x2;
const EFI_MEMORY_WP: u64 = 0x1000;
const CACHE_MASK: u64 = 0x1f;
const GCD_MEMORY_MAPPED_IO: u32 = 3;
const DXE_SIGNATURE: u64 = u64::from_le_bytes(*b"DXE_SERV");

type GetDescriptor = unsafe extern "efiapi" fn(u64, *mut GcdMemorySpaceDescriptor) -> Status;
type SetAttributes = unsafe extern "efiapi" fn(u64, u64, u64) -> Status;

#[repr(C)]
struct TableHeader {
    signature: u64,
    revision: u32,
    header_size: u32,
    crc32: u32,
    reserved: u32,
}

#[repr(C)]
#[derive(Default)]
struct GcdMemorySpaceDescriptor {
    base_address: u64,
    length: u64,
    capabilities: u64,
    attributes: u64,
    gcd_memory_type: u32,
    image_handle: usize,
    device_handle: usize,
}

// Prefix of EFI_DXE_SERVICES, through SetMemorySpaceAttributes.
#[repr(C)]
struct DxeServices {
    hdr: TableHeader,
    add_memory_space: usize,
    allocate_memory_space: usize,
    free_memory_space: usize,
    remove_memory_space: usize,
    get_memory_space_descriptor: Option<GetDescriptor>,
    set_memory_space_attributes: Option<SetAttributes>,
}

pub struct Change {
    set_attributes: SetAttributes,
    start: u64,
    length: u64,
    original_attributes: u64,
}

impl Change {
    pub fn restore(&self) -> Result<(), Status> {
        let status = unsafe {
            (self.set_attributes)(self.start, self.length, self.original_attributes)
        };
        if status.is_error() { Err(status) } else { Ok(()) }
    }
}

fn services() -> Option<(GetDescriptor, SetAttributes)> {
    let addr = uefi::system::with_config_table(|tables| {
        tables.iter()
            .find(|entry| entry.guid == ConfigTableEntry::DXE_SERVICES_GUID)
            .map(|entry| entry.address)
    })?;
    if addr.is_null() {
        return None;
    }
    let hdr = unsafe { &*addr.cast::<TableHeader>() };
    if hdr.signature != DXE_SIGNATURE || (hdr.header_size as usize) < size_of::<DxeServices>() {
        return None;
    }
    let dxe = unsafe { &*addr.cast::<DxeServices>() };
    Some((dxe.get_memory_space_descriptor?, dxe.set_memory_space_attributes?))
}

pub fn enable(gop: &mut GraphicsOutput) -> (String, Option<Change>) {
    if gop.current_mode_info().pixel_format() == PixelFormat::BltOnly {
        return ("frame buffer WC: no linear frame buffer".into(), None);
    }
    let mut buffer = gop.frame_buffer();
    let base = buffer.as_mut_ptr() as u64;
    let size = buffer.size() as u64;
    // Touch only whole pages belonging to the frame buffer.
    let range = base.checked_add(PAGE_MASK).zip(base.checked_add(size));
    let Some((start, end)) = range.map(|(start, end)| (start & !PAGE_MASK, end & !PAGE_MASK)) else {
        return ("frame buffer WC: invalid frame buffer range".into(), None);
    };
    if base == 0 || start >= end {
        return ("frame buffer WC: no full frame buffer pages".into(), None);
    }

    let Some((get_descriptor, set_attributes)) = services() else {
        return ("frame buffer WC: no usable DXE Services table".into(), None);
    };
    let mut descriptor = GcdMemorySpaceDescriptor::default();
    let status = unsafe { get_descriptor(start, &mut descriptor) };
    if status.is_error() {
        return (format!("frame buffer WC: GetMemorySpaceDescriptor {status:?}"), None);
    }
    if descriptor.gcd_memory_type != GCD_MEMORY_MAPPED_IO
        || start < descriptor.base_address
        || descriptor.base_address.checked_add(descriptor.length).is_none_or(|limit| end > limit)
    {
        return ("frame buffer WC: range is not contained in one MMIO descriptor".into(), None);
    }
    let original_attributes = descriptor.attributes;
    if original_attributes & EFI_MEMORY_WC != 0 {
        return ("frame buffer WC: already enabled by firmware".into(), None);
    }
    if descriptor.capabilities & EFI_MEMORY_WC == 0 || original_attributes & EFI_MEMORY_WP != 0 {
        return ("frame buffer WC: firmware attributes do not allow write combining".into(), None);
    }

    let length = end - start;
    let attributes = (original_attributes & !CACHE_MASK) | EFI_MEMORY_WC;
    let status = unsafe { set_attributes(start, length, attributes) };
    if status.is_error() {
        return (format!("frame buffer WC: SetMemorySpaceAttributes {status:?}"), None);
    }
    let change = Change { set_attributes, start, length, original_attributes };
    (format!("frame buffer WC: on ({start:#x}+{:.1} MiB)", length as f64 / 1048576.0), Some(change))
}
