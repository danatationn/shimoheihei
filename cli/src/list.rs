use std::{fs::File, path::PathBuf};

use clap::Args;
use smhh::{
    kif::Kif,
    zt::{Zt, ZtNode},
};

use crate::{ArgsType, get_toc_seed};

#[derive(Args, Clone)]
pub struct ListArgs {
    pub file_path: PathBuf,
    #[arg(long)]
    pub pe_path: Option<PathBuf>,
    #[arg(long)]
    pub toc_seed: Option<u32>,
}

pub fn from(args: &ListArgs) {
    let Ok(path) = dunce::canonicalize(&args.file_path) else {
        eprintln!("Error: Couldn't canonicalize file path!");
        std::process::exit(1);
    };

    let Ok(mut file) = File::open(&path) else {
        eprintln!("Error: Couldn't open file!");
        std::process::exit(2);
    };

    if let Ok(kif) = Kif::from_file(&file, None) {
        let toc_seed = get_toc_seed(ArgsType::List(args.clone()), Some(path));

        for entry in &mut kif.entries() {
            if let Some(toc_seed) = toc_seed
                && kif.is_encrypted()
            {
                entry.deobfuscate_file_name(toc_seed);
            }

            if let Some(file_name) = entry.file_name() {
                println!("{}", file_name);
            }
        }

        std::process::exit(0);
    }

    if let Ok(zt) = Zt::from_reader(&mut file) {
        let total = zt.root_nodes.len();

        for (i, node) in zt.root_nodes.iter().enumerate() {
            let is_last = i == total - 1;
            write_zt_node(node, "", is_last);
        }

        std::process::exit(0);
    }

    eprintln!("This format is not supported! (Supported formats: .int, .zt)",);
    std::process::exit(1);
}

fn write_zt_node(node: &ZtNode, prefix: &str, is_last: bool) {
    let connector = if is_last { "└── " } else { "├── " };
    let child_prefix_extra = if is_last { "    " } else { "│   " };

    match node {
        ZtNode::File { name, entry: _ } => {
            println!("{prefix}{connector}{name}");
        }
        ZtNode::Directory { name, children } => {
            println!("{prefix}{connector}{name}/");

            let next_prefix = format!("{prefix}{child_prefix_extra}");
            let count = children.len();
            for (i, child) in children.iter().enumerate() {
                let child_is_last = i == count - 1;
                write_zt_node(child, &next_prefix, child_is_last);
            }
        }
    }
}
