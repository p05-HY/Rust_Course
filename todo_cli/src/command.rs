pub enum Command {
    Add(String),
    List,
    Done(u32),
    Remove(u32),
    Show(u32),
    Edit(u32, String),
    Invalid,
}

impl Command {
    pub fn parse(input: &str) -> Self {
        let mut parts = input.split_whitespace();
        let cmd = match parts.next() {
            Some(c) => c,
            None => return Command::Invalid,
        };

        match cmd {
            "add" => {
                // 剩余部分全部作为任务内容
                let content = parts.collect::<Vec<&str>>().join(" ");
                if content.is_empty() {
                    Command::Invalid
                } else {
                    Command::Add(content)
                }
            }
            "list" => Command::List,
            "done" => {
                if let Some(id_str) = parts.next() {
                    if let Ok(id) = id_str.parse::<u32>() {
                        Command::Done(id)
                    } else {
                        Command::Invalid
                    }
                } else {
                    Command::Invalid
                }
            }
            "remove" => {
                if let Some(id_str) = parts.next() {
                    if let Ok(id) = id_str.parse::<u32>() {
                        Command::Remove(id)
                    } else {
                        Command::Invalid
                    }
                } else {
                    Command::Invalid
                }
            }
            "show" => {
                if let Some(id_str) = parts.next() {
                    if let Ok(id) = id_str.parse::<u32>() {
                        Command::Show(id)
                    } else {
                        Command::Invalid
                    }
                } else {
                    Command::Invalid
                }
            }
            "edit" => {
                if let Some(id_str) = parts.next() {
                    if let Ok(id) = id_str.parse::<u32>() {
                        let new_content = parts.collect::<Vec<&str>>().join(" ");
                        if new_content.is_empty() {
                            Command::Invalid
                        } else {
                            Command::Edit(id, new_content)
                        }
                    } else {
                        Command::Invalid
                    }
                } else {
                    Command::Invalid
                }
            }
            _ => Command::Invalid,
        }
    }
}
