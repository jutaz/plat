pub mod colors;
pub mod iters;
pub mod strtools;
pub mod units;
pub mod binstream;
pub mod julian;
pub mod handle;
pub mod pattern;
pub mod index;
pub mod mtext;
pub mod texthelp;
pub mod bridge;
pub mod render_small;
pub mod pure_tools;

/// Bridge error names matching Python exception type names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolError {
    Value,
    Type,
    Index,
    Key,
    Assertion,
}

impl ToolError {
    pub fn name(self) -> &'static str {
        match self {
            ToolError::Value => "ValueError",
            ToolError::Type => "TypeError",
            ToolError::Index => "IndexError",
            ToolError::Key => "KeyError",
            ToolError::Assertion => "AssertionError",
        }
    }
}
pub mod difftags;
pub mod dwginfo;
pub mod comments;
pub mod revcloud;
pub mod gfxattribs;
pub mod version;
