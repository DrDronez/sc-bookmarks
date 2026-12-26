//! Windows Credential Manager backend for the telemetry passphrase.
//!
//! Stores the passphrase as a generic credential (CRED_TYPE_GENERIC) under the
//! target name `sc-bookmarks/telemetry-passphrase`, persisted per user on this
//! machine (CRED_PERSIST_LOCAL_MACHINE). Windows encrypts credential blobs with
//! DPAPI for the signed-in user. The secret is never written to sc-bookmarks
//! config files, git or logs. On non-Windows hosts this backend reports that it
//! is unavailable.

use crate::passphrase::CredentialStore;

/// Credential Manager target name for the telemetry passphrase.
pub const WINDOWS_CREDENTIAL_TARGET: &str = "sc-bookmarks/telemetry-passphrase";

/// Windows Credential Manager implementation of [`CredentialStore`].
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsCredentialStore;

/// True when this build has a working OS credential store (Windows only).
pub const fn os_store_available() -> bool {
    cfg!(windows)
}

/// The platform credential store, or `None` where none is implemented.
pub fn platform_store() -> Option<std::sync::Arc<dyn CredentialStore>> {
    #[cfg(windows)]
    {
        Some(std::sync::Arc::new(WindowsCredentialStore))
    }
    #[cfg(not(windows))]
    {
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::WindowsCredentialStore;
    use crate::passphrase::CredentialStore;
    use std::ffi::c_void;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND};
    use windows_sys::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
        CRED_TYPE_GENERIC,
    };
    use zeroize::Zeroize;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn target_name(service: &str, account: &str) -> String {
        // One fixed target for the telemetry passphrase; service/account are kept
        // in the trait for the in-memory fake and future entries.
        let _ = (service, account);
        super::WINDOWS_CREDENTIAL_TARGET.to_owned()
    }

    impl CredentialStore for WindowsCredentialStore {
        fn read(&self, service: &str, account: &str) -> Result<Option<String>, String> {
            let target = wide(&target_name(service, account));
            let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
            let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                return if err == ERROR_NOT_FOUND {
                    Ok(None)
                } else {
                    Err(format!("CredReadW failed (error {err})"))
                };
            }
            if cred.is_null() {
                return Ok(None);
            }
            let result = unsafe {
                let c = &*cred;
                let len = c.CredentialBlobSize as usize;
                let out = if len == 0 || c.CredentialBlob.is_null() {
                    Ok(None)
                } else {
                    let bytes = std::slice::from_raw_parts(c.CredentialBlob, len);
                    // Stored as UTF-8 by `write`.
                    match std::str::from_utf8(bytes) {
                        Ok(s) => Ok(Some(s.to_owned())),
                        Err(_) => {
                            // Tolerate UTF-16 blobs written by other tools.
                            if len % 2 == 0 {
                                let units: Vec<u16> = bytes
                                    .chunks_exact(2)
                                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                                    .collect();
                                String::from_utf16(&units)
                                    .map(Some)
                                    .map_err(|_| "saved credential is not valid text".to_owned())
                            } else {
                                Err("saved credential is not valid text".to_owned())
                            }
                        }
                    }
                };
                CredFree(cred as *const c_void);
                out
            };
            result
        }

        fn write(&self, service: &str, account: &str, secret: &str) -> Result<(), String> {
            let mut target = wide(&target_name(service, account));
            let mut user = wide("sc-bookmarks");
            let mut blob = secret.as_bytes().to_vec();
            let cred = CREDENTIALW {
                Flags: 0,
                Type: CRED_TYPE_GENERIC,
                TargetName: target.as_mut_ptr(),
                Comment: std::ptr::null_mut(),
                LastWritten: unsafe { std::mem::zeroed() },
                CredentialBlobSize: blob.len() as u32,
                CredentialBlob: blob.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                AttributeCount: 0,
                Attributes: std::ptr::null_mut(),
                TargetAlias: std::ptr::null_mut(),
                UserName: user.as_mut_ptr(),
            };
            let ok = unsafe { CredWriteW(&cred, 0) };
            let err = if ok == 0 { Some(unsafe { GetLastError() }) } else { None };
            blob.zeroize();
            match err {
                Some(e) => Err(format!("CredWriteW failed (error {e})")),
                None => Ok(()),
            }
        }

        fn delete(&self, service: &str, account: &str) -> Result<(), String> {
            let target = wide(&target_name(service, account));
            let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                if err != ERROR_NOT_FOUND {
                    return Err(format!("CredDeleteW failed (error {err})"));
                }
            }
            Ok(())
        }
    }
}

#[cfg(not(windows))]
impl CredentialStore for WindowsCredentialStore {
    fn read(&self, _service: &str, _account: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn write(&self, _service: &str, _account: &str, _secret: &str) -> Result<(), String> {
        Err("Windows Credential Manager is only available on Windows".into())
    }
    fn delete(&self, _service: &str, _account: &str) -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_name_matches_spec() {
        assert_eq!(WINDOWS_CREDENTIAL_TARGET, "sc-bookmarks/telemetry-passphrase");
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_store_is_unavailable_and_never_stores() {
        assert!(!os_store_available());
        assert!(platform_store().is_none());
        let s = WindowsCredentialStore;
        assert_eq!(s.read("a", "b").unwrap(), None);
        assert!(s.write("a", "b", "x").is_err());
    }
}
