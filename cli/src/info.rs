use std::{
    fs::File,
    io::{Seek, SeekFrom},
    path::PathBuf,
};

use clap::Args;
use smhh::{anm::Anm, cst::Cst, cstl::Cstl, fes::Fes, hg3::Hg3, kif::Kif, pe::Cs2Pe, zt::Zt};

#[derive(Args, Clone)]
pub struct InfoArgs {
    pub file_path: PathBuf,
    #[arg(long)]
    pub pe_path: Option<PathBuf>,
    #[arg(long)]
    pub toc_seed: Option<u32>,
}

pub fn from(args: &InfoArgs) -> () {
    let Ok(path) = dunce::canonicalize(&args.file_path) else {
        eprintln!("Error: Couldn't canonicalize file path!");
        std::process::exit(3);
    };
    let ext = path.extension().unwrap_or_default().to_string_lossy().into_owned();

    let Ok(mut file) = File::open(&path) else {
        eprintln!("Error: Couldn't read file!");
        std::process::exit(4);
    };

    if let Ok(anm) = Anm::from_reader(&mut file) {
        println!("{anm:?}");
        std::process::exit(0);
    }

    safe_seek_file_to_start(&mut file);

    if let Ok(cst) = Cst::from_path(&path) {
        println!("{cst:?}");
        std::process::exit(0);
    }

    safe_seek_file_to_start(&mut file);

    if let Ok(cstl) = Cstl::from_reader(&mut file) {
        println!("{cstl:?}");
        std::process::exit(0);
    }

    safe_seek_file_to_start(&mut file);

    if let Ok(fes) = Fes::from_reader(&mut file) {
        println!("{fes:?}");
        std::process::exit(0);
    }

    safe_seek_file_to_start(&mut file);

    if let Ok(hg3) = Hg3::from_reader(&mut file) {
        println!("{hg3:?}");
        for frame in hg3.frames {
            println!("{frame:?}");
            for tag in frame.tags {
                println!("{tag}");
            }
        }
        std::process::exit(0);
    }

    safe_seek_file_to_start(&mut file);

    if let Ok(kif) = Kif::from_file(&file) {
        println!("{kif:?}");
        std::process::exit(0);
    }

    safe_seek_file_to_start(&mut file);

    if let Ok(pe) = Cs2Pe::from_file(&file) {
        println!("Cs2Pe ({path:?})");
        println!("---");
        println!("Engine version: {}", pe.cs2_version);
        println!(
            "Key code: {}",
            String::from_utf8(pe.key_code.to_owned()).unwrap_or(format!("{:?}", pe.key_code))
        );
        println!(
            "V code: {}",
            String::from_utf8(pe.v_code1.to_owned()).unwrap_or(format!("{:?}", pe.v_code1))
        );
        println!(
            "V code 2: {}",
            String::from_utf8(pe.v_code2.to_owned()).unwrap_or(format!("{:?}", pe.v_code2))
        );
        println!("TOC seed: {}", pe.toc_seed);
        std::process::exit(0);
    }

    safe_seek_file_to_start(&mut file);

    if ext == "exe" || ext == "bin" {
        eprintln!("Error: This is not the main Cs2 executable.");
        std::process::exit(1);
    }

    safe_seek_file_to_start(&mut file);

    if ext == "zt"
        && let Ok(zt) = Zt::from_reader(&mut file)
    {
        println!("{zt:?}");
        std::process::exit(0);
    }

    eprint!("Error: This format is not yet supported! ");
    eprintln!("(Supported formats: .int, .exe/.bin, .hg3, .anm, .fes, .cst, .zt)");
    std::process::exit(2);
}

fn safe_seek_file_to_start(file: &mut File) -> () {
    file.seek(SeekFrom::Start(0)).unwrap_or_else(|_| {
        eprintln!("Error: Couldn't seek file!");
        std::process::exit(5);
    });
}
