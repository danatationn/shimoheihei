// this could all be moved in lib.rs . but idk honestly

const N: usize = 624;
const M: usize = 397;
const DEFAULT_SEED: u32 = 4357;
const MATRIX_A: u32 = 0x9908B0DF; // constant vector a
const UPPER_MASK: u32 = 0x80000000; // most significant w-r bits
const LOWER_MASK: u32 = 0x7FFFFFFF; // least significant r bits
const TEMPERING_MASK_B: u32 = 0x9d2c5680;
const TEMPERING_MASK_C: u32 = 0xefc60000;

pub struct MersenneTwister {
    pub state_array: [u32; N],
    pub mt_index: usize,
}

/// This is a reimplentation of the 29-10-99 variant of MT19937 which is used in Cs2
/// https://www.math.sci.hiroshima-u.ac.jp/m-mat/MT/VERSIONS/C-LANG/991029/mt19937int.c
impl MersenneTwister {
    pub fn new() -> Self {
        // mti==N+1 means mt[N] is not initialized
        Self {
            state_array: [0u32; N],
            mt_index: N + 1,
        }
    }

    pub fn from_seed(mut seed: u32) -> Self {
        let mut state_array = [0u32; N];

        for n in state_array.iter_mut().take(N) {
            *n = seed & 0xFFFF0000;
            seed = seed.wrapping_mul(69069).wrapping_add(1);
            *n |= (seed & 0xFFFF0000).wrapping_shr(16);
            seed = seed.wrapping_mul(69069).wrapping_add(1);
        }

        Self {
            state_array,
            mt_index: N,
        }
    }

    pub fn from_state_array(state_array: [u32; N]) -> Self {
        Self {
            state_array,
            mt_index: N,
        }
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut number: u32;
        let mag01 = [0x0, MATRIX_A];

        if self.mt_index >= N {
            let mut i: usize = 0;

            if self.mt_index == N + 1 {
                // if from_seed() has not been called a default initial seed is used
                let temp_mt = MersenneTwister::from_seed(DEFAULT_SEED);
                self.mt_index = temp_mt.mt_index;
                self.state_array = temp_mt.state_array;
            }

            while i < N - M {
                number = (self.state_array[i] & UPPER_MASK) | (self.state_array[i + 1] & LOWER_MASK);
                self.state_array[i] = self.state_array[i + M] ^ number.wrapping_shr(1) ^ mag01[(number & 0x1) as usize];
                i += 1;
            }
            while i < N - 1 {
                number = (self.state_array[i] & UPPER_MASK) | (self.state_array[i + 1] & LOWER_MASK);
                self.state_array[i] = self.state_array[i.wrapping_add(M.wrapping_sub(N))]
                    ^ number.wrapping_shr(1)
                    ^ mag01[(number & 0x1) as usize];
                i += 1;
            }
            number = (self.state_array[N - 1] & UPPER_MASK) | (self.state_array[0] & LOWER_MASK);
            self.state_array[N - 1] = self.state_array[M - 1] ^ number.wrapping_shr(1) ^ mag01[(number & 0x1) as usize];
            self.mt_index = 0;
        }

        number = self.state_array[self.mt_index];
        self.mt_index += 1;
        number ^= number.wrapping_shr(11);
        number ^= number.wrapping_shl(7) & TEMPERING_MASK_B;
        number ^= number.wrapping_shl(15) & TEMPERING_MASK_C;
        number ^= number.wrapping_shr(18);

        number
    }
}

impl Default for MersenneTwister {
    fn default() -> Self {
        Self::new()
    }
}

/// clone of trigger_segfault's c# code
pub fn beaufort_cipher(mut text: [u8; 64], mut key: usize) -> [u8; 64] {
    const LENGTH: usize = 52;
    const FWD: &[u8; LENGTH] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    const REV: &[u8; LENGTH] = b"zyxwvutsrqponmlkjihgfedcbaZYXWVUTSRQPONMLKJIHGFEDCBA";

    for (i, char) in text.into_iter().enumerate() {
        let mut out = char;

        if char.is_ascii_alphabetic() {
            let mut index = 0usize;
            let mut index2 = key;

            while REV[index2 % LENGTH] != char {
                if REV[(key + index + 1) % LENGTH] == char {
                    index += 1;
                    break;
                }
                if REV[(key + index + 2) % LENGTH] == char {
                    index += 2;
                    break;
                }
                if REV[(key + index + 3) % LENGTH] == char {
                    index += 3;
                    break;
                }

                index += 4;
                index2 += 4;

                if index >= LENGTH {
                    break;
                }
            }

            if index < LENGTH {
                out = FWD[index];
            }
        }

        text[i] = out;
        key = key.wrapping_add(1);
    }

    text
}

pub fn generate_toc_seed(bytes: &Vec<u8>) -> u32 {
    const MAGIC: u32 = 0x04C11DB7;
    let mut toc_seed: u32 = 0xFFFFFFFF;

    for byte in bytes {
        toc_seed ^= (*byte as u32) << 24;
        for _ in 0..8 {
            if (toc_seed & 0x80000000) != 0 {
                toc_seed <<= 1;
                toc_seed ^= MAGIC;
            } else {
                toc_seed <<= 1;
            }
        }
        toc_seed = !toc_seed;
    }

    toc_seed
}

pub struct BitReader<'a> {
    data: &'a [u8],
    bit_pos: usize,
    byte_pos: usize,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            bit_pos: 0,
            byte_pos: 0,
        }
    }

    pub fn read_bit(&mut self) -> bool {
        if self.byte_pos >= self.data.len() {
            return false;
        }

        let byte = self.data[self.byte_pos];
        let bit = (byte >> self.bit_pos) & 1;

        self.bit_pos += 1;
        if self.bit_pos >= 8 {
            self.bit_pos = 0;
            self.byte_pos += 1;
        }

        bit != 0
    }

    pub fn read_elias_gamma(&mut self) -> Option<usize> {
        let mut digits = 0;
        while !self.read_bit() {
            digits += 1;
            if digits > 32 {
                return None;
            }
        }

        let mut value = 1 << digits;
        for i in (0..digits).rev() {
            if self.read_bit() {
                value |= 1 << i;
            }
        }

        Some(value as usize)
    }
}

pub fn unpack_value(n: u8) -> u8 {
    if (n & 1) == 1 { (n >> 1) ^ 0xFF } else { n >> 1 }
}
