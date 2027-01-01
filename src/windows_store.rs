//! Hesap, Windows Kimlik Bilgileri Yöneticisi'nde durur.
use super::*;
use windows::{
    Win32::{
        Foundation::ERROR_NOT_FOUND,
        Security::Credentials::{
            CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree,
            CredReadW, CredWriteW,
        },
    },
    core::{HSTRING, PWSTR},
};

fn target() -> HSTRING {
    HSTRING::from(if cfg!(any(test, feature = "tls-test")) {
        "dev.padros.turna/session-test"
    } else {
        "dev.padros.turna/session-v1"
    })
}
pub fn read(_: &Platform) -> Result<Option<Vec<u8>>> {
    let mut found = std::ptr::null_mut();
    unsafe {
        match CredReadW(&target(), CRED_TYPE_GENERIC, None, &mut found) {
            Ok(()) => {
                let (at, size) = ((*found).CredentialBlob, (*found).CredentialBlobSize);
                let data = std::slice::from_raw_parts(at, size as usize).to_vec();
                CredFree(found as _);
                Ok(Some(data))
            }
            Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(None),
            Err(e) => Err(e.into()),
        }
    }
}
pub fn write(_: &Platform, data: &[u8]) -> Result<()> {
    let target = target();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_ptr() as _),
        CredentialBlobSize: data.len() as u32,
        CredentialBlob: data.as_ptr() as _,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    Ok(unsafe { CredWriteW(&credential, 0) }?)
}
pub fn forget(_: &Platform) -> Result<()> {
    match unsafe { CredDeleteW(&target(), CRED_TYPE_GENERIC, None) } {
        Err(e) if e.code() != ERROR_NOT_FOUND.to_hresult() => Err(e.into()),
        _ => Ok(()),
    }
}
