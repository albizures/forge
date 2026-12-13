//! Who may connect: only processes of the daemon's own user.

/// What the kernel says about the process at the other end of a connection.
pub(super) struct PeerCredentials {
    pub(super) uid: u32,
}

/// Decides whether a peer is served. One whose credentials are unknown is not.
pub(super) fn is_served(peer: Option<&PeerCredentials>, daemon_uid: u32) -> bool {
    peer.is_some_and(|peer| peer.uid == daemon_uid)
}

#[cfg(test)]
mod tests {
    use super::{PeerCredentials, is_served};

    #[test]
    fn only_the_daemons_own_user_is_served() {
        assert!(is_served(Some(&PeerCredentials { uid: 1000 }), 1000));
        assert!(!is_served(Some(&PeerCredentials { uid: 1001 }), 1000));
        assert!(!is_served(Some(&PeerCredentials { uid: 0 }), 1000));
        assert!(!is_served(Some(&PeerCredentials { uid: 1000 }), 0));
        assert!(!is_served(None, 1000));
    }
}
