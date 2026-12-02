//! The text of a Message. It is never an argument, where the shell could change it and others
//! could see it.
use super::{Caller, Stopped};
use crate::{body::Body, failure::Failure, paths::printable};
use std::{fs::File, path::PathBuf};

#[derive(clap::Args)]
pub(super) struct Source {
    /// Read the text from a file instead of standard input
    #[arg(long, value_name = "PATH")]
    file: Option<PathBuf>,
}

impl Source {
    /// Reads the text, a refusal of which begins so.
    pub(super) fn read(&self, what: &str, caller: &mut Caller<'_>) -> Result<Body, Stopped> {
        let (source, body) = match &self.file {
            Some(path) => {
                let found = match &caller.directory {
                    Some(directory) => directory.join(path),
                    None => path.clone(),
                };
                (
                    printable(&path.to_string_lossy()),
                    File::open(found).and_then(|file| Body::read(file, what)),
                )
            }
            None => ("standard input".into(), Body::read(&mut caller.stdin, what)),
        };
        let body =
            body.map_err(|error| Failure::refused(format!("{source} cannot be read ({error}).")))?;
        Ok(body?)
    }
}
