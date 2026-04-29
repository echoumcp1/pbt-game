mod level1;
mod level2;
mod level3;
mod level_runner;

use std::collections::HashSet;
use std::io;

use crossterm::event::{self, Event, KeyCode, KeyEventKind};
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use crossterm::{ExecutableCommand, cursor};
use arboard::Clipboard;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState, Paragraph, Wrap};

use crate::level_runner::{
    BugMeta, EditState, LevelRunner, PropertyMeta, RunResult,
};

const NUM_LEVELS: usize = 3;

fn make_level(idx: usize) -> Box<dyn LevelRunner> {
    match idx {
        0 => Box::new(level1::Doubler::new()),
        1 => Box::new(level2::Sorter::new()),
        2 => Box::new(level3::KvStore::new()),
        _ => unreachable!(),
    }
}

struct LevelResult {
    name: &'static str,
    score: i32,
    bugs_caught: usize,
    properties_used: usize,
    reruns: usize,
}

fn short_name(full: &str) -> &str {
    full.split_once(": ").map(|(_, rest)| rest).unwrap_or(full)
}

enum Mode {
    Browse,
    Edit(EditState),
}

#[derive(Default)]
struct LevelStateStored {
    found_bug_ids: HashSet<u32>,
    properties_used: usize,
    runs_used: HashSet<&'static str>,
    reruns: usize,
    last_run: Option<RunResult>,
}

struct App {
    level_idx: usize,
    levels: Vec<Box<dyn LevelRunner>>,
    saved_states: Vec<LevelStateStored>,
    properties: Vec<PropertyMeta>,
    bugs: Vec<BugMeta>,
    selected: usize,
    list_state: ListState,
    last_run: Option<RunResult>,
    found_bug_ids: HashSet<u32>,
    properties_used: usize,
    runs_used: HashSet<&'static str>,
    reruns: usize,
    completed_levels: Vec<LevelResult>,
    mode: Mode,
    status: String,
}

const COST_PER_PICK: i32 = 15;
const COST_PER_RERUN: i32 = 5;
const MIN_SCORE: i32 = 10;
const MAX_SCORE: i32 = 100;

const BROWSE_HELP: &str = "↑/↓ pick · Enter run · e edit · n next · p prev · q quit";
const CLEARED_HELP: &str = "level cleared · n next · p prev · q quit";
const EDIT_HELP: &str = "type digits/- · Tab switch field · Enter commit · Esc cancel";

impl App {
    fn new() -> Self {
        let levels: Vec<Box<dyn LevelRunner>> = (0..NUM_LEVELS).map(make_level).collect();
        let saved_states: Vec<LevelStateStored> =
            (0..NUM_LEVELS).map(|_| LevelStateStored::default()).collect();
        let level_idx = 0;
        let properties = levels[level_idx].properties();
        let bugs = levels[level_idx].bugs();
        let mut s = Self {
            level_idx,
            levels,
            saved_states,
            properties,
            bugs,
            selected: 0,
            list_state: ListState::default(),
            last_run: None,
            found_bug_ids: HashSet::new(),
            properties_used: 0,
            runs_used: HashSet::new(),
            reruns: 0,
            completed_levels: Vec::new(),
            mode: Mode::Browse,
            status: BROWSE_HELP.to_string(),
        };
        s.list_state.select(Some(0));
        s
    }

    fn level(&self) -> &dyn LevelRunner {
        self.levels[self.level_idx].as_ref()
    }

    fn next(&mut self) {
        self.selected = (self.selected + 1) % self.properties.len();
        self.list_state.select(Some(self.selected));
    }

    fn prev(&mut self) {
        self.selected = (self.selected + self.properties.len() - 1) % self.properties.len();
        self.list_state.select(Some(self.selected));
    }

    fn run_selected(&mut self) {
        let property = self.properties[self.selected];
        let was_cleared = self.cleared();
        let first_run = self.runs_used.insert(property.name);
        let result = self.levels[self.level_idx].run_property(self.selected);
        for f in &result.findings {
            self.found_bug_ids.insert(f.bug_id);
        }
        if first_run {
            self.properties_used += 1;
        } else {
            self.reruns += 1;
        }
        self.status = format!(
            "{} found {} bug(s) in {} cases ({} inconclusive){}",
            property.name,
            result.findings.len(),
            result.total_cases,
            result.inconclusive_count,
            if first_run { "" } else { " · re-run, no pick consumed" },
        );
        self.last_run = Some(result);

        if !was_cleared && self.cleared() {
            self.completed_levels.push(LevelResult {
                name: self.level().name(),
                score: self.score(),
                bugs_caught: self.bugs.len(),
                properties_used: self.properties_used,
                reruns: self.reruns,
            });
            self.status = format!("{} — {}", self.status, CLEARED_HELP);
        }
    }

