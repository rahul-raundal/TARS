//! Secrets in the credential store of Windows, which encrypts them for the
//! user. They stay on this computer. Each call waits for Windows.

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
use zeroize::{Zeroize as _, Zeroizing};

#[derive(Debug, thiserror::Error)]
#[error("the credential store of Windows refused")]
pub struct CredentialError(#[from] windows::core::Error);

/// Keeps `secret` under `name`, in place of an older one. Windows takes up to
/// 2,560 bytes.
#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
pub fn save_secret(name: &str, secret: &[u8]) -> Result<(), CredentialError> {
    let name = HSTRING::from(name);
    let too_long = |_| windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG);
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(name.as_ptr().cast_mut()),
        CredentialBlobSize: u32::try_from(secret.len()).map_err(too_long)?,
        CredentialBlob: secret.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    // SAFETY: the name ends in zero, and the length is that of the secret. Both
    // outlive the call, which only reads them.
    unsafe { CredWriteW(&raw const credential, 0) }?;
    Ok(())
}

/// The secret under `name`, if there is one.
#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
pub fn read_secret(name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, CredentialError> {
    let mut found = std::ptr::null_mut();
    // SAFETY: `found` is a valid place for the pointer that Windows gives.
    let result = unsafe {
        CredReadW(
            &HSTRING::from(name),
            CRED_TYPE_GENERIC,
            None,
            &raw mut found,
        )
    };
    match result {
        Ok(()) => {}
        Err(error) if error.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(None),
        Err(error) => return Err(error.into()),
    }
    // SAFETY: after success `found` points to a credential that is ours until
    // `CredFree`, and nothing uses it after that. An empty one may have no bytes.
    let secret = unsafe {
        let credential = &*found;
        let length = credential.CredentialBlobSize as usize;
        let secret = if credential.CredentialBlob.is_null() || length == 0 {
            Zeroizing::default()
        } else {
            let bytes = std::slice::from_raw_parts_mut(credential.CredentialBlob, length);
            let secret = Zeroizing::new(bytes.to_vec());
            bytes.zeroize();
            secret
        };
        CredFree(found.cast_const().cast());
        secret
    };
    Ok(Some(secret))
}

/// Forgets the secret under `name`. Fine if there is none.
#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
pub fn delete_secret(name: &str) -> Result<(), CredentialError> {
    // SAFETY: the name ends in zero and outlives the call.
    match unsafe { CredDeleteW(&HSTRING::from(name), CRED_TYPE_GENERIC, None) } {
        Err(error) if error.code() != ERROR_NOT_FOUND.to_hresult() => Err(error.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_kept_replaced_and_forgotten() {
        let name = format!("Tars/test-{}", std::process::id());
        assert!(read_secret(&name).unwrap().is_none());
        save_secret(&name, b"one").unwrap();
        save_secret(&name, "zwei \0 é".as_bytes()).unwrap();
        let kept = read_secret(&name).unwrap().unwrap();
        assert_eq!(kept.as_slice(), "zwei \0 é".as_bytes());
        save_secret(&name, b"").unwrap();
        assert!(read_secret(&name).unwrap().unwrap().is_empty());
        delete_secret(&name).unwrap();
        delete_secret(&name).unwrap();
        assert!(read_secret(&name).unwrap().is_none());
        assert!(save_secret(&name, &[0; 5000]).is_err());
    }
}
