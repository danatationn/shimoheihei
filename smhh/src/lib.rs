#![feature(read_le)]
use std::io::Read;

pub mod anm;
pub mod crypt;
pub mod cst;
pub mod cstl;
pub mod fes;
pub mod hg3;
pub mod kcs;
pub mod kif;
pub mod kx2;
pub mod pe;
pub mod zt;

pub trait ReadFF: Read + Sized {
    fn read_ffint(&mut self) -> std::io::Result<u32> {
        let mut value: u32 = 0;
        loop {
            let current = self.read_le::<u8>()?;
            value = value.wrapping_add(current as u32);
            if current != 0xFF {
                break;
            }
        }

        Ok(value)
    }

    fn read_ffstr(&mut self) -> std::io::Result<String> {
        let len = self.read_ffint()?;
        let mut string_buf = vec![0u8; len as usize];

        self.read_exact(&mut string_buf)?;

        String::from_utf8(string_buf).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
    }
}

impl<R: Read> ReadFF for R {}

// TODO add more tests

#[cfg(test)]
mod tests {
    use crate::crypt::{MersenneTwister, beaufort_cipher};

    #[test]
    fn beaufort() {
        let mut message = [0u8; 64];
        for (i, byte) in b"Hello!".iter().enumerate() {
            message[i] = *byte;
        }
        let key = 255;
        let encrypted = beaufort_cipher(message, key);
        let decrypted = beaufort_cipher(encrypted, key);
        assert_eq!(message, decrypted);
    }

    #[test]
    fn mersenne() {
        let mut mt = MersenneTwister::from_seed(4357);
        assert_eq!(mt.next_u32(), 2867219139);
        assert_eq!(mt.next_u32(), 1585203162);
        assert_eq!(mt.next_u32(), 3113124129);
    }
}
