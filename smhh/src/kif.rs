use crate::crypt::{MersenneTwister, beaufort_cipher};
use blowfish::{
    BlowfishLE,
    cipher::{BlockDecrypt, KeyInit, consts::U8, generic_array::GenericArray},
};
use encoding_rs::SHIFT_JIS;
use memmap2::Mmap;
use std::io::Cursor;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    sync::Arc,
};
use thiserror::Error;

// kclib Intergrated File

#[derive(Debug)]
pub struct Kif {
    entries: Vec<KifEntry>,
    blowfish_key: Option<[u8; 4]>,
    blowfish: Option<Arc<BlowfishLE>>,
    toc_seed: Option<u32>,
    mmap: Option<Arc<Mmap>>,
    is_encrypted: bool,
}

#[derive(Error, Debug)]
pub enum KifError {
    #[error("KIF has the wrong signature! Expected \"KIF\\0\", got ({0:?})")]
    InvalidSignature([u8; 4]),
    #[error("Io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("TODO")]
    NoArchiveData,
    #[error("Entry error: {0}")]
    Entry(#[from] KifEntryError),
}

impl Kif {
    pub fn from_file(file: &File, toc_seed: Option<u32>) -> Result<Self, KifError> {
        let mmap = unsafe { Mmap::map(file)? };
        let mut cursor = Cursor::new(&mmap);
        let mut kif = Self::from_reader(&mut cursor, toc_seed)?;
        kif.mmap = Some(Arc::new(mmap));

        Ok(kif)
    }

    pub fn from_bytes(bytes: &[u8], toc_seed: Option<u32>) -> Result<Self, KifError> {
        Self::from_reader(&mut Cursor::new(bytes), toc_seed)
    }

    pub fn from_reader<R: Read + Seek>(reader: &mut R, toc_seed: Option<u32>) -> Result<Self, KifError> {
        let mut signature = [0u8; 4];
        reader.read_exact(&mut signature)?;
        if &signature != b"KIF\0" {
            return Err(KifError::InvalidSignature(signature));
        }

        let entry_count = reader.read_le::<u32>()?;
        let mut entries: Vec<KifEntry> = Vec::with_capacity(entry_count as usize);

        let mut blowfish: Option<Arc<BlowfishLE>> = None;
        let mut blowfish_key: Option<[u8; 4]> = None;
        let mut is_encrypted: bool = false;

        for i in 0..entry_count {
            let mut entry = KifEntry::from(reader, i, blowfish.clone())?;

            if i == 0 && entry.is_key_entry() {
                is_encrypted = true;

                let mut mt = MersenneTwister::from_seed(entry.length);
                blowfish_key = Some(mt.next_u32().to_le_bytes());
                let blowfish_inst = BlowfishLE::new_from_slice(&blowfish_key.unwrap()).expect("4-byte key");
                blowfish = Some(Arc::new(blowfish_inst));
            }

            if blowfish.is_some()
                && let Some(toc_seed) = toc_seed
            {
                entry.deobfuscate_file_name(toc_seed);
            }
            entries.push(entry);
        }

        Ok(Kif {
            entries,
            blowfish_key,
            blowfish,
            toc_seed,
            mmap: None,
            is_encrypted,
        })
    }

    pub fn deobfuscate_entries(&mut self, toc_seed: u32) {
        self.toc_seed = Some(toc_seed);

        if let Some(blowfish) = &self.blowfish {
            for entry in &mut self.entries {
                if entry.name_is_deobfuscated() {
                    continue;
                }
                entry.blowfish = Some(Arc::clone(blowfish));
                entry.deobfuscate_file_name(toc_seed);
            }
        }
    }

    pub fn extract_entry_from_file(&self, entry: &KifEntry) -> Result<Vec<u8>, KifError> {
        let Some(bytes) = self.mmap.as_ref().map(|mmap| &mmap[..]) else {
            return Err(KifError::NoArchiveData);
        };

        Ok(entry.extract_from_bytes(bytes)?)
    }

    pub fn entries(&self) -> Vec<KifEntry> {
        self.entries.clone()
    }

    pub fn toc_seed(&self) -> Option<u32> {
        self.toc_seed
    }

    pub fn is_encrypted(&self) -> bool {
        self.is_encrypted
    }

    pub fn blowfish_key(&self) -> Option<u32> {
        self.blowfish_key.map(u32::from_le_bytes)
    }
}

#[derive(Debug, Clone)]
pub struct KifEntry {
    index: u32,
    file_name_raw: [u8; 64],
    file_name: Option<[u8; 64]>,
    offset: u32,
    length: u32,
    blowfish: Option<Arc<BlowfishLE>>,
    name_is_deobfuscated: bool,
    info_is_deobfuscated: bool,
}

#[derive(Error, Debug)]
pub enum KifEntryError {
    #[error("Tried reading data from __key__.dat")]
    KeyData(),
    #[error("KIF entry number {0} has corrupt header values")]
    CorruptHeader(u32),

