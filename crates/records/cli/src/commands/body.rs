//! The `--body` argument, the same for every command that takes a Body.
use crate::failure::Failure;
use clap::Args;
use std::io::Read;

/// What a command flattens to take a Body. The field stays private to this module, so that the text
/// is reached only through `read`, which handles `-`.
#[derive(Args, Debug)]
pub(crate) struct BodyArgs {
    /// Markdown body, or - to read it from standard input.
    #[arg(long)]
    body: String,
}

impl BodyArgs {
    /// The Body as given, or standard input for `-`.
    pub(crate) fn read(self) -> Result<String, Failure> {
        if self.body != "-" {
            return Ok(self.body);
        }
        let mut contents = String::new();
        std::io::stdin()
            .read_to_string(&mut contents)
            .map_err(|error| {
                Failure::refused(
                    "unreadable-body",
                    format!("the body could not be read from standard input ({error})."),
                )
            })?;
        Ok(contents)
    }
}
