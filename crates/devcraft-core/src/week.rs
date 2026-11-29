//! Next-7-days planning over personal todos.
//!
//! Pure mapping, no egui: the app turns [`WeekItem`]s into `egui_gantt` rows.
//! The window is today..today+6; overdue open todos clamp onto today and are
//! marked critical, dated-beyond-the-window and undated todos go to backlog.

use crate::todos::Todo;
use chrono::NaiveDate;

/// One row of the week chart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekItem {
    /// Todo id, for toggling done and rescheduling.
    pub id: String,
    pub title: String,
    pub repo: String,
    /// Chart day, clamped into the window.
    pub date: NaiveDate,
    /// Days past due (0 when on time).
    pub overdue_days: u64,
    /// Stable widget row id derived from the todo id.
    pub row_id: u64,
}

/// Stable 64-bit FNV-1a hash, so a todo keeps its chart row across frames.
pub fn row_id(todo_id: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in todo_id.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Resolve a todo `due` string against `today`. Accepts `today`, `tomorrow`,
/// `YYYY-MM-DD`; anything else (including empty) is unscheduled.
pub fn due_date(due: &str, today: NaiveDate) -> Option<NaiveDate> {
    match due.trim().to_lowercase().as_str() {
        "" => None,
        "today" => Some(today),
        "tomorrow" => Some(today + chrono::Duration::days(1)),
        day => chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok(),
    }
}

/// Split open todos into chart rows (in-window, overdue clamped onto today)
/// and backlog (undated, out-of-window, or done). Chart rows sort by date.
pub fn week_items(todos: &[Todo], today: NaiveDate) -> (Vec<WeekItem>, Vec<Todo>) {
    let last = today + chrono::Duration::days(6);
    let mut chart = Vec::new();
    let mut backlog = Vec::new();
    for todo in todos.iter().filter(|t| !t.done) {
        match due_date(&todo.due, today) {
            Some(date) if date <= last => {
                let (chart_date, overdue_days) = if date < today {
                    let late = (today - date).num_days().max(0) as u64;
                    (today, late)
                } else {
                    (date, 0)
                };
                chart.push(WeekItem {
                    id: todo.id.clone(),
                    title: todo.title.clone(),
                    repo: todo.repo.clone(),
                    date: chart_date,
                    overdue_days,
                    row_id: row_id(&todo.id),
                });
            }
            _ => backlog.push(todo.clone()),
        }
    }
    chart.sort_by_key(|item| (item.date, item.title.clone()));
    (chart, backlog)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::todos;

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    fn todo(id: &str, title: &str, due: &str, done: bool) -> Todo {
        let mut todos = Vec::new();
        let mut made = todos::add(&mut todos, title, due, "", "test", "").unwrap();
        made.id = id.to_string();
        made.done = done;
        made
    }

    #[test]
    fn due_strings_resolve_against_today() {
        let today = day(2026, 11, 29);
        assert_eq!(due_date("today", today), Some(today));
        assert_eq!(due_date("tomorrow", today), Some(day(2026, 11, 30)));
        assert_eq!(due_date("2026-12-01", today), Some(day(2026, 12, 1)));
        assert_eq!(due_date("", today), None);
        assert_eq!(due_date("someday", today), None);
    }

    #[test]
    fn window_clamps_overdue_and_shelves_the_rest() {
        let today = day(2026, 11, 29);
        let todos = vec![
            todo("t1", "today thing", "today", false),
            todo("t2", "late thing", "2026-11-27", false),
            todo("t3", "no date", "", false),
            todo("t4", "next month", "2026-12-20", false),
            todo("t5", "finished", "today", true),
        ];
        let (chart, backlog) = week_items(&todos, today);
        assert_eq!(chart.len(), 2);
        assert_eq!(chart[0].id, "t2");
        assert_eq!(chart[0].date, today);
        assert_eq!(chart[0].overdue_days, 2);
        assert_eq!(chart[1].id, "t1");
        assert_eq!(chart[1].overdue_days, 0);
        let backlog_ids: Vec<&str> = backlog.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(backlog_ids, vec!["t3", "t4"]);
    }

    #[test]
    fn row_ids_are_stable_and_distinct() {
        assert_eq!(row_id("tabc"), row_id("tabc"));
        assert_ne!(row_id("tabc"), row_id("tabd"));
    }
}
