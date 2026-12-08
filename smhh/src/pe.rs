use blowfish::BlowfishLE;
use blowfish::cipher::generic_array::GenericArray;
use blowfish::cipher::{BlockDecrypt, KeyInit};
use encoding_rs::SHIFT_JIS;
use memmap2::Mmap;
use pelite::resources::Name;
use pelite::{FileMap, PeFile};
use std::ffi::OsStr;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::{fmt, fs};
use thiserror::Error;

use crate::crypt::generate_toc_seed;

pub struct Cs2Pe {
    pub cs2_version: String,
    pub key_code: Vec<u8>,
    pub v_code1: Vec<u8>,
    pub v_code2: Vec<u8>,
    pub toc_seed: u32,
}

/// Module for reading keys from the main Cs2 PEs

#[derive(Error, Debug)]
pub enum Cs2PeError {
    #[error("Io error: {0}")]
    IoError(#[from] std::io::Error),
    #[error("Pe error: {0}")]
    PeError(#[from] pelite::Error),
    #[error("Pe find error: {0}")]
    FindError(#[from] pelite::resources::FindError),
    #[error("Executable has no resources")]
    NoResources,
    #[error("Executable has no info")]
    NoInfo,
    #[error("Executable has no version")]
    NoVersion,
    #[error("Exectable has no language")]
    NoLanguage,
    #[error("Blowfish key is invalid!")]
    InvalidBlowfishKey,
    #[error("Invalid Cs2 PE!")]
    InvalidCs2Pe,
}

// todo: store the raw values as well; key_code can be made into a one liner
impl Cs2Pe {
    pub fn from_path<P: AsRef<Path>>(path: &P) -> Result<Self, Cs2PeError> {
        let map = FileMap::open(&path)?;
        let pe_file = PeFile::from_bytes(&map)?;
        Self::from_pe_file(pe_file)
    }

    pub fn from_file(file: &File) -> Result<Self, Cs2PeError> {
        let map = unsafe { Mmap::map(file)? };
        let pe_file = PeFile::from_bytes(&map)?;
        Self::from_pe_file(pe_file)
    }

    pub fn from_pe_file(pe_file: PeFile) -> Result<Self, Cs2PeError> {
        let valid = check_cs2_pe(&pe_file)?;
        if !valid {
            return Err(Cs2PeError::InvalidCs2Pe);
        }

        let resources = pe_file.resources().map_err(|_| Cs2PeError::NoResources)?;
        let info = resources.version_info().map_err(|_| Cs2PeError::NoInfo)?;
        let lang = info.translation().first().ok_or(Cs2PeError::NoLanguage)?;

        let cs2_version = info.value(*lang, "ProductVersion").ok_or(Cs2PeError::NoVersion)?;
        let key_code_res =
            resources.find_resource_ex(&[Name::Str("KEY_CODE"), Name::Str("KEY"), Name::Id(lang.lang_id as u32)])?;
        let v_code_res =
            resources.find_resource_ex(&[Name::Str("V_CODE"), Name::Str("DATA"), Name::Id(lang.lang_id as u32)])?;
        let v_code2_res =
            resources.find_resource_ex(&[Name::Str("V_CODE2"), Name::Str("DATA"), Name::Id(lang.lang_id as u32)])?;

        let mut key_code = key_code_res.to_vec();
        for byte in &mut key_code {
            *byte ^= 0xCD;
        }

        let blowfish = BlowfishLE::new_from_slice(&key_code).map_err(|_| Cs2PeError::InvalidBlowfishKey)?;

        // We're done using the KEY_CODE so we can convert it from SHIFT now
        // If it's NOT SHIFT/If it's malformed it will just fallback to the OG UTF8
        key_code = SHIFT_JIS.decode(&key_code).0.as_bytes().to_vec();

        let mut v_code1 = v_code_res.to_vec();
        for i in (0..v_code1.len()).step_by(8) {
            let chunk = &mut v_code1[i..i + 8];
            let mut block = GenericArray::clone_from_slice(chunk);
            blowfish.decrypt_block(&mut block);
            chunk.copy_from_slice(&block);
        }

        if let Some(pos) = v_code1.iter().position(|&byte| byte == 0) {
            v_code1.truncate(pos);
        }

        let mut v_code2 = v_code2_res.to_vec();
        for i in (0..v_code2.len()).step_by(8) {
            let chunk = &mut v_code2[i..i + 8];
            let mut block = GenericArray::clone_from_slice(chunk);
            blowfish.decrypt_block(&mut block);
            chunk.copy_from_slice(&block);
        }

        if let Some(pos) = v_code2.iter().position(|&byte| byte == 0) {
            v_code2.truncate(pos);
        }

        let toc_seed = generate_toc_seed(&v_code2);

        Ok(Cs2Pe {
            cs2_version,
            key_code,
            v_code1,
            v_code2,
            toc_seed,
        })
    }
}

impl fmt::Debug for Cs2Pe {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.debug_struct("Cs2Pe")
            .field("cs2_ver", &self.cs2_version)
            .field("key_code", &self.key_code)
            .field("v_code", &self.v_code1)
            .field("v_code2", &self.v_code2)
            .field("toc_seed", &self.toc_seed)
            .finish()
    }
}

pub fn find_cs2_pe<P: AsRef<Path>>(top_dir: P) -> Option<PathBuf> {
    let top_dir = top_dir.as_ref();
    if !top_dir.is_dir() {
        return None;
    }

    let valid_exts = [OsStr::new("exe"), OsStr::new("bin")];

    for entry in fs::read_dir(top_dir).ok()? {
        let Ok(entry) = entry else {
            continue;
        };
        let path = entry.path();

        let Some(ext) = path.extension() else {
            continue;
        };
        if !valid_exts.contains(&ext) {
            continue;
        }

        let Ok(map) = FileMap::open(&path) else {
            continue;
        };
        let Ok(file) = PeFile::from_bytes(&map) else {
            continue;
        };

        if matches!(check_cs2_pe(&file), Ok(true)) {
            return Some(path);
        }
    }

    None
}

pub fn check_cs2_pe_path<P: AsRef<Path>>(path: P) -> Result<bool, Cs2PeError> {
    let map = FileMap::open(&path)?;
    let file = PeFile::from_bytes(&map)?;
    check_cs2_pe(&file)
}

pub fn check_cs2_pe(file: &PeFile) -> Result<bool, Cs2PeError> {
    let mut is_valid: bool = false;

    let resources = file.resources()?;
    let info = resources.version_info()?;
    let lang = info.translation().first().ok_or(Cs2PeError::NoInfo)?;
    info.strings(*lang, |key, value| {
        if key == "InternalName" && value == "cs2" {
            is_valid = true;
        }
    });

    Ok(is_valid)
}
