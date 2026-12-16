use crate::SqliteStorageError as Error;

const PREFIX: &str = "rustsomnia:dpapi:v1:";

pub fn seal(value: String) -> Result<String, Error> {
    #[cfg(not(windows))]
    return Ok(value);
    #[cfg(windows)]
    {
        let bytes = crypt(value.into_bytes(), true)?;
        let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        Ok(format!("{PREFIX}{hex}"))
    }
}
pub fn open(value: String) -> Result<String, Error> {
    let Some(hex) = value.strip_prefix(PREFIX) else {
        return Ok(value);
    };
    #[cfg(not(windows))]
    {
        let _ = hex;
        Err(Error::Corrupted(
            "Open protected fields with the original Windows account".into(),
        ))
    }
    #[cfg(windows)]
    {
        let invalid = || Error::Corrupted("Invalid protected field".into());
        if !hex.is_ascii() || hex.len() % 2 != 0 {
            return Err(invalid());
        }
        let bytes = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| invalid()))
            .collect::<Result<Vec<_>, _>>()?;
        String::from_utf8(crypt(bytes, false)?).map_err(|_| invalid())
    }
}
#[cfg(windows)]
pub(crate) fn crypt(mut bytes: Vec<u8>, encrypt: bool) -> Result<Vec<u8>, Error> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes
            .len()
            .try_into()
            .map_err(|_| Error::Corrupted("Field too long".into()))?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    // DPAPI reads input synchronously and returns an owned LocalAlloc buffer.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(Error::Corrupted(format!(
                "Windows data protection: {}",
                std::io::Error::last_os_error()
            )));
        }
        let data = if output.cbData == 0 {
            Vec::new()
        } else {
            std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec()
        };
        LocalFree(output.pbData.cast());
        Ok(data)
    }
}
#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn protected_roundtrip() {
        for value in ["", "token", "Привет!"] {
            let encrypted = super::seal(value.to_owned()).unwrap();
            assert_ne!(encrypted, value);
            assert_eq!(super::open(encrypted).unwrap(), value);
        }
    }
}
