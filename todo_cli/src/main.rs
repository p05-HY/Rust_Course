//导入模块
mod command;
mod storage;
mod todo;
//使用模块中的结构体和函数
use command::Command;
use std::io::{self, Write}; //导入io模块中的输入输出功能（write这个trait），并重命名为io
use storage::Storage;

fn main() {
    //创建一个Storage实例，并尝试加载之前保存的任务
    //如果加载失败则创建一个新的Storage实例（利用load() 返回 Result<Storage, SomeError>）
    //.unwrap_or_else()是 Result 类型的方法：如果是 Ok，取出内部值；如果是 Err，执行闭包，用闭包的返回值作为结果。
    let mut storage = Storage::load().unwrap_or_else(|err| {
        eprintln!("Failed to load tasks: {}", err);
        Storage::new()
    });

    println!("Todo CLI (type 'exit' to quit)");

    loop {
        //模块1：提示符和输入准备
        print!("> ");
        //立即刷新输出缓冲区，让提示符立即显示
        //没有 flush()，用户可能看不到提示符，以为程序卡住了，但实际上在等待输入
        //flush() 负责真正刷新缓冲区，unwrap() 负责在刷新失败时让程序崩溃，避免忽略错误
        io::stdout().flush().unwrap();

        let mut input = String::new();
        if io::stdin().read_line(&mut input).is_err() {
            eprintln!("Error reading input");
            continue;
        }

        //模块2：命令解析，输入预处理
        let trimmed = input.trim();
        if trimmed.is_empty() {
            continue;
        }

        //模块3：退出命令处理
        if trimmed == "exit" {
            if let Err(e) = storage.save() {
                eprintln!("Warning: failed to save tasks: {}", e);
            }
            break;
        }

        //模块4：其他命令处理
        let cmd = Command::parse(trimmed);
        match cmd {
            Command::Add(content) => {
                if content.is_empty() {
                    eprintln!("Error: task content cannot be empty");
                } else {
                    let id = storage.add(content);
                    println!("Added todo #{}", id);
                    if let Err(e) = storage.save() {
                        eprintln!("Warning: failed to save: {}", e);
                    }
                }
            }
            Command::List => {
                let todos = storage.list();
                if todos.is_empty() {
                    println!("No tasks.");
                } else {
                    for todo in todos {
                        println!("{}", todo.display());
                    }
                }
            }
            Command::Done(id) => match storage.done(id) {
                Ok(()) => {
                    println!("Marked todo #{} as done", id);
                    if let Err(e) = storage.save() {
                        eprintln!("Warning: failed to save: {}", e);
                    }
                }
                Err(msg) => eprintln!("{}", msg),
            },
            Command::Remove(id) => match storage.remove(id) {
                Ok(()) => {
                    println!("Removed todo #{}", id);
                    if let Err(e) = storage.save() {
                        eprintln!("Warning: failed to save: {}", e);
                    }
                }
                Err(msg) => eprintln!("{}", msg),
            },
            Command::Show(id) => match storage.show(id) {
                Some(todo) => {
                    let status = if todo.completed { "Done" } else { "Pending" };
                    println!(
                        "ID: {}\nStatus: {}\nContent: {}",
                        todo.id, status, todo.content
                    );
                }
                None => eprintln!("Todo #{} not found", id),
            },
            Command::Edit(id, new_content) => {
                if new_content.is_empty() {
                    eprintln!("Error: task content cannot be empty");
                } else {
                    match storage.edit(id, new_content) {
                        Ok(()) => {
                            println!("Edited todo #{}", id);
                            if let Err(e) = storage.save() {
                                eprintln!("Warning: failed to save: {}", e);
                            }
                        }
                        Err(msg) => eprintln!("{}", msg),
                    }
                }
            }
            Command::Invalid => {
                eprintln!("Invalid command. Available commands:");
                eprintln!("  add <content>");
                eprintln!("  list");
                eprintln!("  done <id>");
                eprintln!("  remove <id>");
                eprintln!("  show <id>");
                eprintln!("  edit <id> <new content>");
                eprintln!("  exit");
            }
        }
    }
}
