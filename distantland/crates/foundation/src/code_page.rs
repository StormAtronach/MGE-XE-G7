//! Text that the game has in the code page of Windows.

use windows_sys::Win32::Globalization::{CP_ACP, MultiByteToWideChar};

/// The text of bytes in the code page of this computer: a file name in Morrowind.ini, or the name of a
/// master in a plugin. The game opens files by these bytes, so they name the same file here.
pub fn decode(bytes: &[u8]) -> String {
    decode_as(CP_ACP, bytes)
}

fn decode_as(page: u32, bytes: &[u8]) -> String {
    if bytes.is_ascii() {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let length = i32::try_from(bytes.len()).expect("a name is short");
    // SAFETY: the input has `length` bytes, and without room for the output the function only counts.
    let count = unsafe { MultiByteToWideChar(page, 0, bytes.as_ptr(), length, std::ptr::null_mut(), 0) };
    let mut wide = vec![0u16; count as usize];
    // SAFETY: as above, and `wide` has room for `count` units.
    unsafe { MultiByteToWideChar(page, 0, bytes.as_ptr(), length, wide.as_mut_ptr(), count) };
    String::from_utf16_lossy(&wide)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_have_the_letters_of_their_code_page() {
        assert_eq!(decode(b"Morrowind.esm"), "Morrowind.esm");
        assert_eq!(decode(b""), "");
        assert_eq!(decode_as(1252, b"\xDCberland.esp"), "Überland.esp");
        assert_eq!(decode_as(1251, b"\xC4\xEE\xEC.esp"), "Дом.esp");
    }
}
