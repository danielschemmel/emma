#![allow(dead_code)]

mod syscalls;
use core::ffi::c_void;
use core::num::NonZero;
use core::ptr::NonNull;

pub use self::syscalls::*;

/// Allocates suitably aligned storage from the OS.
///
/// This function allocates virtual memory, not physical memory.
pub unsafe fn alloc_aligned(size: NonZero<usize>, alignment: NonZero<usize>) -> Option<NonNull<c_void>> {
	debug_assert!(alignment.is_power_of_two());
	debug_assert_eq!(size.get() & (alignment.get() - 1), 0);

	let prot = MMapProt::READ | MMapProt::WRITE;
	let flags = MMapFlags::PRIVATE | MMapFlags::ANONYMOUS | MMapFlags::NORESERVE;

	const PAGE_SIZE: usize = 4096;
	let slack = alignment.get().saturating_sub(PAGE_SIZE);
	let total = size.get().checked_add(slack)?;

	let raw = unsafe { mmap(None, NonZero::new(total).unwrap(), prot, flags, None, 0).ok()? };
	let addr = raw.as_ptr() as usize;
	let aligned = (addr + alignment.get() - 1) & !(alignment.get() - 1);

	if aligned != addr {
		unsafe {
			munmap(raw, NonZero::new(aligned - addr).unwrap()).unwrap();
		}
	}
	let end = aligned + size.get();
	if end != addr + total {
		unsafe {
			munmap(
				NonNull::new(end as *mut c_void).unwrap(),
				NonZero::new(addr + total - end).unwrap(),
			)
			.unwrap();
		}
	}
	Some(NonNull::new(aligned as *mut c_void).unwrap())
}

/// Tries to allocate storage at the exact location provided.
pub unsafe fn alloc_at(address: NonNull<c_void>, size: NonZero<usize>) -> Option<NonNull<c_void>> {
	let prot = MMapProt::READ | MMapProt::WRITE;
	let flags = MMapFlags::PRIVATE | MMapFlags::ANONYMOUS | MMapFlags::NORESERVE | MMapFlags::FIXED_NOREPLACE;
	let ret = unsafe { mmap(Some(address), size, prot, flags, None, 0).ok()? };
	assert_eq!(
		ret, address,
		"Emma is not compatible with linux kernels that do not recognize MAP_FIXED_NOREPLACE (pre 4.17)."
	);
	Some(ret)
}

#[cfg(test)]
mod test {
	use super::*;

	fn mmap_aligned_and_unmap(multiples: usize, alignment: usize) {
		let size = NonZero::new(multiples * alignment).unwrap();
		let alignment = NonZero::new(alignment).unwrap();

		unsafe {
			let region = alloc_aligned(size, alignment).unwrap();
			munmap(region, size).unwrap();
		}
	}

	#[test]
	fn mmap_aligned_100x4k() {
		mmap_aligned_and_unmap(100, 4 * 1024);
	}

	#[test]
	fn mmap_aligned_100x2m() {
		mmap_aligned_and_unmap(100, 2 * 1024 * 1024);
	}

	#[test]
	fn mmap_aligned_100x1g() {
		mmap_aligned_and_unmap(100, 1024 * 1024 * 1024);
	}
}
