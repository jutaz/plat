pub mod colors;
pub mod iters;
pub mod strtools;
pub mod units;
pub mod binstream;

/// Bridge error names matching Python exception type names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolError {
    Value,
    Type,
    Index,
    Key,
}

impl ToolError {
    pub fn name(self) -> &'static str {
        match self {
            ToolError::Value => "ValueError",
            ToolError::Type => "TypeError",
            ToolError::Index => "IndexError",
            ToolError::Key => "KeyError",
        }
    }
}
