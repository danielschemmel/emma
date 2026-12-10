#![feature(btree_cursors)]

use std::alloc::Layout;
use std::collections::BTreeMap;
use std::ptr::NonNull;
use std::sync::Mutex;

use emma::DefaultEmma;
use rand_distr::Uniform;

extern crate alloc;
use alloc::alloc::GlobalAlloc;

use rand::prelude::Distribution;
use rand::{RngExt, SeedableRng};
use rand_distr::Exp;

static EMMA: CheckedAllocator<DefaultEmma> = CheckedAllocator::new(DefaultEmma::new());

#[derive(Debug)]
struct CheckedAllocator<A: GlobalAlloc> {
	allocator: A,
	map: Mutex<BTreeMap<usize, Layout>>,
}

impl<A: GlobalAlloc> CheckedAllocator<A> {
	pub const fn new(allocator: A) -> Self {
		Self {
			allocator,
			map: Mutex::new(BTreeMap::new()),
		}
	}

	fn track_alloc(&self, p: *mut u8, layout: Layout) {
		if p.is_null() {
			panic!("Allocator out of memory");
		} else {
			assert_eq!((p as usize) & (layout.align() - 1), 0);

			let mut map = self.map.lock().unwrap();
			let mut c = map.lower_bound_mut(std::ops::Bound::Included(&(p as usize)));
			if let Some(next) = c.peek_next() {
				assert!(*next.0 >= (p as usize) + layout.size());
			}
			c.insert_after(p as usize, layout).unwrap();
		}
	}

	fn track_dealloc(&self, p: *mut u8, layout: Layout) {
		let mut map = self.map.lock().unwrap();
		match map.entry(p as usize) {
			std::collections::btree_map::Entry::Vacant(_) => {
				panic!("Address {p:p} was deallocated without being allocated")
			}
			std::collections::btree_map::Entry::Occupied(entry) => {
				assert_eq!(&layout, entry.get());
				entry.remove();
			}
		}
	}
}

unsafe impl<A: GlobalAlloc> GlobalAlloc for CheckedAllocator<A> {
	unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
		let p = unsafe { self.allocator.alloc(layout) };
		self.track_alloc(p, layout);
		p
	}

	unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
		self.track_dealloc(ptr, layout);
		unsafe { self.allocator.dealloc(ptr, layout) }
	}

	unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
		let p = unsafe { self.allocator.alloc_zeroed(layout) };
		self.track_alloc(p, layout);

		if !p.is_null() {
			for p in (0..layout.size()).map(|i| unsafe { p.byte_add(i) }) {
				assert_eq!(unsafe { p.cast::<u8>().read() }, 0u8);
			}
		}

		p
	}

	unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
		self.track_dealloc(ptr, layout);
		let p = unsafe { self.allocator.realloc(ptr, layout, new_size) };
		let new_layout = Layout::from_size_align(new_size, layout.align()).unwrap();
		self.track_alloc(p, new_layout);
		p
	}
}

/// Fills an allocation with a per-allocation pattern.
///
/// The pattern covers every byte (including the tail that does not fill a whole `usize`), so a
/// later check detects both lost data and blocks that are smaller than the allocator claims.
fn fill_pattern(p: NonNull<u8>, size: usize, marker: usize) {
	for i in 0..size {
		let shift = (i % size_of::<usize>()) * 8;
		unsafe { p.as_ptr().add(i).write((marker >> shift) as u8) };
	}
}

/// Verifies that an allocation still contains the pattern written by [`fill_pattern`].
fn check_pattern(p: NonNull<u8>, size: usize, marker: usize) {
	for i in 0..size {
		let shift = (i % size_of::<usize>()) * 8;
		let expected = (marker >> shift) as u8;
		let actual = unsafe { p.as_ptr().add(i).read() };
		assert_eq!(actual, expected, "data corrupted at offset {i} of {size}");
	}
}

#[test]
fn main() {
	const ITERATIONS: u64 = 100_000;

	let mut rng = rand_chacha::ChaChaRng::seed_from_u64(u64::from_be_bytes(*b"emmaEMMA"));

	let operation_dist = Uniform::new(0, 100).unwrap();
	let size_dist = Exp::<f64>::new(0.00075).unwrap();
	// Sizes at the small/medium and medium/large class boundaries. The exponential distribution
	// rarely hits these exact values, yet they are where the realloc dispatch is most delicate.
	let boundary_sizes = [
		1usize, 7, 8, 9, 15, 16, 17, 503, 504, 505, 511, 512, 513, 7167, 7168, 7169, 8192,
	];

	unsafe {
		let mut objs: Vec<(NonNull<u8>, Layout, usize)> = Vec::new();
		let mut next_marker = 0usize;
		for _ in 0..ITERATIONS {
			let operation = operation_dist.sample(&mut rng);

			if objs.is_empty() || operation < 40 {
				// alloc
				let size = size_dist.sample(&mut rng).clamp(1., 10000.) as usize;
				let layout = Layout::from_size_align(size, 8).unwrap();
				let p = NonNull::new(EMMA.alloc(layout)).unwrap();
				assert_eq!(p.as_ptr() as usize % layout.align(), 0);
				next_marker = next_marker.wrapping_add(0x9e37_79b9_7f4a_7c15u64 as usize);
				fill_pattern(p, layout.size(), next_marker);
				objs.push((p, layout, next_marker));
			} else if operation < 70 {
				// realloc
				let i = rng.random_range(0..objs.len());
				let (p, layout, marker) = objs[i];
				let new_size = if rng.random_bool(0.1) {
					boundary_sizes[rng.random_range(0..boundary_sizes.len())]
				} else {
					size_dist.sample(&mut rng).clamp(1., 10000.) as usize
				};
				let new_layout = Layout::from_size_align(new_size, layout.align()).unwrap();

				let new_p = NonNull::new(EMMA.realloc(p.as_ptr(), layout, new_size)).unwrap();
				assert_eq!(new_p.as_ptr() as usize % new_layout.align(), 0);

				// `realloc` must preserve the first `min(old, new)` bytes.
				check_pattern(new_p, layout.size().min(new_size), marker);
				// The entire new allocation must be writable. Refilling it also re-establishes the
				// pattern for any later realloc or dealloc of this object.
				fill_pattern(new_p, new_layout.size(), marker);

				objs[i] = (new_p, new_layout, marker);
			} else {
				// dealloc
				let i = rng.random_range(0..objs.len());
				let (p, layout, marker) = objs[i];
				check_pattern(p, layout.size(), marker);
				EMMA.dealloc(p.as_ptr(), layout);
				objs.swap_remove(i);
			}
		}

		for (p, layout, marker) in objs.into_iter() {
			check_pattern(p, layout.size(), marker);
			EMMA.dealloc(p.as_ptr(), layout);
		}
	}
}
