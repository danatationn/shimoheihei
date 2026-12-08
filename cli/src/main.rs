use clap::{Parser, Subcommand};
use cli::{
    debug::{DebugArgs, debug},
    info::{self, InfoArgs},
    list::{self, ListArgs},
    unpack::{Unpack, UnpackArgs},
};

#[derive(Parser)]
#[command(name = "shimoheihei", bin_name = "shimoheihei")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    Info(InfoArgs),
    Unpack(UnpackArgs),
    List(ListArgs),
    Debug(DebugArgs),
}

fn main() {
    let cli = Cli::parse();

    match cli.command {
        Commands::Info(args) => info::from(&args),
        Commands::List(args) => list::from(&args),
        Commands::Unpack(args) => {
            let unpacker = Unpack::from(args.clone()).unwrap();
            unpacker.unpack().unwrap();
        }
        Commands::Debug(args) => debug(&args),
    }
}
