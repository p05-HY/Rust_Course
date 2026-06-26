use crate::todo::Todo;
use serde_json;
use std::fs;
use std::path::Path;

const STORAGE_FILE: &str = "todos.json";

pub struct Storage {
    todos: Vec<Todo>,
    next_id: u32,
}

impl Storage {
    pub fn new() -> Self {
        Storage {
            todos: Vec::new(),
            next_id: 1,
        }
    }

    pub fn load() -> Result<Self, String> {
        if !Path::new(STORAGE_FILE).exists() {
            return Ok(Storage::new());
        }

        let data = fs::read_to_string(STORAGE_FILE).map_err(|e| e.to_string())?;
        let todos: Vec<Todo> = serde_json::from_str(&data).map_err(|e| e.to_string())?;
        let next_id = todos.iter().map(|t| t.id).max().map_or(1, |max| max + 1);

        Ok(Storage { todos, next_id })
    }

    pub fn save(&self) -> Result<(), String> {
        let json = serde_json::to_string_pretty(&self.todos).map_err(|e| e.to_string())?;
        fs::write(STORAGE_FILE, json).map_err(|e| e.to_string())
    }

    pub fn add(&mut self, content: String) -> u32 {
        let id = self.next_id;
        self.todos.push(Todo::new(id, content));
        self.next_id += 1;
        id
    }

    pub fn list(&self) -> Vec<&Todo> {
        self.todos.iter().collect()
    }

    pub fn done(&mut self, id: u32) -> Result<(), String> {
        match self.todos.iter_mut().find(|t| t.id == id) {
            Some(todo) => {
                if todo.completed {
                    Err(format!("Todo #{} is already done", id))
                } else {
                    todo.mark_done();
                    Ok(())
                }
            }
            None => Err(format!("Todo #{} not found", id)),
        }
    }

    pub fn remove(&mut self, id: u32) -> Result<(), String> {
        let index = self
            .todos
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| format!("Todo #{} not found", id))?;
        self.todos.remove(index);
        Ok(())
    }

    pub fn show(&self, id: u32) -> Option<&Todo> {
        self.todos.iter().find(|t| t.id == id)
    }

    pub fn edit(&mut self, id: u32, new_content: String) -> Result<(), String> {
        match self.todos.iter_mut().find(|t| t.id == id) {
            Some(todo) => {
                todo.content = new_content;
                Ok(())
            }
            None => Err(format!("Todo #{} not found", id)),
        }
    }
}