    fn enter_edit(&mut self) {
        let edit_state = self.levels[self.level_idx].enter_edit(self.selected);
        self.mode = Mode::Edit(edit_state);
        self.status = EDIT_HELP.to_string();
    }

    fn cancel_edit(&mut self) {
        self.mode = Mode::Browse;
        self.status = "edit cancelled — bounds unchanged".to_string();
    }

    fn commit_edit(&mut self) {
        let state = match &self.mode {
            Mode::Edit(s) => s,
            Mode::Browse => return,
        };
        let selected = self.selected;
        let result = self.levels[self.level_idx].commit_edit(selected, state);
        match result {
            Ok(msg) => {
                self.mode = Mode::Browse;
                self.status = msg;
            }
            Err(e) => {
                self.status = format!("invalid: {e}");
            }
        }
    }

    fn cleared(&self) -> bool {
        self.found_bug_ids.len() == self.bugs.len()
    }

    fn extra_picks(&self) -> i32 {
        (self.properties_used as i32 - self.level().min_properties() as i32).max(0)
    }

    fn score(&self) -> i32 {
        let raw = MAX_SCORE
            - self.extra_picks() * COST_PER_PICK
            - (self.reruns as i32) * COST_PER_RERUN;
        raw.max(MIN_SCORE)
    }

    fn all_levels_done(&self) -> bool {
        self.completed_levels.len() == NUM_LEVELS
    }

    fn final_share_text(&self) -> String {
        let total: i32 = self.completed_levels.iter().map(|l| l.score).sum();
        let max_total = MAX_SCORE * NUM_LEVELS as i32;
        let mut s = format!("Hegel Game · {total}/{max_total}\n");
        for (i, lvl) in self.completed_levels.iter().enumerate() {
            let bugs = "🐛".repeat(lvl.bugs_caught);
            let picks = "🔍".repeat(lvl.properties_used);
            let reruns = "🔧".repeat(lvl.reruns);
            let reruns_part = if lvl.reruns > 0 {
                format!(" {reruns}")
            } else {
                String::new()
            };
            s.push_str(&format!(
                "L{} ({}): {} {}{} → {}/{}\n",
                i + 1,
                short_name(lvl.name),
                bugs,
                picks,
                reruns_part,
                lvl.score,
                MAX_SCORE,
            ));
        }
        s.trim_end().to_string()
    }

    fn switch_to(&mut self, target_idx: usize) {
        if target_idx == self.level_idx || target_idx >= NUM_LEVELS {
            return;
        }
        self.saved_states[self.level_idx] = LevelStateStored {
            found_bug_ids: std::mem::take(&mut self.found_bug_ids),
            properties_used: self.properties_used,
            runs_used: std::mem::take(&mut self.runs_used),
            reruns: self.reruns,
            last_run: self.last_run.take(),
        };
        self.level_idx = target_idx;
        let s = std::mem::take(&mut self.saved_states[target_idx]);
        self.found_bug_ids = s.found_bug_ids;
        self.properties_used = s.properties_used;
        self.runs_used = s.runs_used;
        self.reruns = s.reruns;
        self.last_run = s.last_run;
        self.properties = self.levels[target_idx].properties();
        self.bugs = self.levels[target_idx].bugs();
        self.selected = 0;
        self.list_state.select(Some(0));
        self.mode = Mode::Browse;
        self.status = format!("loaded {}", self.levels[target_idx].name());
    }

    fn advance_level(&mut self) {
        if self.level_idx + 1 >= NUM_LEVELS {
            self.status = "already on last level".to_string();
            return;
        }
        self.switch_to(self.level_idx + 1);
    }

    fn previous_level(&mut self) {
        if self.level_idx == 0 {
            self.status = "already on first level".to_string();
            return;
        }
        self.switch_to(self.level_idx - 1);
    }

    fn copy_share(&mut self) {
        if !self.all_levels_done() {
            self.status = "share is available once all levels are cleared".to_string();
            return;
        }
        let text = self.final_share_text();
        let outcome = Clipboard::new().and_then(|mut c| c.set_text(text));
        self.status = match outcome {
            Ok(()) => "share copied to clipboard ✓".to_string(),
            Err(e) => format!("clipboard error: {e}"),
        };
    }
}

fn main() -> io::Result<()> {
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    stdout.execute(EnterAlternateScreen)?;
    stdout.execute(cursor::Hide)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_app(&mut terminal);

    disable_raw_mode()?;
    terminal.backend_mut().execute(LeaveAlternateScreen)?;
    terminal.backend_mut().execute(cursor::Show)?;
    result
}

