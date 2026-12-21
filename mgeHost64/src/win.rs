use std::ptr::null;

use windows_sys::Win32::Foundation::{
    CloseHandle, FALSE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_ABANDONED_0, WAIT_FAILED, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{CreateMutexA, ReleaseMutex, WaitForSingleObject};

use crate::error::HostError;

pub struct NamedMutex {
    handle: OwnedHandle,
}

impl NamedMutex {
    pub fn create(name: &str) -> Result<Self, HostError> {
        let mut bytes = name.as_bytes().to_vec();
        bytes.push(0);
        let handle = unsafe { CreateMutexA(null(), FALSE, bytes.as_ptr()) };
        if handle.is_null() {
            return Err(HostError::win32("CreateMutexA failed", unsafe { GetLastError() }));
        }
        Ok(Self {
            handle: OwnedHandle(handle),
        })
    }

    pub fn try_acquire(&self) -> Result<Option<NamedMutexGuard<'_>>, HostError> {
        self.acquire_for(0)
    }

    pub fn acquire_for(&self, milliseconds: u32) -> Result<Option<NamedMutexGuard<'_>>, HostError> {
        match unsafe { WaitForSingleObject(self.handle.raw(), milliseconds) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED_0 => Ok(Some(NamedMutexGuard { mutex: self })),
            WAIT_TIMEOUT => Ok(None),
            WAIT_FAILED => Err(HostError::win32("WaitForSingleObject failed", unsafe { GetLastError() })),
            _ => Err(HostError::win32("WaitForSingleObject returned unexpected status", unsafe {
                GetLastError()
            })),
        }
    }
}

pub struct NamedMutexGuard<'a> {
    mutex: &'a NamedMutex,
}

impl Drop for NamedMutexGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.mutex.handle.raw());
        }
    }
}

pub struct OwnedHandle(pub HANDLE);

impl OwnedHandle {
    pub fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe { CloseHandle(self.0) };
        }
    }
}
