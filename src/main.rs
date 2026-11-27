#![forbid(unsafe_code)]
use clap::{Parser, Subcommand};
#[derive(Parser)]
#[command(name = "sigmaos-ms-dos", about = "MS-DOS legacy runtime compatibility layer for SigmaOS")]
struct Cli { #[command(subcommand)] cmd: Commands }
#[derive(Subcommand)]
enum Commands { List, Status }
fn main() {
    let cli = Cli::parse();
    match cli.cmd {
        Commands::List   => println!("sigmaos-ms-dos: no entries configured."),
        Commands::Status => println!("sigmaos-ms-dos: ready."),
    }
}
