use meros_proto::{JsonError, read_json, write_json};
use serde_json::{Value, json};
use std::io::{self, Read, Write};

fn failure(error: &io::Error) -> &JsonError {
    error.get_ref().unwrap().downcast_ref().unwrap()
}

#[test]
fn byte_limit_includes_whitespace_and_requires_eof() {
    let mut padded = " \"云\"\r\n".as_bytes().to_vec();
    padded.resize(65_536, b' ');
    assert_eq!(
        read_json::<String>(&padded[..], padded.len()).unwrap(),
        "云"
    );
    assert!(matches!(
        failure(&read_json::<String>(&padded[..], padded.len() - 1).unwrap_err()),
        JsonError::InputLimit { limit: 65_535 }
    ));

    // A valid prefix cannot hide a second value or a transport failure.
    assert!(
        matches!(failure(&read_json::<Value>(&b"{} []"[..], 5).unwrap_err()),
        JsonError::Parse(e) if (e.line(), e.column()) == (1, 4))
    );
    struct Fault;
    impl Read for Fault {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::ConnectionReset.into())
        }
    }
    let input = (&b"{}"[..]).chain(Fault);
    assert_eq!(
        read_json::<Value>(input, 8).unwrap_err().kind(),
        io::ErrorKind::ConnectionReset
    );
}

#[test]
fn keys_are_compared_after_decoding_in_every_object() {
    for input in [
        r#"{"k":1,"k":1}"#,
        r#"[{"roles":{"a":"x","\u0061":"y"}}]"#,
        r#"{"🦀":1,"\ud83e\udd80":2}"#,
    ] {
        assert!(
            read_json::<Value>(input.as_bytes(), input.len()).is_err(),
            "{input}"
        );
    }
    let valid = r#"[{"a":1,"A":2},{"a":"\ud83e\udd80"}]"#;
    assert_eq!(
        read_json::<Value>(valid.as_bytes(), valid.len()).unwrap(),
        json!([{"a":1,"A":2},{"a":"🦀"}])
    );
}

#[test]
fn only_well_formed_utf8_and_integer_tokens() {
    let invalid: &[&[u8]] = &[
        b"",
        b"\xef\xbb\xbf{}",
        b"\"\xff\"",
        br#""\ud800""#,
        br#""\udc00""#,
        b"[1,",
        b"[1,]",
        b"01",
        b"-0",
        b"1.0",
        b"1e0",
        b"18446744073709551616",
        b"-9223372036854775809",
    ];
    for &input in invalid {
        assert!(read_json::<Value>(input, input.len()).is_err(), "{input:?}");
    }
    let extrema = (i64::MIN, u64::MAX, 0);
    let mut output = Vec::new();
    write_json(&mut output, &extrema, 64).unwrap();
    assert_eq!(
        read_json::<(i64, u64, u8)>(&output[..], 64).unwrap(),
        extrema
    );
}

#[test]
fn invalid_or_oversize_output_never_reaches_the_destination() {
    let mut output = Vec::new();
    let value = "云";
    let expected = "\"云\"".as_bytes();
    assert!(matches!(
        failure(&write_json(&mut output, &value, expected.len() - 1).unwrap_err()),
        JsonError::OutputLimit { limit: 4 }
    ));
    assert!(matches!(
        failure(&write_json(&mut output, &[1.5], 64).unwrap_err()),
        JsonError::Encode(_)
    ));
    // Flatten can emit two identical object keys even from a typed struct.
    #[derive(serde::Serialize)]
    struct Collision {
        id: u8,
        #[serde(flatten)]
        more: Value,
    }
    let collision = Collision {
        id: 1,
        more: json!({"id":2}),
    };
    assert!(write_json(&mut output, &collision, 64).is_err());
    assert!(output.is_empty());
    write_json(&mut output, &value, expected.len()).unwrap();
    assert_eq!(output, expected);
}

#[test]
fn destination_failure_is_observable_even_after_a_successful_write() {
    let mut prefix = [0; 2];
    let error = write_json(&mut prefix[..], &true, 4).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WriteZero);
    assert!(matches!(failure(&error), JsonError::Write(_)));
    assert_eq!(&prefix, b"tr");

    struct FailsOnFlush;
    impl Write for FailsOnFlush {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Err(io::ErrorKind::BrokenPipe.into())
        }
    }
    let error = write_json(FailsOnFlush, &true, 4).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
    assert!(matches!(failure(&error), JsonError::Flush(_)));
}

#[test]
fn rejected_fields_never_enter_public_json_diagnostics() {
    #[derive(serde::Deserialize, Debug)]
    #[serde(deny_unknown_fields)]
    struct Empty {}
    let input = br#"{"private_attribute_abc":1}"#;
    let error = meros_proto::read_object::<Empty>(&input[..], 256).unwrap_err();
    assert!(matches!(failure(&error), JsonError::Decode(_)));
    assert!(
        std::error::Error::source(&error)
            .unwrap()
            .is::<serde_json::Error>()
    );
    assert!(!format!("{error:?}").contains("private_attribute_abc"));
    assert!(!error.to_string().contains("private_attribute_abc"));
}
