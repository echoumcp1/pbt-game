//! Trait + shared types that every level implements.
//!
//! Each level owns its function-under-test type, its bug-trigger type, and
//! its bounds shape. The TUI only sees this opaque interface: meta-info,
//! formatted strings, and a `RunResult` whose contents are already
//! type-erased.

#[derive(Clone, Copy)]
pub struct PropertyMeta {
    pub name: &'static str,
    pub description: &'static str,
}

#[derive(Clone, Copy)]
pub struct BugMeta {
    pub id: u32,
    pub name: &'static str,
}

pub struct EditField {
    pub label: &'static str,
    pub buf: String,
}

pub struct EditState {
    pub fields: Vec<EditField>,
    pub focus: usize,
}

impl EditState {
    pub fn cycle_forward(&mut self) {
        self.focus = (self.focus + 1) % self.fields.len();
    }

    pub fn cycle_backward(&mut self) {
        self.focus = (self.focus + self.fields.len() - 1) % self.fields.len();
    }

    pub fn focused_buf(&mut self) -> &mut String {
        &mut self.fields[self.focus].buf
    }
}

pub struct BugFinding {
    pub bug_id: u32,
    pub bug_name: &'static str,
    /// Pre-formatted input that triggered the bug, e.g. `"42"` or `"[1, 2, 3]"`.
    pub example_inputs: String,
    pub example_reason: String,
}

pub struct GeneratorSample {
    /// Pre-formatted iteration inputs; up to ~8 evenly-spaced examples.
    pub iterations: Vec<String>,
    /// One-line description of the generator's bounds, e.g. `"[-100, 100]"`
    /// or `"len: [0, 5], elem: [-100, 100]"`.
    pub summary: String,
}

pub struct RunResult {
    pub property_name: &'static str,
    pub findings: Vec<BugFinding>,
    pub spurious_count: usize,
    pub inconclusive_count: usize,
    pub total_cases: usize,
    pub sample: Option<GeneratorSample>,
}

pub trait LevelRunner {
    fn name(&self) -> &'static str;
    fn objective(&self) -> &'static str;
    fn spec(&self) -> &'static str;
    fn min_properties(&self) -> usize;

    fn properties(&self) -> Vec<PropertyMeta>;
    fn bugs(&self) -> Vec<BugMeta>;

    /// Compact one-line representation of the bounds currently set for
    /// property `idx`, shown under each property in the menu.
    fn bounds_summary(&self, idx: usize) -> String;

    /// Returns an `EditState` initialised from property `idx`'s current bounds.
    fn enter_edit(&self, idx: usize) -> EditState;

    /// Validates and applies the edited bounds. Returns Ok(status) on
    /// success or Err(message) for the player to see.
    fn commit_edit(&mut self, idx: usize, state: &EditState) -> Result<String, String>;

    /// Run the property at `idx` against the current bounds.
    fn run_property(&self, idx: usize) -> RunResult;
}

pub const SAMPLE_SIZE: usize = 8;
