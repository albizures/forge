use std::time::Duration;

use forge_tool_contract::{
    CONTRACT_VERSION, NEEDS_OPERATOR_EXIT_CODE, SOCKET_PATH_MAX_BYTES, STATUS_PATH, STOP_DEADLINE,
};

#[test]
fn contract_values_match_the_document() {
    assert_eq!(CONTRACT_VERSION, 1);
    assert_eq!(STATUS_PATH, "/contract/status");
    assert_eq!(NEEDS_OPERATOR_EXIT_CODE, 8);
    assert_eq!(STOP_DEADLINE, Duration::from_secs(30));
    assert_eq!(SOCKET_PATH_MAX_BYTES, 107);
}
