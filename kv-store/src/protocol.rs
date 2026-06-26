#[derive(Debug, PartialEq)]
pub enum Command {
    Set {
        key: String,
        value: String,
        ttl_seconds: Option<u64>,
    },
    Get {
        key: String,
    },
    MGet {
        keys: Vec<String>,
    },
    MSet {
        pairs: Vec<(String, String)>,
    },
    Del {
        key: String,
    },
    Incr {
        key: String,
    },
    IncrBy {
        key: String,
        delta: i64,
    },
    Decr {
        key: String,
    },
    DecrBy {
        key: String,
        delta: i64,
    },
    Ping {
        message: Option<String>,
    },
    Expire {
        key: String,
        seconds: u64,
    },
    Ttl {
        key: String,
    },
    Exists {
        key: String,
    },
    Keys,
    FlushDb,
    Info,
    DbSize,
    Quit,
}

#[derive(Debug, PartialEq)]
pub enum ParseError {
    EmptyCommand,
    UnknownCommand(String),
    WrongNumberOfArgs { expected: usize, got: usize },
    InvalidArgument(String),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::EmptyCommand => write!(f, "Empty command"),
            ParseError::UnknownCommand(cmd) => write!(f, "Unknown command: {cmd}"),
            ParseError::WrongNumberOfArgs { expected, got } => {
                write!(
                    f,
                    "Wrong number of arguments: expected at least {expected}, got {got}"
                )
            }
            ParseError::InvalidArgument(msg) => write!(f, "Invalid argument: {msg}"),
        }
    }
}

pub fn parse_command(input: &str) -> Result<Command, ParseError> {
    let parts: Vec<&str> = input.split_whitespace().collect();

    if parts.is_empty() {
        return Err(ParseError::EmptyCommand);
    }

    let command = parts[0].to_uppercase();
    let args = &parts[1..];

    match command.as_str() {
        "SET" => parse_set(args),
        "GET" => parse_get(args),
        "MGET" => parse_mget(args),
        "MSET" => parse_mset(args),
        "DEL" => parse_del(args),
        "INCR" => parse_incr(args),
        "INCRBY" => parse_incrby(args),
        "DECR" => parse_decr(args),
        "DECRBY" => parse_decrby(args),
        "PING" => Ok(parse_ping(args)),
        "EXPIRE" => parse_expire(args),
        "TTL" => parse_ttl(args),
        "EXISTS" => parse_exists(args),
        "KEYS" => Ok(Command::Keys),
        "FLUSHDB" => Ok(Command::FlushDb),
        "INFO" => Ok(Command::Info),
        "DBSIZE" => Ok(Command::DbSize),
        "QUIT" => Ok(Command::Quit),
        unknown => Err(ParseError::UnknownCommand(unknown.to_string())),
    }
}

fn parse_set(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() < 2 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 2,
            got: args.len(),
        });
    }

    let key = args[0].to_string();
    let value = args[1].to_string();
    let mut ttl_seconds: Option<u64> = None;

    let mut i = 2;
    while i < args.len() {
        match args[i].to_uppercase().as_str() {
            "EX" => {
                if i + 1 >= args.len() {
                    return Err(ParseError::InvalidArgument(
                        "EX requires a seconds argument".into(),
                    ));
                }
                let sec = args[i + 1].parse::<u64>().map_err(|_| {
                    ParseError::InvalidArgument(format!("Invalid TTL value: {}", args[i + 1]))
                })?;
                ttl_seconds = Some(sec);
                i += 2;
            }
            _ => {
                return Err(ParseError::InvalidArgument(format!(
                    "Unknown option: {}",
                    args[i]
                )));
            }
        }
    }

    Ok(Command::Set {
        key,
        value,
        ttl_seconds,
    })
}

fn parse_get(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 1 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(Command::Get {
        key: args[0].to_string(),
    })
}

fn parse_del(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 1 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(Command::Del {
        key: args[0].to_string(),
    })
}

fn parse_ping(args: &[&str]) -> Command {
    let message = if args.is_empty() {
        None
    } else {
        Some(args.join(" "))
    };
    Command::Ping { message }
}

fn parse_expire(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 2 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 2,
            got: args.len(),
        });
    }
    let key = args[0].to_string();
    let seconds = args[1]
        .parse::<u64>()
        .map_err(|_| ParseError::InvalidArgument(format!("Invalid expiry time: {}", args[1])))?;
    Ok(Command::Expire { key, seconds })
}

fn parse_ttl(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 1 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(Command::Ttl {
        key: args[0].to_string(),
    })
}

fn parse_exists(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 1 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(Command::Exists {
        key: args[0].to_string(),
    })
}

fn parse_incr(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 1 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(Command::Incr {
        key: args[0].to_string(),
    })
}

fn parse_incrby(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 2 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 2,
            got: args.len(),
        });
    }
    let delta = args[1]
        .parse::<i64>()
        .map_err(|_| ParseError::InvalidArgument(format!("Invalid increment: {}", args[1])))?;
    Ok(Command::IncrBy {
        key: args[0].to_string(),
        delta,
    })
}

fn parse_decr(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 1 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 1,
            got: args.len(),
        });
    }
    Ok(Command::Decr {
        key: args[0].to_string(),
    })
}

fn parse_decrby(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() != 2 {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 2,
            got: args.len(),
        });
    }
    let delta = args[1]
        .parse::<i64>()
        .map_err(|_| ParseError::InvalidArgument(format!("Invalid decrement: {}", args[1])))?;
    Ok(Command::DecrBy {
        key: args[0].to_string(),
        delta,
    })
}

fn parse_mget(args: &[&str]) -> Result<Command, ParseError> {
    if args.is_empty() {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 1,
            got: 0,
        });
    }
    let keys: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    Ok(Command::MGet { keys })
}