    #[error("Io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Slice error: {0}")]
    Slice(#[from] std::array::TryFromSliceError),
}

impl KifEntry {
    pub fn from<R: Read + Seek>(
        reader: &mut R,
        index: u32,
        blowfish: Option<Arc<BlowfishLE>>,
    ) -> Result<KifEntry, KifEntryError> {
        reader.seek(SeekFrom::Start(8 + (8 + 64) * index as u64))?;
        let mut file_name_raw = [0u8; 64];
        reader.read_exact(&mut file_name_raw)?;
        let offset = reader.read_le::<u32>()?;
        let length = reader.read_le::<u32>()?;

        let mut entry = KifEntry {
            index,
            file_name_raw,
            file_name: None,
            offset,
            length,
            blowfish: None,
            name_is_deobfuscated: false,
            info_is_deobfuscated: false,
        };

        if let Some(blowfish) = blowfish {
            entry.blowfish = Some(Arc::clone(&blowfish));
            entry.deobfuscate_info(Arc::clone(&blowfish))?;
        }

        Ok(entry)
    }

    pub fn deobfuscate_file_name(&mut self, toc_seed: u32) {
        if self.is_key_entry() || self.name_is_deobfuscated() {
            return;
        }

        let mut mt = MersenneTwister::from_seed(toc_seed.wrapping_add(self.index));
        let key = mt.next_u32();
        let shift = ((key >> 24) as u8)
            .wrapping_add((key >> 16) as u8)
            .wrapping_add((key >> 8) as u8)
            .wrapping_add(key as u8) as usize;
        self.file_name = Some(beaufort_cipher(self.file_name_raw, shift));
        self.name_is_deobfuscated = true;
    }

    pub fn deobfuscate_info(&mut self, blowfish: Arc<BlowfishLE>) -> Result<(), KifEntryError> {
        if self.info_is_deobfuscated() {
            return Ok(());
        }

        self.offset = self.offset.wrapping_add(self.index);

        let mut table_bytes = [0u8; 8];
        table_bytes[0..4].copy_from_slice(&self.offset.to_le_bytes());
        table_bytes[4..8].copy_from_slice(&self.length.to_le_bytes());

        let mut block = GenericArray::clone_from_slice(&table_bytes);
        blowfish.decrypt_block(&mut block);

        let decrypted_bytes = block.as_slice();
        self.offset = u32::from_le_bytes(decrypted_bytes[0..4].try_into()?);
        self.length = u32::from_le_bytes(decrypted_bytes[4..8].try_into()?);

        self.info_is_deobfuscated = true;

        Ok(())
    }

    fn checked_range(&self) -> Result<(usize, usize), KifEntryError> {
        let start = self.offset as usize;
        let end = start
            .checked_add(self.length as usize)
            .ok_or(KifEntryError::CorruptHeader(self.index))?;

        Ok((start, end))
    }

    fn decrypt_blowfish_in_place(&self, bytes: &mut [u8]) {
        let Some(blowfish) = &self.blowfish else {
            return;
        };

        let full_blocks = bytes.len() / 8;
        if full_blocks == 0 {
            return;
        }

        let blocks =
            unsafe { std::slice::from_raw_parts_mut(bytes.as_mut_ptr() as *mut GenericArray<u8, U8>, full_blocks) };

        blowfish.decrypt_blocks(blocks);
    }

    pub fn extract_from_reader<R: Read + Seek>(&self, reader: &mut R) -> Result<Vec<u8>, KifEntryError> {
        if self.file_name_raw.starts_with(b"__key__.dat") {
            return Err(KifEntryError::KeyData());
        }

        let (start, _) = self.checked_range()?;

        reader.seek(SeekFrom::Start(start as u64))?;
        let mut data = vec![0; self.length as usize];
        reader.read_exact(&mut data)?;

        self.decrypt_blowfish_in_place(&mut data);

        Ok(data)
    }

    pub fn extract_from_bytes(&self, bytes: &[u8]) -> Result<Vec<u8>, KifEntryError> {
        if self.file_name_raw.starts_with(b"__key__.dat") {
            return Err(KifEntryError::KeyData());
        }

        let (start, end) = self.checked_range()?;
        if end > bytes.len() {
            return Err(KifEntryError::CorruptHeader(self.index));
        }

        let mut data = bytes
            .get(start..end)
            .ok_or(KifEntryError::CorruptHeader(self.index))?
            .to_vec();

        self.decrypt_blowfish_in_place(&mut data);

        Ok(data)
    }

    pub fn file_name(&self) -> Option<String> {
        let name_arr = if let Some(file_name) = self.file_name {
            file_name
        } else {
            self.file_name_raw
        };

        let end = name_arr.iter().position(|&b| b == 0).unwrap_or(name_arr.len());

        let (cow, _encoding_used, had_errors) = SHIFT_JIS.decode(&name_arr[..end]);

        if had_errors {
            return None;
        }

        Some(cow.to_string())
    }

    pub fn index(&self) -> u32 {
        self.index
    }

    pub fn name_is_deobfuscated(&self) -> bool {
        self.name_is_deobfuscated
    }

    pub fn info_is_deobfuscated(&self) -> bool {
        self.info_is_deobfuscated
    }
    
    pub fn is_key_entry(&self) -> bool {
        if let Some(file_name) = self.file_name() {
            file_name.to_lowercase() == "__key__.dat"
        } else {
            // if the name is invalid then cs2 won't read the archive as encrypted
            false
        }
    }

    pub fn is_encrypted(&self) -> bool {
        self.blowfish.is_some()
    }
}
