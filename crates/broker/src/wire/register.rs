use super::Operation;
use crate::identity::Session;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Register {
    pub(crate) session: Session,
    pub(crate) directory: String,
    pub(crate) name: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Registered {
    pub(crate) name: String,
    /// Whether the Session already had this Name, so that nothing changed.
    pub(crate) already: bool,
}

impl Operation for Register {
    const PATH: &'static str = "/register";
    type Answer = Registered;

    fn check_if_lost(&self) -> Option<String> {
        Some("run the same command again; if this one was done, it only prints your Name.".into())
    }
}