fn parse_mset(args: &[&str]) -> Result<Command, ParseError> {
    if args.len() < 2 || !args.len().is_multiple_of(2) {
        return Err(ParseError::WrongNumberOfArgs {
            expected: 2,
            got: args.len(),
        });
    }
    let mut pairs = Vec::with_capacity(args.len() / 2);
    let mut i = 0;
    while i < args.len() {
        pairs.push((args[i].to_string(), args[i + 1].to_string()));
        i += 2;
    }
    Ok(Command::MSet { pairs })
}

pub fn format_response(result: Result<String, String>) -> String {
    match result {
        Ok(msg) => msg,
        Err(e) => format!("-ERR {e}\r\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_ping() {
        assert_eq!(
            parse_command("PING").unwrap(),
            Command::Ping { message: None }
        );
        assert_eq!(
            parse_command("PING hello world").unwrap(),
            Command::Ping {
                message: Some("hello world".into())
            }
        );
    }

    #[test]
    fn test_parse_set_simple() {
        assert_eq!(
            parse_command("SET mykey myvalue").unwrap(),
            Command::Set {
                key: "mykey".into(),
                value: "myvalue".into(),
                ttl_seconds: None,
            }
        );
    }

    #[test]
    fn test_parse_set_with_ttl() {
        assert_eq!(
            parse_command("SET mykey myvalue EX 60").unwrap(),
            Command::Set {
                key: "mykey".into(),
                value: "myvalue".into(),
                ttl_seconds: Some(60),
            }
        );
    }

    #[test]
    fn test_parse_set_missing_args() {
        let result = parse_command("SET mykey");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_get() {
        assert_eq!(
            parse_command("GET mykey").unwrap(),
            Command::Get {
                key: "mykey".into()
            }
        );
    }

    #[test]
    fn test_parse_del() {
        assert_eq!(
            parse_command("DEL mykey").unwrap(),
            Command::Del {
                key: "mykey".into()
            }
        );
    }

    #[test]
    fn test_parse_unknown_command() {
        let result = parse_command("FOOBAR arg1");
        assert!(matches!(result, Err(ParseError::UnknownCommand(_))));
    }

    #[test]
    fn test_parse_empty() {
        let result = parse_command("");
        assert!(matches!(result, Err(ParseError::EmptyCommand)));
    }

    #[test]
    fn test_parse_expire() {
        assert_eq!(
            parse_command("EXPIRE mykey 120").unwrap(),
            Command::Expire {
                key: "mykey".into(),
                seconds: 120,
            }
        );
    }

    #[test]
    fn test_parse_ttl() {
        assert_eq!(
            parse_command("TTL mykey").unwrap(),
            Command::Ttl {
                key: "mykey".into()
            }
        );
    }

    #[test]
    fn test_parse_exists() {
        assert_eq!(
            parse_command("EXISTS mykey").unwrap(),
            Command::Exists {
                key: "mykey".into()
            }
        );
    }

    #[test]
    fn test_parse_keys() {
        assert_eq!(parse_command("KEYS").unwrap(), Command::Keys);
    }

    #[test]
    fn test_parse_quit() {
        assert_eq!(parse_command("QUIT").unwrap(), Command::Quit);
    }

    #[test]
    fn test_command_case_insensitive() {
        assert!(parse_command("set k v").is_ok());
        assert!(parse_command("get k").is_ok());
        assert!(parse_command("del k").is_ok());
    }

    // ── New command parsing tests ──

    #[test]
    fn test_parse_incr() {
        assert_eq!(
            parse_command("INCR counter").unwrap(),
            Command::Incr {
                key: "counter".into()
            }
        );
    }

    #[test]
    fn test_parse_incrby() {
        assert_eq!(
            parse_command("INCRBY score 50").unwrap(),
            Command::IncrBy {
                key: "score".into(),
                delta: 50,
            }
        );
    }

    #[test]
    fn test_parse_incrby_negative() {
        assert_eq!(
            parse_command("INCRBY score -10").unwrap(),
            Command::IncrBy {
                key: "score".into(),
                delta: -10,
            }
        );
    }

    #[test]
    fn test_parse_decr() {
        assert_eq!(
            parse_command("DECR counter").unwrap(),
            Command::Decr {
                key: "counter".into()
            }
        );
    }

    #[test]
    fn test_parse_decrby() {
        assert_eq!(
            parse_command("DECRBY counter 5").unwrap(),
            Command::DecrBy {
                key: "counter".into(),
                delta: 5,
            }
        );
    }

    #[test]
    fn test_parse_mget() {
        assert_eq!(
            parse_command("MGET key1 key2 key3").unwrap(),
            Command::MGet {
                keys: vec!["key1".into(), "key2".into(), "key3".into()]
            }
        );
    }

    #[test]
    fn test_parse_mget_no_args() {
        assert!(parse_command("MGET").is_err());
    }

    #[test]
    fn test_parse_mset() {
        assert_eq!(
            parse_command("MSET k1 v1 k2 v2").unwrap(),
            Command::MSet {
                pairs: vec![("k1".into(), "v1".into()), ("k2".into(), "v2".into())]
            }
        );
    }

    #[test]
    fn test_parse_mset_odd_args() {
        assert!(parse_command("MSET k1 v1 k2").is_err());
    }

    #[test]
    fn test_parse_flushdb() {
        assert_eq!(parse_command("FLUSHDB").unwrap(), Command::FlushDb);
    }

    #[test]
    fn test_parse_info() {
        assert_eq!(parse_command("INFO").unwrap(), Command::Info);
    }

    #[test]
    fn test_parse_dbsize() {
        assert_eq!(parse_command("DBSIZE").unwrap(), Command::DbSize);
    }
}
