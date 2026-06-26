use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Todo {
    pub id: u32,
    pub content: String,
    pub completed: bool,
}

impl Todo {
    pub fn new(id: u32, content: String) -> Self {
        Todo {
            id,
            content,
            completed: false,
        }
    }

    //&mut self：可变引用，表示该方法会修改结构体的内部状态
    pub fn mark_done(&mut self) {
        self.completed = true;
    }

    //&self：不可变引用，表示该方法不会修改结构体的内部状态
    pub fn display(&self) -> String {
        //使用"x"表示已完成，" "表示未完成。
        //使用 "x" 是实用性的选择，(✔)只支持 Unicode
        let status = if self.completed { "x" } else { " " };
        format!("{} [{}] {}", self.id, status, self.content)
    }
}