fn run_app<B: ratatui::backend::Backend>(terminal: &mut Terminal<B>) -> io::Result<()> {
    let mut app = App::new();
    loop {
        terminal.draw(|f| draw(f, &mut app))?;
        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                continue;
            }
            let in_edit = matches!(app.mode, Mode::Edit(_));
            if in_edit {
                match key.code {
                    KeyCode::Esc => app.cancel_edit(),
                    KeyCode::Enter => app.commit_edit(),
                    KeyCode::Tab => {
                        if let Mode::Edit(state) = &mut app.mode {
                            state.cycle_forward();
                        }
                    }
                    KeyCode::BackTab => {
                        if let Mode::Edit(state) = &mut app.mode {
                            state.cycle_backward();
                        }
                    }
                    KeyCode::Backspace => {
                        if let Mode::Edit(state) = &mut app.mode {
                            state.focused_buf().pop();
                        }
                    }
                    KeyCode::Char(c) if c.is_ascii_digit() || c == '-' => {
                        if let Mode::Edit(state) = &mut app.mode {
                            state.focused_buf().push(c);
                        }
                    }
                    _ => {}
                }
            } else {
                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                    KeyCode::Down | KeyCode::Char('j') => app.next(),
                    KeyCode::Up | KeyCode::Char('k') => app.prev(),
                    KeyCode::Enter => app.run_selected(),
                    KeyCode::Char('e') => app.enter_edit(),
                    KeyCode::Char('n') => app.advance_level(),
                    KeyCode::Char('p') => app.previous_level(),
                    KeyCode::Char('c') => app.copy_share(),
                    _ => {}
                }
            }
        }
    }
}

fn draw(f: &mut ratatui::Frame, app: &mut App) {
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(9),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(f.area());

    draw_function(f, outer[0], app);
    draw_body(f, outer[1], app);
    draw_status(f, outer[2], app);
}

fn draw_function(f: &mut ratatui::Frame, area: Rect, app: &App) {
    let title = format!(
        " {} — {} / {} bugs found ",
        app.level().name(),
        app.found_bug_ids.len(),
        app.bugs.len()
    );
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        app.level().objective(),
        Style::default().fg(Color::White),
    )));
    lines.push(Line::from(""));
    for spec_line in app.level().spec().lines() {
        lines.push(Line::from(Span::styled(
            spec_line.to_string(),
            Style::default().fg(Color::Cyan),
        )));
    }
    let block = Block::default().borders(Borders::ALL).title(title);
    let p = Paragraph::new(lines).block(block).wrap(Wrap { trim: false });
    f.render_widget(p, area);
}

fn draw_body(f: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(48), Constraint::Min(20)])
        .split(area);
    draw_property_menu(f, cols[0], app);
    draw_results(f, cols[1], app);
}

fn draw_property_menu(f: &mut ratatui::Frame, area: Rect, app: &mut App) {
    let items: Vec<ListItem> = (0..app.properties.len())
        .map(|idx| property_item(app, idx))
        .collect();

    let title = format!(
        " Properties — used: {} of {} · score: {}/{} ",
        app.properties_used,
        app.properties.len(),
        app.score(),
        MAX_SCORE,
    );
    let list = List::new(items)
        .block(Block::default().borders(Borders::ALL).title(title))
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶ ");
    f.render_stateful_widget(list, area, &mut app.list_state);
}

fn property_item(app: &App, idx: usize) -> ListItem<'static> {
    let p = app.properties[idx];
    let is_selected = idx == app.selected;
    let editing_this = is_selected && matches!(app.mode, Mode::Edit(_));

    let used_marker = if app.runs_used.contains(p.name) {
        Span::styled("✓ ", Style::default().fg(Color::Green))
    } else {
        Span::raw("  ")
    };

    let mut lines: Vec<Line<'static>> = vec![
        Line::from(vec![
            used_marker,
            Span::styled(p.name, Style::default().add_modifier(Modifier::BOLD)),
        ]),
        Line::from(Span::styled(
            format!("    {}", p.description),
            Style::default().fg(Color::White),
        )),
    ];

    if editing_this {
        if let Mode::Edit(state) = &app.mode {
            lines.extend(edit_bounds_lines(state));
        }
    } else {
        let summary = app.level().bounds_summary(idx);
        let summary_lines: Vec<&str> = summary.lines().collect();
        if summary_lines.len() <= 1 {
            lines.push(Line::from(Span::styled(
                format!("    bounds: {}", summary_lines.first().copied().unwrap_or("")),
                Style::default().fg(Color::Gray),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                "    bounds:",
                Style::default().fg(Color::Gray),
            )));
            for sline in summary_lines {
                lines.push(Line::from(Span::styled(
                    format!("      {sline}"),
                    Style::default().fg(Color::Gray),
                )));
            }
        }
    }

    ListItem::new(lines)
}

