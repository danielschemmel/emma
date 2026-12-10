use core::ffi::c_int;

use const_format::assertc_eq;

pub type Pid = u32;
pub type Tid = u32;

assertc_eq!(linux_raw_sys::general::__kernel_pid_t::BITS, u32::BITS);

pub fn getpid() -> Pid {
	unsafe {
		let ret = syscalls::syscall!(syscalls::Sysno::getpid);
		// emma assumes that `getpid` always succeeds. Under normal circumstances this is always the case, but, e.g., a
		// seccomp filter may cause different behavior.
		ret.expect("Unexpected `getpid` failure") as Pid
	}
}

pub fn gettid() -> Tid {
	unsafe {
		let ret = syscalls::syscall!(syscalls::Sysno::gettid);
		// emma assumes that `gettid` always succeeds. Under normal circumstances this is always the case, but, e.g., a
		// seccomp filter may cause different behavior.
		ret.expect("Unexpected `gettid` failure") as Tid
	}
}

pub unsafe fn kill(pid: c_int, sig: c_int) -> Result<(), syscalls::Errno> {
	syscalls::syscall!(syscalls::Sysno::kill, pid, sig).map(|ret| {
		debug_assert_eq!(ret, 0);
	})
}
