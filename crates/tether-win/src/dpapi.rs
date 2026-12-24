//! Sealing with DPAPI: only this Windows user, on this PC, can open it again.

use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

/// Mixed into the seal so that other programs' plain DPAPI calls do not open it by
/// accident. It is not a secret.
const ENTROPY: &[u8] = b"app.tether.pc/clipboard-key/1";

pub struct Dpapi;

impl tether_clip::Protector for Dpapi {
    fn protect(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(plain)?;
        let entropy = blob(ENTROPY)?;
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: the input blobs point at live slices that Windows only reads.
        unsafe {
            CryptProtectData(&input, PCWSTR::null(), Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        }
        .map_err(|e| format!("Windows could not protect the key (code {:#x})", e.code().0))?;
        // SAFETY: `out` was just filled by a successful call.
        Ok(unsafe { take(out) })
    }

    fn unprotect(&self, sealed: &[u8]) -> Result<Vec<u8>, String> {
        let input = blob(sealed)?;
        let entropy = blob(ENTROPY)?;
        let mut out = CRYPT_INTEGER_BLOB::default();
        // SAFETY: as above.
        unsafe { CryptUnprotectData(&input, None, Some(&entropy), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out) }
            .map_err(|e| format!("Windows could not open the key (code {:#x})", e.code().0))?;
        // SAFETY: `out` was just filled by a successful call.
        Ok(unsafe { take(out) })
    }
}

fn blob(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
    let len = u32::try_from(data.len()).map_err(|_| "Too much to protect".to_string())?;
    Ok(CRYPT_INTEGER_BLOB { cbData: len, pbData: data.as_ptr().cast_mut() })
}

/// Copies Windows' answer, wipes it and gives the memory back.
///
/// # Safety
/// `out` must be the output of a successful DPAPI call, not yet freed.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if out.pbData.is_null() {
        return Vec::new();
    }
    unsafe {
        let copy = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        std::ptr::write_bytes(out.pbData, 0, out.cbData as usize);
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        copy
    }
}

#[cfg(test)]
mod tests {
    use super::Dpapi;
    use tether_clip::Protector;

    #[test]
    fn seals_and_opens_again_for_this_user() {
        let secret = [7u8; 32];
        let sealed = Dpapi.protect(&secret).unwrap();
        assert!(!sealed.windows(secret.len()).any(|w| w == secret));
        assert_eq!(Dpapi.unprotect(&sealed).unwrap(), secret);
        let mut broken = sealed.clone();
        let last = broken.len() - 1;
        broken[last] ^= 1;
        assert!(Dpapi.unprotect(&broken).is_err());
    }
}
