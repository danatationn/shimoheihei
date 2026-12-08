use smhh::pe::{Cs2Pe, find_cs2_pe};
use std::path::PathBuf;

use crate::{info::InfoArgs, list::ListArgs, unpack::UnpackArgs};

pub mod debug;
pub mod info;
pub mod list;
pub mod unpack;

//
// helper functions
//

pub enum ArgsType {
    Info(InfoArgs),
    List(ListArgs),
    Unpack(UnpackArgs),
}

pub fn get_toc_seed(args: ArgsType, path2: Option<PathBuf>) -> Option<u32> {
    let (toc_seed, pe_path, mut path) = match args {
        ArgsType::Info(args) => (args.toc_seed, args.pe_path, Some(args.file_path)),
        ArgsType::List(args) => (args.toc_seed, args.pe_path, Some(args.file_path)),
        ArgsType::Unpack(args) => (args.toc_seed, args.pe_path, None),
    };

    if path2.is_some() {
        // Canonicalized path
        // this is really duct taped so i think i'll just make the path an arg and skip reading
        // it from args altogether
        path = path2;
    }

    if let Some(toc_seed) = toc_seed {
        return Some(toc_seed);
    }

    if let Some(pe_path) = pe_path {
        return Cs2Pe::from_path(&pe_path).ok().map(|pe| pe.toc_seed);
    }

    let target_file = path?;
    let parent_dir = target_file.parent()?;
    let pe_file = find_cs2_pe(parent_dir)?;

    Cs2Pe::from_path(&pe_file).ok().map(|pe| pe.toc_seed)
}
