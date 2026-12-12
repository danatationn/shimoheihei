// https://github.com/trigger-segfault/TriggersTools.CatSystem2/wiki/Debug-Mode

// currently does not work because you also need to patch the .int file LOL

use blowfish::Blowfish;
use clap::Args;
use smhh::{
    crypt::{self, MersenneTwister},
    pe::{Cs2Pe, find_cs2_pe},
};
use std::{fs, path::PathBuf};

#[derive(Args, Clone)]
pub struct DebugArgs {
    game_path: PathBuf,
}

pub fn debug(args: &DebugArgs) {
    // Patching the PE

    let Some(pe_path) = find_cs2_pe(&args.game_path) else {
        eprintln!("[Cs2Pe] Error: Couldn't find Cs2 executable!");
        std::process::exit(1)
    };

    let mut pe_file_bytes = fs::read(&pe_path).unwrap_or_else(|err| {
        eprintln!(
            "[Cs2Pe] Error: Couldn't read Cs2 executable! ({}): {err}",
            pe_path.display()
        );
        std::process::exit(2)
    });

    const PATCHES: [&[u8]; 2] = [&[0x75, 0x75, 0x8D, 0x4C], &[0x74, 0x2D, 0x6A, 0x00, 0x68]];
    const JMP_SHORT: u8 = 0xEB;

    let mut offsets = Vec::with_capacity(PATCHES.len());

    for pattern in PATCHES {
        let hits: Vec<usize> = pe_file_bytes
            .windows(pattern.len())
            .enumerate()
            .filter(|(_, window)| *window == pattern)
            .map(|(offset, _)| offset)
            .collect();

        match hits.as_slice() {
            [offset] => offsets.push(*offset),
            hits => {
                eprintln!("[Cs2Pe] Error: {pattern:02X?}: expected 1 match, found {}", hits.len());
                std::process::exit(3);
            }
        }
    }

    if offsets.len() != PATCHES.len() {
        eprintln!("[Cs2Pe] Error: Couldn't find all {} addresses!", PATCHES.len());
        std::process::exit(4);
    }

    for offset in offsets {
        println!("[Cs2Pe] Patching {offset:#X}");
        pe_file_bytes[offset] = JMP_SHORT;
    }

    // Generating the debug key

    let cs2_pe = Cs2Pe::from_path(&pe_path).unwrap_or_else(|err| {
        eprintln!("[DbgKey] Error: Failed to read Cs2 PE! ({err})");
        std::process::exit(6);
    });

    let mut v_code1 = cs2_pe.v_code1.clone();
    v_code1.extend_from_slice(b"@@--cs2-debug-key--@@");

    let v_code1_seed = crypt::generate_toc_seed(&v_code1);
    let mut mt = MersenneTwister::from_seed(v_code1_seed);

    let mut encryption_key_vec = vec![0u8; 64];

    for chunk in encryption_key_vec.as_chunks_mut::<4>().0 {
        let value = mt.next_u32();
        chunk.copy_from_slice(&value.to_le_bytes());
    }

    let mut key_file_vec = vec![0u8; 64];
    for chunk in key_file_vec.as_chunks_mut::<4>().0 {
        let value = mt.next_u32();
        chunk.copy_from_slice(&value.to_le_bytes());
    }

    // blowfish oficially supports up to 56 bytes for its key
    // unfortunately cs2 uses 64
    // if you use the `bcrypt` feature, then you can have 64 bytes!
    // but only with big-endian. so we're flipping all the bytes
    let mut blowfish = Blowfish::bc_init_state();
    blowfish.bc_expand_key(&encryption_key_vec);

    for chunk in key_file_vec.as_chunks_mut::<8>().0 {
        let l = u32::from_le_bytes(chunk[..4].try_into().unwrap());
        let r = u32::from_le_bytes(chunk[4..].try_into().unwrap());

        let [l, r] = blowfish.bc_encrypt([l, r]);

        chunk[..4].copy_from_slice(&l.to_le_bytes());
        chunk[4..].copy_from_slice(&r.to_le_bytes());
    }

    // Writing

    fs::write(&pe_path, pe_file_bytes).unwrap_or_else(|err| {
        eprintln!("[Cs2Pe] Error: Couldn't write the patched Pe file! ({err})");
        std::process::exit(5);
    });
    println!("Patched \"{}\"", pe_path.display());

    let mut key_path = args.game_path.to_owned();
    key_path.push("cs2_debug_key.dat");
    fs::write(&key_path, key_file_vec).unwrap_or_else(|err| {
        eprintln!(
            "[DbgKey] Error: Couldn't write the debug key under \"{}\" ({err})",
            key_path.display()
        );
        std::process::exit(6);
    });
    println!("Wrote debug key under \"{}\"", key_path.display());

    println!("Succesfully patched the game!");

    // TODO add a check for patched exes too
}
