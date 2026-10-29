use core::sync::atomic::{AtomicBool, Ordering};

use lock_api::{GuardSend, RawMutex};

use super::syscalls::sched_yield;

#[derive(Debug)]
pub struct RawSpinlock {
	lock: AtomicBool,
}

unsafe impl RawMutex for RawSpinlock {
	#[allow(clippy::declare_interior_mutable_const)]
	const INIT: RawSpinlock = RawSpinlock {
		lock: AtomicBool::new(false),
	};

	type Guard = lock_api::GuardSend;

	#[inline]
	fn is_locked(&self) -> bool {
		self.lock.load(Ordering::Relaxed)
	}

	#[inline]
	fn lock(&self) -> Self::Guard {
		loop {
			if let Some(guard) = self.try_lock() {
				return guard;
			} else {
				sched_yield();
			}
		}
	}

	#[inline]
	fn try_lock(&self) -> Option<Self::Guard> {
		self
			.lock
			.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
			.is_ok()
			.then(Self::Guard::new)
	}

	#[inline]
	unsafe fn unlock(&self, _guard: Self::Guard) {
		self.lock.store(false, Ordering::Release);
	}
}

pub type Spinlock<T> = lock_api::Mutex<RawSpinlock, T>;
pub type SpinlockGuard<'a, T> = lock_api::MutexGuard<'a, RawSpinlock, T>;
