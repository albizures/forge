use forge_tool_contract::{ToolName, ToolNameError};

#[test]
fn accepts_valid_names_up_to_sixteen_bytes() {
    for name in ["broker", "records", "a", "x9", "abcdefghijklmnop"] {
        let parsed = ToolName::new(name).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(parsed.as_str(), name);
    }
    assert_eq!(ToolName::MAX_BYTES, 16);
}

#[test]
fn refuses_names_outside_the_rule() {
    assert_eq!(ToolName::new(""), Err(ToolNameError::Empty));
    assert_eq!(
        ToolName::new("abcdefghijklmnopq"),
        Err(ToolNameError::TooLong { bytes: 17 })
    );
    assert_eq!(
        ToolName::new("Broker"),
        Err(ToolNameError::InvalidStart('B'))
    );
    assert_eq!(
        ToolName::new("brOker"),
        Err(ToolNameError::InvalidCharacter('O'))
    );
    assert_eq!(
        ToolName::new("9broker"),
        Err(ToolNameError::InvalidStart('9'))
    );
    assert_eq!(
        ToolName::new("tool-x"),
        Err(ToolNameError::InvalidCharacter('-'))
    );
    assert_eq!(ToolName::new("-x"), Err(ToolNameError::InvalidStart('-')));
    assert_eq!(
        ToolName::new("brökr"),
        Err(ToolNameError::InvalidCharacter('ö'))
    );
}

#[test]
fn parses_from_str() {
    let name: ToolName = "broker".parse().expect("valid");
    assert_eq!(name.to_string(), "broker");
    assert!("Broker".parse::<ToolName>().is_err());
}

#[test]
fn errors_name_the_rule() {
    let message = ToolName::new("tool-x").unwrap_err().to_string();
    assert!(message.contains("'-'"), "{message}");
    assert!(message.contains("[a-z][a-z0-9]*"), "{message}");
}

mod derived {
    use std::ffi::OsString;
    use std::path::PathBuf;

    use forge_tool_contract::ToolName;

    fn broker() -> ToolName {
        ToolName::new("broker").expect("valid")
    }

    fn env<'a>(vars: &'a [(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| OsString::from(v))
        }
    }

    #[test]
    fn names_derived_from_a_tool_name() {
        let name = ToolName::new("records2").expect("valid");
        assert_eq!(name.program_name(), "forge-records2");
        assert_eq!(name.socket_file_name(), "records2.sock");
        assert_eq!(name.dir_variable(), "FORGE_RECORDS2_DIR");
    }

    #[test]
    fn default_dir_is_under_home_and_ignores_xdg_data_home() {
        let vars = [("HOME", "/home/u"), ("XDG_DATA_HOME", "/xdg")];
        assert_eq!(
            broker().standalone_dir_from(env(&vars)),
            Some(PathBuf::from("/home/u/.local/share/forge-broker"))
        );
    }

    #[test]
    fn dir_variable_overrides_the_default() {
        let vars = [("HOME", "/home/u"), ("FORGE_BROKER_DIR", "/srv/broker")];
        assert_eq!(
            broker().standalone_dir_from(env(&vars)),
            Some(PathBuf::from("/srv/broker"))
        );
    }

    #[test]
    fn other_forge_variables_are_not_read() {
        let vars = [
            ("HOME", "/home/u"),
            ("FORGE_HOME", "/forge"),
            ("FORGE_PROFILE", "dev"),
            ("FORGE_RECORDS_DIR", "/srv/records"),
        ];
        assert_eq!(
            broker().standalone_dir_from(env(&vars)),
            Some(PathBuf::from("/home/u/.local/share/forge-broker"))
        );
    }

    #[test]
    fn empty_variables_count_as_unset() {
        let vars = [("HOME", "/home/u"), ("FORGE_BROKER_DIR", "")];
        assert_eq!(
            broker().standalone_dir_from(env(&vars)),
            Some(PathBuf::from("/home/u/.local/share/forge-broker"))
        );
        assert_eq!(broker().standalone_dir_from(env(&[("HOME", "")])), None);
    }

    #[test]
    fn no_default_without_home() {
        assert_eq!(broker().standalone_dir_from(env(&[])), None);
    }
}
