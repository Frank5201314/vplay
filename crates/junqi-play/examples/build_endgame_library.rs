use std::{env, fs, io::Write, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(mode), Some(path), None) = (args.next(), args.next(), args.next()) else {
        return Err("usage: build_endgame_library --output PATH | --check PATH".into());
    };
    let path = PathBuf::from(path);
    match mode.to_str() {
        Some("--output") => {
            let built = junqi_play::build_endgame_library()?;
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)?
                .write_all(built.as_bytes())?;
            println!("Generated {} bytes at {}", built.len(), path.display());
        }
        Some("--check") => {
            let built = junqi_play::build_endgame_library()?;
            if fs::read(&path)? != built.as_bytes() {
                return Err(format!(
                    "endgame catalog differs from a fresh build: {}",
                    path.display()
                )
                .into());
            }
            println!("Verified {} bytes at {}", built.len(), path.display());
        }
        _ => return Err("usage: build_endgame_library --output PATH | --check PATH".into()),
    }
    Ok(())
}