fn edit_bounds_lines(state: &EditState) -> Vec<Line<'static>> {
    let label_width = state
        .fields
        .iter()
        .map(|f| f.label.len())
        .max()
        .unwrap_or(0);
    let mut lines: Vec<Line<'static>> = Vec::new();
    lines.push(Line::from(Span::styled(
        "    bounds:",
        Style::default().fg(Color::Yellow),
    )));
    for (i, field) in state.fields.iter().enumerate() {
        let val_style = if i == state.focus {
            Style::default().add_modifier(Modifier::REVERSED)
        } else {
            Style::default().fg(Color::Yellow)
        };
        lines.push(Line::from(vec![
            Span::styled(
                format!("      {:>width$}: ", field.label, width = label_width),
                Style::default().fg(Color::Yellow),
            ),
            Span::styled(field.buf.clone(), val_style),
        ]));
    }
    lines
}

fn draw_results(f: &mut ratatui::Frame, area: Rect, app: &App) {
    let title = if app.cleared() {
        " Results — LEVEL CLEARED ".to_string()
    } else {
        " Results ".to_string()
    };
    let block = Block::default().borders(Borders::ALL).title(title);

    let mut lines: Vec<Line> = Vec::new();

    if app.cleared() {
        lines.push(Line::from(Span::styled(
            format!("LEVEL CLEARED — score: {}/{}", app.score(), MAX_SCORE),
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(Span::styled(
            format!(
                "  {} pick(s) (min {}, -{}) · {} re-run(s) (-{})",
                app.properties_used,
                app.level().min_properties(),
                app.extra_picks() * COST_PER_PICK,
                app.reruns,
                app.reruns as i32 * COST_PER_RERUN,
            ),
            Style::default().fg(Color::White),
        )));
        lines.push(Line::from(""));
        if app.all_levels_done() {
            lines.push(Line::from(Span::styled(
                "  GAME COMPLETE — press c to copy share to clipboard",
                Style::default()
                    .fg(Color::Magenta)
                    .add_modifier(Modifier::BOLD),
            )));
            for share_line in app.final_share_text().lines() {
                lines.push(Line::from(Span::styled(
                    format!("    {share_line}"),
                    Style::default().fg(Color::Magenta),
                )));
            }
        } else {
            lines.push(Line::from(Span::styled(
                "  press n for next level",
                Style::default().fg(Color::Green),
            )));
        }
        lines.push(Line::from(""));
    }

    match &app.last_run {
        None => {
            lines.push(Line::from(Span::styled(
                "Pick a property and press Enter.",
                Style::default().fg(Color::White),
            )));
        }
        Some(r) => {
            lines.push(Line::from(format!(
                "ran {} ({} cases, {} inconclusive) → {} bug(s)",
                r.property_name,
                r.total_cases,
                r.inconclusive_count,
                r.findings.len(),
            )));
            if let Some(sample) = &r.sample {
                lines.push(Line::from(Span::styled(
                    format!("generator {}", sample.summary),
                    Style::default().fg(Color::White),
                )));
                let sample_str = sample.iterations.join(", ");
                lines.push(Line::from(Span::styled(
                    format!("some sampled values: {sample_str}"),
                    Style::default().fg(Color::White),
                )));
            }
            lines.push(Line::from(""));
            for finding in &r.findings {
                let new_marker = if app.found_bug_ids.contains(&finding.bug_id) {
                    ""
                } else {
                    " (new!)"
                };
                lines.push(Line::from(Span::styled(
                    format!(
                        "  bug #{}: {}{}",
                        finding.bug_id, finding.bug_name, new_marker
                    ),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
                lines.push(Line::from(format!(
                    "    input: {}",
                    finding.example_inputs
                )));
                lines.push(Line::from(Span::styled(
                    format!("    {}", finding.example_reason),
                    Style::default().fg(Color::White),
                )));
            }
            if r.spurious_count > 0 {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    format!(
                        "  property failed {} time(s) on inputs unrelated to the property",
                        r.spurious_count
                    ),
                    Style::default().fg(Color::Magenta),
                )));
            }
        }
    }

    let p = Paragraph::new(lines).block(block).wrap(Wrap { trim: false });
    f.render_widget(p, area);
}

fn draw_status(f: &mut ratatui::Frame, area: Rect, app: &App) {
    let p = Paragraph::new(Line::from(Span::styled(
        app.status.clone(),
        Style::default().fg(Color::White),
    )));
    f.render_widget(p, area);
}
